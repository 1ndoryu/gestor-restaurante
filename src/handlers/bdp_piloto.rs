/* [28AA-8] Informe de las ventas del piloto para entregar a BDP.
 *
 *   GET /api/bdp/piloto/informe?desde=YYYY-MM-DD&hasta=YYYY-MM-DD
 *
 * Por qué existe: Guillermo pidió al terminar la noche la lista de comandas y
 * tickets de las pruebas «con sus importes y formas de pago». Los datos ya
 * están en la base (ventas y bdp_pagos), pero no había ninguna consulta que los
 * juntara por fecha y el informe se montaba a mano.
 *
 * Solo lectura y solo Admin: no toca el TPV ni la configuración. Sin rango se
 * devuelve el día de hoy, que es lo que se entrega tras la noche del piloto. */

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::errors::AppError;
use crate::middleware::AuthUser;
use crate::models::UserRole;
use crate::repositories::BdpPilotoRepository;
use crate::AppState;

/// Tope de ventas por informe: una noche de piloto son decenas, no miles.
const LIMITE_INFORME: i64 = 500;

pub fn routes() -> Router<AppState> {
    Router::new().route("/bdp/piloto/informe", get(informe))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct InformeQuery {
    /// Primer día incluido. Sin él, hoy.
    pub desde: Option<NaiveDate>,
    /// Último día incluido. Sin él, el mismo que `desde`.
    pub hasta: Option<NaiveDate>,
}

/// Un pago cobrado en el TPV, tal como lo registró el ledger local.
#[derive(Debug, Serialize, ToSchema)]
pub struct PagoDelPiloto {
    pub tender_id: i32,
    pub amount: Decimal,
}

/// Una venta del piloto con lo que hace falta para identificarla en el TPV.
#[derive(Debug, Serialize, ToSchema)]
pub struct VentaDelPiloto {
    pub venta_id: Uuid,
    pub fecha: NaiveDate,
    pub descripcion: String,
    pub canal: String,
    pub metodo_pago: String,
    pub importe_base: Decimal,
    pub importe_iva: Decimal,
    pub total: Decimal,
    /// Identificador de la comanda en el TPV; `None` = no llegó a crearse.
    pub bdp_order_id: Option<i64>,
    /// Número del ticket o factura simplificada; `None` = aún sin emitir.
    pub factura_numero: Option<String>,
    pub anulada: bool,
    /// Pagos sueltos cobrados en el TPV. Vacío si se cobró de una vez con el
    /// alta (ese cobro viaja dentro del pedido y no pasa por este ledger).
    pub pagos: Vec<PagoDelPiloto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InformePiloto {
    pub desde: NaiveDate,
    pub hasta: NaiveDate,
    /// Marca de prueba configurada al pedir el informe; vacía = ninguna.
    pub etiqueta_prueba: String,
    pub ventas: Vec<VentaDelPiloto>,
}

/// Ventas del rango con sus pagos.
#[utoipa::path(
    get,
    path = "/api/bdp/piloto/informe",
    tag = "BDP Piloto",
    params(InformeQuery),
    responses(
        (status = 200, description = "Ventas del rango con sus pagos", body = InformePiloto),
        (status = 403, description = "Solo administración", body = crate::errors::ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
pub async fn informe(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<InformeQuery>,
) -> Result<Json<InformePiloto>, AppError> {
    auth.require_role(&[UserRole::Admin])?;
    let hoy = chrono::Utc::now().date_naive();
    let desde = query.desde.unwrap_or(hoy);
    let hasta = query.hasta.unwrap_or(desde);
    if hasta < desde {
        return Err(AppError::Validation(
            "El último día del informe no puede ser anterior al primero".into(),
        ));
    }

    let filas = BdpPilotoRepository::ventas_del_rango(
        &state.pool,
        auth.user_id,
        desde,
        hasta,
        LIMITE_INFORME,
    )
    .await?;

    let mut ventas: Vec<VentaDelPiloto> = filas
        .into_iter()
        .map(|fila| VentaDelPiloto {
            venta_id: fila.venta_id,
            fecha: fila.fecha,
            descripcion: fila.descripcion,
            canal: fila.canal,
            metodo_pago: fila.metodo_pago,
            importe_base: fila.importe_base,
            importe_iva: fila.importe_iva,
            total: fila.importe_base + fila.importe_iva + fila.propina,
            bdp_order_id: fila.bdp_order_id,
            factura_numero: fila.factura_numero,
            anulada: fila.anulada,
            pagos: Vec::new(),
        })
        .collect();

    /* Los pagos, en una sola consulta para todas las ventas del informe: uno
     * por venta serían cientos de viajes a la base en la noche del piloto. */
    let ids: Vec<Uuid> = ventas.iter().map(|venta| venta.venta_id).collect();
    for pago in BdpPilotoRepository::pagos_de_ventas(&state.pool, &ids).await? {
        if let Some(venta) = ventas
            .iter_mut()
            .find(|venta| venta.venta_id == pago.venta_id)
        {
            venta.pagos.push(PagoDelPiloto {
                tender_id: pago.tender_id,
                amount: pago.amount,
            });
        }
    }

    let config = crate::services::ConfiguracionService::obtener(&state.pool, auth.user_id).await?;
    Ok(Json(InformePiloto {
        desde,
        hasta,
        etiqueta_prueba: config.bdp_etiqueta_prueba,
        ventas,
    }))
}
