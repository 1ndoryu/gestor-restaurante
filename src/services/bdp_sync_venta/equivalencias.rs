/* [02AB-8] Puertas de equivalencia, antes de tocar la red.
 *
 * Dos huecos que solo se veían después: un canal sin mapear caía en `Type=0`
 * (barra) por defecto, y una forma de pago sin equivalencia viajaba sin
 * `Payments` —la comanda quedaba en el TPV sin cobrar y sin factura, en
 * silencio—. Guillermo (1/12/2026) pide que la web lo rechace antes de enviar
 * y lo explique; una venta sin mapear no es una comanda válida. */

use super::contexto::rechazo_por_domicilio;
use crate::models::{ConfiguracionRestaurante, Venta};
use crate::services::bdp_sync::BdpSyncService;

impl BdpSyncService {
    /* [02AB-8] Un canal que no está en el mapa acabaría como barra en BDP: la
     * comanda aparecería en el TPV en un sitio que no es el suyo. Solo se
     * envía lo que tiene equivalencia explícita y no es domicilio. */
    pub(crate) fn rechazo_canal_sin_equivalencia(
        venta: &Venta,
        config: &ConfiguracionRestaurante,
    ) -> Option<String> {
        /* El domicilio se corta primero: sigue fuera del piloto con mesa o sin ella. */
        let order_type = BdpSyncService::resolve_order_type(venta, config);
        if let Some(motivo) = rechazo_por_domicilio(&venta.canal, order_type) {
            return Some(motivo);
        }
        /* Con mesa real el payload sale como `Type=1` con su salón y su mesa
         * (`payload.rs:250`), sin consultar el mapa: aquí no hay nada que exigir. */
        if venta.num_mesa.is_some() && venta.num_salon.is_some() {
            return None;
        }
        if !BdpSyncService::resolve_canal_mapeado(venta, config) {
            return Some(format!(
                "El canal «{}» no tiene equivalencia en BDP. Mapéelo en Configuración → BDP antes de enviar la comanda; sin ella el TPV la colocaría como barra.",
                venta.canal.trim()
            ));
        }
        None
    }

    /* [02AB-8] Una venta sin forma de pago no se envía: el TPV la guardaría sin
     * cobro y la factura se saltaría sola. Venta sin cobro sigue permitida si
     * el método está mapeado (la comanda abierta se cobra en el TPV). */
    pub(crate) fn rechazo_forma_pago_no_soportada(
        venta: &Venta,
        config: &ConfiguracionRestaurante,
    ) -> Option<String> {
        let metodo = venta.metodo_pago.trim();
        if metodo.is_empty() {
            return Some(
                "La venta no tiene forma de pago: sin ella BDP guardaría la comanda sin cobro. Elija una forma de pago antes de enviarla.".into(),
            );
        }
        if BdpSyncService::resolve_tender_id(venta, config).is_some() {
            return None;
        }
        Some(format!(
            "La forma de pago «{metodo}» no tiene equivalencia en BDP (o su ID es incorrecto). Mapéela en Configuración → BDP; enviarla así dejaría la comanda sin cobrar y sin factura."
        ))
    }

    /* [02AB-8] Modificar una comanda de barra la manda igual y BDP la ignora
     * (comprobado en el demo el 30/11/2026): el cambio se descubre al releer.
     * Se rechaza antes del HTTP con el motivo real, que está en el TPV. */
    pub(crate) fn rechazo_modificacion_barra(
        venta: &Venta,
        config: &ConfiguracionRestaurante,
    ) -> Option<String> {
        /* Misma definición que el payload (`payload.rs:250`): con mesa real sale
         * `Type=1`; sin ella, el tipo que da el mapa. Solo `Type=0` es barra. */
        let barra =
            venta.num_mesa.is_none() && BdpSyncService::resolve_order_type(venta, config) == 0;
        barra.then(|| {
            "Las comandas de barra no se pueden modificar desde la web: BDP no tiene esa operación para ellas. Termine o corrija la comanda en el TPV y vuelva a la web.".to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ConfiguracionRestaurante, Venta};
    use chrono::Utc;
    use rust_decimal::Decimal;
    use uuid::Uuid;

    fn config() -> ConfiguracionRestaurante {
        ConfiguracionRestaurante {
            bdp_tender_map: serde_json::json!({"efectivo": "1", "tarjeta": "2"}),
            bdp_order_type_map: serde_json::json!({"comedor": "1", "barra": "0"}),
            ..Default::default()
        }
    }

    fn venta(canal: &str, metodo: &str) -> Venta {
        let ahora = Utc::now();
        Venta {
            id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            fecha: ahora.date_naive(),
            comensales: Some(2),
            descripcion: "Prueba".into(),
            iva_porcentaje: Decimal::from(10),
            turno: "cena".into(),
            canal: canal.into(),
            metodo_pago: metodo.into(),
            importe_base: Decimal::from(10),
            importe_iva: Decimal::from(1),
            reserva_id: None,
            cliente_id: None,
            created_at: ahora,
            updated_at: ahora,
            haddock_synced: false,
            haddock_synced_at: None,
            haddock_sync_error: None,
            bdp_synced: true,
            bdp_synced_at: None,
            bdp_sync_error: None,
            bdp_order_id: Some(222),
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
            mesa_id: None,
            num_mesa: Some(4),
            num_salon: Some(1),
        }
    }

    /* [02AB-8] Un canal sin mapa acabaría en barra: se rechaza antes de enviar. */
    #[test]
    fn canal_sin_equivalencia_se_rechaza() {
        let c = config();
        let mut sin_mesa = venta("terraza", "efectivo");
        sin_mesa.num_mesa = None;
        sin_mesa.num_salon = None;
        let motivo =
            BdpSyncService::rechazo_canal_sin_equivalencia(&sin_mesa, &c).expect("debe rechazar");
        assert!(
            motivo.contains("terraza") && motivo.contains("barra"),
            "{motivo}"
        );
        assert!(
            BdpSyncService::rechazo_canal_sin_equivalencia(&venta("comedor", "efectivo"), &c)
                .is_none()
        );
        assert!(
            BdpSyncService::rechazo_canal_sin_equivalencia(&venta("BARRA", "efectivo"), &c)
                .is_none()
        );
        /* Con mesa real el payload sale como Type=1 con su mesa: el mapa no decide. */
        assert!(
            BdpSyncService::rechazo_canal_sin_equivalencia(&venta("terraza", "efectivo"), &c)
                .is_none()
        );
    }

    /* [02AB-8] Una forma de pago sin equivalencia dejaría la comanda sin cobro. */
    #[test]
    fn forma_pago_sin_equivalencia_se_rechaza() {
        let c = config();
        let motivo =
            BdpSyncService::rechazo_forma_pago_no_soportada(&venta("comedor", "bizum"), &c)
                .expect("debe rechazar");
        assert!(
            motivo.contains("bizum") && motivo.contains("Configuración"),
            "{motivo}"
        );
        let vacia = BdpSyncService::rechazo_forma_pago_no_soportada(&venta("comedor", "  "), &c)
            .expect("debe rechazar");
        assert!(vacia.contains("no tiene forma de pago"), "{vacia}");
        assert!(
            BdpSyncService::rechazo_forma_pago_no_soportada(&venta("comedor", "Tarjeta"), &c)
                .is_none()
        );
    }

    /* [02AB-8] La modificación de barra se rechaza antes del HTTP, no al releer. */
    #[test]
    fn modificacion_de_barra_se_rechaza_antes_de_enviar() {
        let c = config();
        let mut v = venta("barra", "efectivo");
        v.num_mesa = None;
        v.num_salon = None;
        let motivo = BdpSyncService::rechazo_modificacion_barra(&v, &c).expect("debe rechazar");
        assert!(
            motivo.contains("TPV") && motivo.contains("barra"),
            "{motivo}"
        );
        /* Comedor sin mesa: el mapa lo manda como `Type=1`, no es barra. */
        let mut comedor = venta("comedor", "efectivo");
        comedor.num_mesa = None;
        comedor.num_salon = None;
        assert!(BdpSyncService::rechazo_modificacion_barra(&comedor, &c).is_none());
        /* Mesa real: el payload fuerza `Type=1`, pase lo que pase en el mapa. */
        assert!(
            BdpSyncService::rechazo_modificacion_barra(&venta("barra", "efectivo"), &c).is_none()
        );
    }
}
