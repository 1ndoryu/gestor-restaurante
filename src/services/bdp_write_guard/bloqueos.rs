/* [28AA-5] Bloqueo por función, tal como lo pidió el distribuidor el 30/11:
 * el diagnóstico en rojo no bloquea nada global, pero cada función concreta
 * se niega a ejecutarse si le falta *su* dato. Hasta ahora no existía: se
 * podía encender `pagos` con `bdp_tender_map` vacío y la venta cobrada se
 * quedaba sin factura en silencio; `comandas` sin `bdp_order_type_map` enviaba
 * todo como barra; y ni caja, ni empleado, ni perfil se comprobaban en el
 * camino de escritura (solo en el dry-run).
 *
 * Reglas, una por función:
 *   - cobros y facturas → hace falta al menos una forma de pago mapeada a su
 *     `TenderId`; sin ella el cobro viaja sin forma y la facturación automática
 *     se salta sin avisar.
 *   - comandas → hace falta al menos un canal mapeado en `bdp_order_type_map`;
 *     sin mapa todo se crea como `Type=0` (barra) y una mesa terminaría en la
 *     barra del TPV.
 *   - cualquier escritura → caja, empleado y perfil de artículos configurados
 *     (≠ 0).
 *   - mapeo de IVA → solo al dar de alta un artículo, que es el único sitio
 *     donde se usa (`bdp_push/payloads.rs:132`); nunca bloquea una comanda.
 *
 * Se llama desde los tres puntos que conceden el permiso, no desde el envío:
 * así el bloqueo se ve al encender la etapa (422 con el motivo) y no en mitad
 * de un servicio. El envío sigue comprobando lo suyo (`motivo_bloqueo` por
 * categoría); esto es la puerta de configuración. */

use serde_json::Value;

use crate::models::ConfiguracionRestaurante;

/// Función que se quiere encender o ejecutar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuncionBdp {
    /// Crear o modificar comandas.
    Comandas,
    /// Cobros parciales o totales (`AddOrderPayment`).
    Cobros,
    /// Facturación de una venta cobrada.
    Facturas,
    /// Alta de artículo en BDP (único uso del mapeo de IVA).
    AltaArticulo,
}

impl FuncionBdp {
    #[must_use]
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Comandas => "comandas",
            Self::Cobros => "cobros",
            Self::Facturas => "facturas",
            Self::AltaArticulo => "alta de artículos",
        }
    }
}

/// `true` si el mapa JSON tiene al menos una entrada con un ID positivo.
fn tiene_alguna_entrada(map: &Value, min: i64) -> bool {
    map.as_object().is_some_and(|object| {
        object.values().any(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str()?.trim().parse::<i64>().ok())
                .is_some_and(|id| id >= min)
        })
    })
}

/// Motivo por el que `funcion` no puede encenderse con esta configuración, o
/// `None` si puede. El motivo va tal cual al usuario: dice qué falta y dónde.
#[must_use]
pub fn motivo_bloqueo(funcion: FuncionBdp, config: &ConfiguracionRestaurante) -> Option<String> {
    if let Some((nombre, _)) = [
        ("la caja (POS)", config.bdp_pos_id),
        ("el empleado", config.bdp_employee_id),
        ("el perfil de artículos", config.bdp_items_profile_id),
    ]
    .into_iter()
    .find(|(_, id)| *id <= 0)
    {
        return Some(format!(
            "Falta configurar {nombre} en Configuración → BDP antes de usar {}.",
            funcion.nombre()
        ));
    }

    match funcion {
        FuncionBdp::Comandas => (!tiene_alguna_entrada(&config.bdp_order_type_map, 0)).then(|| {
            "Falta el mapeo de canales a tipos de comanda: sin él todo se crea como barra y una \
             mesa acabaría en la barra del TPV. Configúralo en Configuración → BDP → Canales."
                .to_string()
        }),
        FuncionBdp::Cobros | FuncionBdp::Facturas => {
            (!tiene_alguna_entrada(&config.bdp_tender_map, 1)).then(|| {
                format!(
                    "No se puede encender {} sin al menos una forma de pago mapeada a su número \
                     del terminal: el cobro viajaría sin forma y la venta cobrada no se facturaría \
                     sola. Usa «Consultar BDP» para leer las formas de pago del TPV.",
                    funcion.nombre()
                )
            })
        }
        /* El IVA se resuelve por línea al crear la comanda (`iva_pct`), no con
         * este mapa: solo el alta de artículos lo necesita. */
        FuncionBdp::AltaArticulo => (!tiene_alguna_entrada(&config.bdp_tav_map, 0)).then(|| {
            "Falta el mapeo de IVA a BDP: sin él no se puede dar de alta un artículo (BDP lo \
             rechaza con «EL CÓDIGO DE IVA DE VENTA 0 NO EXISTE»). Configúralo en \
             Configuración → BDP → Mapeo de IVA."
                .to_string()
        }),
    }
}

/// Guard de handler: devuelve 422 con el motivo si la función no puede usarse.
pub fn exigir_funcion(
    funcion: FuncionBdp,
    config: &ConfiguracionRestaurante,
) -> Result<(), crate::errors::AppError> {
    match motivo_bloqueo(funcion, config) {
        Some(motivo) => Err(crate::errors::AppError::Validation(motivo)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_base() -> ConfiguracionRestaurante {
        let mut config = ConfiguracionRestaurante::default();
        config.bdp_pos_id = 1;
        config.bdp_employee_id = 1;
        config.bdp_items_profile_id = 1;
        config.bdp_tender_map = serde_json::json!({"efectivo": "1"});
        config.bdp_order_type_map = serde_json::json!({"barra": 0});
        config.bdp_tav_map = serde_json::json!({"10": 1});
        config
    }

    #[test]
    fn sin_caja_bloquea_todas_las_funciones() {
        let mut config = config_base();
        config.bdp_pos_id = 0;
        for funcion in [
            FuncionBdp::Comandas,
            FuncionBdp::Cobros,
            FuncionBdp::Facturas,
            FuncionBdp::AltaArticulo,
        ] {
            assert!(motivo_bloqueo(funcion, &config).is_some(), "{funcion:?}");
        }
    }

    #[test]
    fn cobros_y_facturas_exigen_forma_de_pago() {
        let mut config = config_base();
        config.bdp_tender_map = serde_json::json!({});
        assert!(motivo_bloqueo(FuncionBdp::Cobros, &config).is_some());
        assert!(motivo_bloqueo(FuncionBdp::Facturas, &config).is_some());
        config.bdp_tender_map = serde_json::json!({"efectivo": "1"});
        assert!(motivo_bloqueo(FuncionBdp::Cobros, &config).is_none());
        /* ID 0 no es una forma de pago válida: `resolve_tender_id` lo descarta
         * y el cobro viajaría sin forma. */
        config.bdp_tender_map = serde_json::json!({"efectivo": "0"});
        assert!(motivo_bloqueo(FuncionBdp::Cobros, &config).is_some());
    }

    #[test]
    fn comandas_exigen_mapeo_de_canales() {
        let mut config = config_base();
        config.bdp_order_type_map = serde_json::json!({});
        assert!(motivo_bloqueo(FuncionBdp::Comandas, &config).is_some());
        config.bdp_order_type_map = serde_json::json!({"barra": 0});
        assert!(motivo_bloqueo(FuncionBdp::Comandas, &config).is_none());
    }

    #[test]
    fn el_iva_solo_bloquea_el_alta_de_articulos() {
        let mut config = config_base();
        config.bdp_tav_map = serde_json::json!({});
        assert!(motivo_bloqueo(FuncionBdp::AltaArticulo, &config).is_some());
        assert!(motivo_bloqueo(FuncionBdp::Comandas, &config).is_none());
        assert!(motivo_bloqueo(FuncionBdp::Cobros, &config).is_none());
    }
}
