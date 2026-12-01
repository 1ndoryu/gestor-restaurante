// sentinel-disable-file sqlx-query-sin-macro sqlx-query-as-sin-macro
// [por que] sqlx sin feature "macros" ni DB en compile-time: query! rompe el build.
/* [28AA-8] Lecturas del informe del piloto: las ventas de un rango y los
 * cobros de esas ventas. Solo lectura; no toca el TPV ni la configuración.
 *
 * Las consultas viven aquí y no en el handler por la misma razón que el resto
 * de repositorios: el handler compone la respuesta, la base se toca en un solo
 * sitio. Los dos pagos van en una sola consulta con `ANY`, no una por venta. */

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::errors::AppError;

/// Una fila de `ventas`, ya con los tipos de la base.
pub struct FilaVentaPiloto {
    pub venta_id: Uuid,
    pub fecha: NaiveDate,
    pub descripcion: String,
    pub canal: String,
    pub metodo_pago: String,
    pub importe_base: Decimal,
    pub importe_iva: Decimal,
    pub propina: Decimal,
    pub anulada: bool,
    pub bdp_order_id: Option<i64>,
    pub factura_numero: Option<String>,
}

/// Un cobro cobrado en el TPV según el ledger local.
pub struct FilaPagoPiloto {
    pub venta_id: Uuid,
    pub tender_id: i32,
    pub amount: Decimal,
}

pub struct BdpPilotoRepository;

impl BdpPilotoRepository {
    /// Ventas de la cuenta entre dos días, ambas fechas incluidas.
    pub async fn ventas_del_rango(
        pool: &PgPool,
        user_id: Uuid,
        desde: NaiveDate,
        hasta: NaiveDate,
        limite: i64,
    ) -> Result<Vec<FilaVentaPiloto>, AppError> {
        let filas = sqlx::query(
            r"
            SELECT id, fecha, descripcion, canal, metodo_pago,
                   importe_base, importe_iva, propina, anulada,
                   bdp_order_id, factura_numero
            FROM ventas
            WHERE user_id = $1 AND fecha BETWEEN $2 AND $3
            ORDER BY fecha, created_at, id
            LIMIT $4
",
        )
        .bind(user_id)
        .bind(desde)
        .bind(hasta)
        .bind(limite)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            AppError::Internal(format!("Error leyendo el informe del piloto: {error}"))
        })?;

        Ok(filas
            .iter()
            .map(|fila| FilaVentaPiloto {
                venta_id: fila.get("id"),
                fecha: fila.get("fecha"),
                descripcion: fila.get("descripcion"),
                canal: fila.get("canal"),
                metodo_pago: fila.get("metodo_pago"),
                importe_base: fila.get("importe_base"),
                importe_iva: fila.get("importe_iva"),
                propina: fila.get("propina"),
                anulada: fila.get("anulada"),
                bdp_order_id: fila.get("bdp_order_id"),
                factura_numero: fila.get("factura_numero"),
            })
            .collect())
    }

    /// Cobros confirmados de esas ventas. Un pago `ambiguo` o `error` no es un
    /// cobro y no sale en el informe.
    pub async fn pagos_de_ventas(
        pool: &PgPool,
        ventas: &[Uuid],
    ) -> Result<Vec<FilaPagoPiloto>, AppError> {
        if ventas.is_empty() {
            return Ok(Vec::new());
        }
        let filas = sqlx::query(
            r"
            SELECT venta_id, tender_id, amount
            FROM bdp_pagos
            WHERE venta_id = ANY($1) AND resultado = 'exito'
            ORDER BY created_at
",
        )
        .bind(ventas)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            AppError::Internal(format!("Error leyendo los pagos del piloto: {error}"))
        })?;

        Ok(filas
            .iter()
            .map(|fila| FilaPagoPiloto {
                venta_id: fila.get("venta_id"),
                tender_id: fila.get("tender_id"),
                amount: fila.get("amount"),
            })
            .collect())
    }
}
