/* [267A-9/F4.1] Payload CreateOrder de sync_venta: MarketplaceOrderId, items,
 * total y campos opcionales (TenderId, Payments, Tip, Customer). */

use chrono::Utc;
use serde_json::{json, Value};
use tracing::warn;
use uuid::Uuid;

use crate::models::{ConfiguracionRestaurante, Venta, VentaLinea};
use crate::services::bdp_sync::{
    BdpSyncService, OrderContext, ResolvedArticle, BDP_SYNC_MARKET_ID,
};
use crate::services::bdp_weblink_catalog::BdpCreateOrderRequest;

impl BdpSyncService {
    #[must_use]
    pub fn marketplace_order_id(venta_id: Uuid) -> String {
        let venta_hex = venta_id.simple().to_string();
        format!("G{}", &venta_hex[..14])
    }

    /// Construye el payload BDP `CreateOrder` desde una venta Glory.
    /// [F2.7] Si hay líneas, genera un pedido multi-item. Si no, usa fallback legacy (1 artículo).
    /// `line_article_ids`: paralelo a `lineas`, con el ID BDP de cada artículo resuelto.
    /// [F3.1] `order_ctx`: tender, order type y customer resueltos.
    pub(crate) fn build_order(
        config: &ConfiguracionRestaurante,
        venta: &Venta,
        article: &ResolvedArticle,
        lineas: Option<&[VentaLinea]>,
        line_article_ids: Option<&[i64]>,
        order_ctx: &OrderContext,
    ) -> BdpCreateOrderRequest {
        let total = Self::total_pedido(venta, lineas);
        /* [F2.7] Items multi-item si hay líneas; si no, el artículo genérico legacy. */
        let items = match lineas {
            Some(lineas) => Self::items_de_lineas(lineas, line_article_ids, article),
            None => Self::item_legacy(venta, article, total),
        };

        /* [169A-2] Pago dentro del CreateOrder: la gratuita solo bloquea agregar
         * pago/propina/factura a una comanda EXISTENTE; Payments/Tip/Invoice en la
         * llamada inicial sí están permitidos (manual: "Comandos quitados" vs
         * CreateOrder/Payments/Tip). Solo con tender (venta cobrada) y total positivo.
         * [18AB-2] Guillermo (18/11): la creación **no** pide factura. El pago se
         * guarda con la comanda y la factura se emite después, en `Orders/Invoice`
         * aparte, cuando BDP confirma el cobro (`facturacion::facturar_orden_cobrada`). */
        let pago_incluido = order_ctx.tender_id.is_some() && total > 0.0;

        BdpCreateOrderRequest {
            employee_id: config.bdp_employee_id,
            items_profile_id: config.bdp_items_profile_id,
            /* Configurable: 0 factura tras el pago (valor por defecto); 1 deja la comanda pendiente. */
            order_end_type: config.bdp_order_end_type,
            order_operation_type: 0, /* Escritura real (0=CheckAndCreate) */
            invoice: Some(false),
            order: Self::json_pedido(config, venta, order_ctx, &items, total, pago_incluido),
        }
    }

    /* [18AB-2] BDP valida el `Amount` de `Payments` al céntimo exacto: la suma
     * f64 de las líneas llega con ruido (3.1500000000000004) y devuelve
     * `[300036]-IMPORTE DE LOS PAGOS INCORRECTO` aunque `Order.Total` sí pase
     * (evidencia 2026-11-18). Todo dinero del payload se redondea a céntimos. */
    pub(crate) fn centimos(importe: f64) -> f64 {
        (importe * 100.0).round() / 100.0
    }

    /* [048A-10] El Total del Order debe coincidir con la suma de los Item.Total
     * (bruto por línea), que es el "teórico" que BDP valida — error 300033 cuando
     * no coincide. El IVA se calcula desde VatPct de cada item, no se suma aquí.
     * Evidencia: dry-run real (2026-06-01) pasó validación de totales con
     * Item.Total=Price y Order.Total=Price (sin IVA). En fallback legacy, el item
     * usa base+iva como precio y el total coincide con ese mismo valor. */
    pub(crate) fn total_pedido(venta: &Venta, lineas: Option<&[VentaLinea]>) -> f64 {
        match lineas {
            Some(ls) => Self::centimos(
                ls.iter()
                    .map(|linea| {
                        /* [18AB-4] La línea invitada suma cero, igual que su
                         * `Item.Total`: si no, el `Order.Total` no cuadraría con
                         * la suma de los ítems y BDP rechazaría con 300033. */
                        if linea.invitacion {
                            return 0.0;
                        }
                        Self::centimos(
                            Self::decimal_to_f64(&linea.precio_unitario)
                                * Self::decimal_to_f64(&linea.cantidad)
                                - Self::decimal_to_f64(&linea.descuento),
                        )
                    })
                    .sum(),
            ),
            None => Self::centimos(
                Self::decimal_to_f64(&venta.importe_base)
                    + Self::decimal_to_f64(&venta.importe_iva),
            ),
        }
    }

    /* [21AB-5] ¿Lleva la venta algo que cambie el importe del ticket —
     * descuento o invitación? Se comprueba antes de resolver artículos, para
     * que la etapa `descuentos` apagada corte sin tocar la red. */
    pub(super) fn lleva_descuento_o_invitacion(lineas: &[VentaLinea]) -> bool {
        lineas
            .iter()
            .any(|linea| linea.invitacion || !linea.descuento.is_zero())
    }

    /* [21AB-5] Puerta única de la etapa `descuentos`, compartida por el alta y
     * la modificación: si la comanda lleva descuento o invitación y la etapa
     * está apagada, no se toca el TPV. Una sola definición evita que una de las
     * dos vías se olvide del corte. */
    pub(super) async fn exigir_etapa_descuentos(
        pool: &sqlx::PgPool,
        user_id: Uuid,
        lineas: &[VentaLinea],
    ) -> Result<(), String> {
        if !Self::lleva_descuento_o_invitacion(lineas) {
            return Ok(());
        }
        if crate::services::etapa_activa(pool, user_id, "descuentos").await? {
            return Ok(());
        }
        Err("La etapa de descuentos está apagada: no se envía a BDP un documento con descuento o invitación.".into())
    }

    /* [F2.7] Un item por línea. [F2.8] El ID BDP sale del mapeo por línea; sin
     * mapeo se usa el artículo por defecto. El cast `Lin` es seguro: nº de líneas
     * de una venta muy por debajo de i32::MAX.
     * [18AB-4] Una línea invitada viaja con `Invitation: true`, precio y total
     * 0: BDP no comprueba `NotAllowedAsInvitation` (probado el 18/11), así que
     * el total lo fija el servidor y no el precio que traiga la línea. */
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    pub(super) fn items_de_lineas(
        lineas: &[VentaLinea],
        line_article_ids: Option<&[i64]>,
        article: &ResolvedArticle,
    ) -> Vec<Value> {
        lineas
            .iter()
            .enumerate()
            .map(|(i, linea)| {
                let precio = Self::decimal_to_f64(&linea.precio_unitario);
                let cantidad = Self::decimal_to_f64(&linea.cantidad);
                let descuento = Self::decimal_to_f64(&linea.descuento);
                /* [AUDIT-2.3] Validar que precio y cantidad sean positivos. */
                if precio < 0.0 || cantidad <= 0.0 {
                    warn!(
                        "[BDP-SAFE] Línea '{}' tiene precio={} o cantidad={} inválidos; se envía a BDP tal cual",
                        linea.descripcion, precio, cantidad
                    );
                }
                let linea_total = if linea.invitacion {
                    0.0
                } else {
                    Self::centimos((precio * cantidad) - descuento)
                };
                /* [F2.8] Usar artículo BDP mapeado por línea, o fallback al default */
                let line_article_id = line_article_ids
                    .and_then(|ids| ids.get(i))
                    .copied()
                    .unwrap_or(article.id);
                /* [21AB-3c] El comentario de la línea viaja en `Comments[]`, como
                 * lo probó BDP el 18/11 ({Id: 0, Name: "SIN HIELO", Units: 1}).
                 * Vacío = sin comentario; el array va vacío como hasta ahora. */
                let comentario = linea.comentario.trim();
                let comments = if comentario.is_empty() {
                    Vec::new()
                } else {
                    vec![json!({"Id": 0, "Name": comentario, "Units": 1})]
                };
                json!({
                    "Lin": (i + 1) as i32,
                    "Id": line_article_id,
                    "Name": linea.descripcion,
                    "Units": cantidad,
                    "Price": precio,
                    "Supplement": 0.0,
                    "Discount": descuento,
                    "DiscountPct": false,
                    "Total": linea_total,
                    "Invitation": linea.invitacion,
                    "VatPct": Self::decimal_to_f64(&linea.iva_pct),
                    "Comments": comments,
                    "Supplements": [],
                    "OrderItemType": 0,
                    "OrderItemTypeMetaInfo": "",
                    "TyC_D1": 0,
                    "TyC_D2": 0,
                    "TyC_D3": 0,
                    "OnSale": false
                })
            })
            .collect()
    }

    /* Fallback legacy: 1 artículo genérico con el total de la venta. */
    fn item_legacy(venta: &Venta, article: &ResolvedArticle, total: f64) -> Vec<Value> {
        let description = if venta.descripcion.is_empty() {
            article.name.clone()
        } else {
            venta.descripcion.clone()
        };
        vec![json!({
            "Lin": 1,
            "Id": article.id,
            "Name": description,
            "Units": 1.0,
            "Price": total,
            "Supplement": 0.0,
            "Discount": 0.0,
            "DiscountPct": false,
            "Total": total,
            /* [18AB-4] El fallback legacy es el total de la venta: nunca invitación. */
            "Invitation": false,
            "VatPct": Self::decimal_to_f64(&venta.iva_porcentaje),
            "Comments": [],
            "Supplements": [],
            "OrderItemType": 0,
            "OrderItemTypeMetaInfo": "",
            "TyC_D1": 0,
            "TyC_D2": 0,
            "TyC_D3": 0,
            "OnSale": false
        })]
    }

    /* Objeto `Order` de CreateOrder con los campos opcionales ya resueltos. */
    pub(super) fn json_pedido(
        config: &ConfiguracionRestaurante,
        venta: &Venta,
        order_ctx: &OrderContext,
        items: &[Value],
        total: f64,
        pago_incluido: bool,
    ) -> Value {
        let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        /* MarketplaceOrderId: estable por venta y max 15 chars.
         * Debe mantenerse idéntico entre reintentos para que BDP pueda deduplicar
         * una escritura que sí se aplicó pero cuya respuesta se perdió. */
        let marketplace_order_id = Self::marketplace_order_id(venta.id);

        /* [F3] Con mesa real, BDP recibe Type 1 con su salón y su número de mesa, para que
         * el TPV la muestre en el plano. Sin mesa, sigue siendo orden de barra (0, 0). */
        let (tipo, salon, mesa) = match (venta.num_salon, venta.num_mesa) {
            (Some(salon), Some(mesa)) => (1, salon, mesa),
            _ => (order_ctx.order_type, 0, 0),
        };

        /* [28AA-8] Marca del piloto delante del comentario del pedido: es lo que
         * el ticket imprime arriba y lo que distingue una prueba de una venta
         * real. Vacía en producción, y entonces el comentario queda como siempre. */
        let etiqueta = config.bdp_etiqueta_prueba.trim();
        let comentario = if etiqueta.is_empty() {
            format!("Glory venta {}", venta.id)
        } else {
            format!("{etiqueta} — Glory venta {}", venta.id)
        };

        /* [F3.1-3.3] Construir order JSON con campos opcionales */
        let mut order = json!({
            "MarketplaceOrderId": &marketplace_order_id[..15.min(marketplace_order_id.len())],
            "MarketId": BDP_SYNC_MARKET_ID,
            "MarketName": "Glory",
            "PreparationTime": now,
            "OrderId": 0,
            "PosId": config.bdp_pos_id,
            "Type": tipo,
            "RoomNumber": salon,
            "TableNumber": mesa,
            "Items": items,
            "Discount": 0.0,
            "DiscountPct": false,
            "Total": total,
            "ExecutionTime": now,
            "Status": 0,
            "AlreadyInvoiced": false,
            "Comments": comentario
        });
        /* [F3.2] TenderId — mapeo de método de pago */
        if let Some(tender_id) = order_ctx.tender_id {
            order["TenderId"] = json!(tender_id);
        }
        /* [169A-2] Payments — pago total dentro de la creación.
         * [18AB-1] El `PaymentId` identifica el pago, no el envío: sale de la
         * venta y es el mismo si la comanda se reenvía, para que la
         * reconciliación lo reconozca en vez de sumar un segundo cobro. */
        if pago_incluido {
            order["Payments"] = json!([{
                "TenderId": order_ctx.tender_id,
                "Amount": total,
                "PaymentId": crate::services::bdp_sync_pago::payment_id_de_pago(venta.id, "create"),
            }]);
        }
        /* [169A-2] Tip — propina de la venta, solo si positiva. */
        let propina = Self::decimal_to_f64(&venta.propina);
        if propina > 0.0 {
            order["Tip"] = json!(propina);
        }
        /* [F3.1] Customer — datos del cliente si existe */
        if let Some(ref name) = order_ctx.customer_name {
            let mut customer = json!({ "Name": name });
            if let Some(ref phone) = order_ctx.customer_phone {
                if !phone.is_empty() {
                    customer["Phone"] = json!(phone);
                }
            }
            if let Some(ref code) = order_ctx.customer_code {
                if !code.is_empty() {
                    customer["Code"] = json!(code);
                }
            }
            order["Customer"] = customer;
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use sqlx::PgPool;

    fn linea(descuento: Decimal, invitacion: bool) -> VentaLinea {
        VentaLinea {
            id: Uuid::new_v4(),
            venta_id: Uuid::nil(),
            articulo_codigo: "1001".into(),
            descripcion: "Coca".into(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::ONE,
            iva_pct: Decimal::from(10),
            descuento,
            invitacion,
            comentario: String::new(),
            created_at: Utc::now(),
        }
    }

    /* [21AB-3c] El comentario de la línea viaja como `Comments[]` del ítem, con
     * la forma que BDP aceptó el 18/11; vacío se queda en array vacío. */
    #[test]
    fn el_comentario_de_linea_viaja_como_comments() {
        let article = ResolvedArticle {
            id: 1001,
            name: "COCA-COLA".into(),
            price: 1.05,
            vat_pct: 10.0,
        };
        let mut con_texto = linea(Decimal::ZERO, false);
        con_texto.comentario = "  SIN HIELO  ".into();
        let sin_texto = linea(Decimal::ZERO, false);

        let items = BdpSyncService::items_de_lineas(&[con_texto, sin_texto], None, &article);
        assert_eq!(
            items[0]["Comments"],
            serde_json::json!([{"Id": 0, "Name": "SIN HIELO", "Units": 1}])
        );
        assert_eq!(items[1]["Comments"], serde_json::json!([]));
    }

    /* [28AA-8] La marca del piloto encabeza el comentario del pedido; vacía, el
     * comentario queda como siempre para que producción no cambie. */
    #[test]
    fn la_etiqueta_de_prueba_encabeza_el_comentario() {
        use chrono::NaiveDate;
        let venta = Venta {
            id: Uuid::nil(),
            user_id: Uuid::nil(),
            fecha: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            comensales: None,
            descripcion: String::new(),
            iva_porcentaje: Decimal::ZERO,
            turno: "noche".into(),
            canal: "comedor".into(),
            metodo_pago: "efectivo".into(),
            importe_base: Decimal::ONE,
            importe_iva: Decimal::ZERO,
            reserva_id: None,
            cliente_id: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            haddock_synced: false,
            haddock_synced_at: None,
            haddock_sync_error: None,
            bdp_synced: false,
            bdp_synced_at: None,
            bdp_sync_error: None,
            bdp_order_id: None,
            bdp_order_status: None,
            bdp_invoiced: false,
            anulada: false,
            anulada_at: None,
            anulacion_motivo: None,
            anulacion_usuario: None,
            facturada_local: false,
            factura_numero: None,
            factura_fecha: None,
            propina: Decimal::ZERO,
            num_mesa: None,
            num_salon: None,
            mesa_id: None,
        };
        let order_ctx = OrderContext {
            tender_id: None,
            order_type: 0,
            customer_code: None,
            customer_name: None,
            customer_phone: None,
        };

        let mut config = ConfiguracionRestaurante::default();
        let sin_marca = BdpSyncService::json_pedido(&config, &venta, &order_ctx, &[], 1.0, false);
        assert_eq!(
            sin_marca["Comments"],
            serde_json::json!(format!("Glory venta {}", venta.id))
        );

        config.bdp_etiqueta_prueba = "  PRUEBA INTEGRACIÓN WEB–BDP – NO ES VENTA REAL  ".into();
        let con_marca = BdpSyncService::json_pedido(&config, &venta, &order_ctx, &[], 1.0, false);
        assert_eq!(
            con_marca["Comments"],
            serde_json::json!(format!(
                "PRUEBA INTEGRACIÓN WEB–BDP – NO ES VENTA REAL — Glory venta {}",
                venta.id
            ))
        );
    }

    /* [21AB-5] La etapa `descuentos` apagada solo corta lo que de verdad lleva
     * descuento o invitación: una comanda normal pasa sin encenderla. */
    #[sqlx::test(migrations = "./migrations")]
    async fn sin_descuento_pasa_y_con_descuento_necesita_la_etapa(pool: PgPool) {
        let user = Uuid::new_v4();
        sqlx::query("INSERT INTO users (id, email, password_hash) VALUES ($1, $2, $3)")
            .bind(user)
            .bind(format!("{user}@test.local"))
            .bind("x")
            .execute(&pool)
            .await
            .unwrap();

        let normal = [linea(Decimal::ZERO, false)];
        BdpSyncService::exigir_etapa_descuentos(&pool, user, &normal)
            .await
            .expect("sin descuento no pide etapa");

        let con_descuento = [linea(Decimal::ONE, false), linea(Decimal::ZERO, true)];
        let error = BdpSyncService::exigir_etapa_descuentos(&pool, user, &con_descuento)
            .await
            .expect_err("con descuento o invitación se corta");
        assert!(error.contains("descuentos"), "{error}");

        crate::services::fijar_permiso(&pool, user, "descuentos", true)
            .await
            .unwrap();
        BdpSyncService::exigir_etapa_descuentos(&pool, user, &con_descuento)
            .await
            .expect("con la etapa encendida pasa");
    }
}
