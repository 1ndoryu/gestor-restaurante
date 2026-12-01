/*! [28AA-8] Pruebas del informe del piloto (`GET /api/bdp/piloto/informe`).
 *
 * Lo que se entrega a BDP al terminar la noche: cada venta de las pruebas con
 * su identificador en el TPV, su ticket, sus importes y sus pagos. Base
 * temporal local; no se llama a ningún TPV.
 *
 * Se prueban las cuatro cosas que pueden salir mal: el rango (un día, varios,
 * invertido), que no se cuele lo de otra cuenta, que los pagos se casen con su
 * venta y que el informe diga con qué marca se enviaron las comandas. */

use axum::extract::{Json, Query, State};
use chrono::NaiveDate;
use glory_backend::config::AppConfig;
use glory_backend::handlers::{informe_piloto, InformePiloto, InformeQuery};
use glory_backend::middleware::AuthUser;
use glory_backend::models::UserRole;
use glory_backend::repositories::ConfiguracionRepository;
use glory_backend::services::{NotifHub, ServicioModoOperacion};
use glory_backend::AppState;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

/// El estado de la app con la base de la prueba y sin nada externo encendido.
fn estado(pool: PgPool) -> AppState {
    AppState {
        pool,
        jwt_secret: "test-secret".to_string(),
        config: AppConfig {
            database_url: "postgres://localhost".to_string(),
            jwt_secret: "test-secret".to_string(),
            host: "127.0.0.1".to_string(),
            port: 3000,
            smtp: None,
            app_url: "http://localhost".to_string(),
            error_report_email: None,
        },
        notif_hub: Arc::new(NotifHub::new()),
        modo_operacion: ServicioModoOperacion::default(),
        resumen_cache: Arc::default(),
        listados_cache: Arc::default(),
    }
}

fn admin(user_id: Uuid) -> AuthUser {
    AuthUser {
        user_id,
        role: UserRole::Admin,
        effective_role: UserRole::Admin,
        impersonator: None,
        trabajador_id: None,
    }
}

/// Un restaurante con su configuración por defecto, que es donde vive la marca.
async fn restaurante(pool: &PgPool) -> Uuid {
    let user_id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email, password_hash) VALUES ($1, $2, $3)")
        .bind(user_id)
        .bind(format!("piloto-{user_id}@example.com"))
        .bind("argon2_hash_placeholder")
        .execute(pool)
        .await
        .expect("crear usuario");
    ConfiguracionRepository::obtener_o_crear(pool, user_id)
        .await
        .expect("config por defecto");
    user_id
}

/// Una venta con lo mínimo que el informe lee, devolviendo su id.
async fn venta(
    pool: &PgPool,
    user_id: Uuid,
    fecha: NaiveDate,
    importe: (i32, i32),
    comanda: Option<i64>,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        r"INSERT INTO ventas (id, user_id, fecha, descripcion, iva_porcentaje, turno, canal,
                              metodo_pago, importe_base, importe_iva, bdp_synced, bdp_order_id)
          VALUES ($1, $2, $3, 'Venta del piloto', 10, 'noche', 'comedor',
                  'efectivo', $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(user_id)
    .bind(fecha)
    .bind(Decimal::new(i64::from(importe.0), 2))
    .bind(Decimal::new(i64::from(importe.1), 2))
    .bind(comanda.is_some())
    .bind(comanda)
    .execute(pool)
    .await
    .expect("insertar venta");
    id
}

/// Un cobro registrado en el ledger, en el estado que se le pida.
async fn pago(pool: &PgPool, venta_id: Uuid, tender: i32, cents: i64, resultado: &str) {
    sqlx::query(
        r"INSERT INTO bdp_pagos (venta_id, amount, tender_id, idempotency_key, resultado)
          VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(venta_id)
    .bind(Decimal::new(cents, 2))
    .bind(tender)
    .bind(Uuid::new_v4().to_string())
    .bind(resultado)
    .execute(pool)
    .await
    .expect("insertar pago");
}

async fn informe(
    pool: PgPool,
    user_id: Uuid,
    desde: Option<NaiveDate>,
    hasta: Option<NaiveDate>,
) -> InformePiloto {
    let estado = estado(pool);
    let Json(informe) = informe_piloto(
        State(estado),
        admin(user_id),
        Query(InformeQuery { desde, hasta }),
    )
    .await
    .expect("el informe sale");
    informe
}

fn dia(dia: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, dia).expect("fecha válida")
}

/// El caso normal de la noche: dos ventas con comanda, cada una con su pago, y
/// la de fuera del rango no aparece.
#[sqlx::test(migrations = "./migrations")]
async fn trae_las_ventas_del_rango_con_su_comanda_y_sus_pagos(pool: PgPool) {
    let user_id = restaurante(&pool).await;
    let primera = venta(&pool, user_id, dia(1), (1000, 100), Some(31)).await;
    let segunda = venta(&pool, user_id, dia(1), (2250, 225), Some(32)).await;
    pago(&pool, primera, 1, 1100, "exito").await;
    /* Un pago fallido no es un cobro: no debe salir en el informe. */
    pago(&pool, primera, 2, 500, "error").await;
    venta(&pool, user_id, dia(3), (500, 50), None).await;

    let informe = informe(pool, user_id, Some(dia(1)), Some(dia(1))).await;

    assert_eq!(informe.desde, dia(1));
    assert_eq!(informe.hasta, dia(1));
    assert_eq!(informe.ventas.len(), 2, "solo las dos del día 1");
    let primera_fila = &informe.ventas[0];
    assert_eq!(primera_fila.venta_id, primera);
    assert_eq!(primera_fila.bdp_order_id, Some(31));
    assert_eq!(primera_fila.total, Decimal::new(1100, 2), "base + IVA");
    assert_eq!(primera_fila.pagos.len(), 1, "el fallido no cuenta");
    assert_eq!(primera_fila.pagos[0].tender_id, 1);
    assert_eq!(primera_fila.pagos[0].amount, Decimal::new(1100, 2));
    assert_eq!(informe.ventas[1].venta_id, segunda);
    assert!(informe.ventas[1].pagos.is_empty(), "sin cobro suelto");
}

/// Sin rango se entrega el día de hoy con la marca puesta: es lo que se pulsa
/// al terminar la noche, antes de borrarla.
#[sqlx::test(migrations = "./migrations")]
async fn sin_rango_es_hoy_y_dice_la_marca_configurada(pool: PgPool) {
    let user_id = restaurante(&pool).await;
    let hoy = chrono::Utc::now().date_naive();
    venta(&pool, user_id, hoy, (1000, 100), Some(40)).await;
    venta(
        &pool,
        user_id,
        hoy.pred_opt().expect("hay día anterior"),
        (900, 90),
        None,
    )
    .await;

    sqlx::query("UPDATE configuracion_restaurante SET bdp_etiqueta_prueba = $2 WHERE user_id = $1")
        .bind(user_id)
        .bind("PRUEBA INTEGRACIÓN WEB–BDP – NO ES VENTA REAL")
        .execute(&pool)
        .await
        .expect("poner la marca");

    let informe = informe(pool, user_id, None, None).await;

    assert_eq!(informe.desde, hoy);
    assert_eq!(informe.hasta, hoy);
    assert_eq!(informe.ventas.len(), 1, "la de ayer no entra");
    assert_eq!(
        informe.etiqueta_prueba,
        "PRUEBA INTEGRACIÓN WEB–BDP – NO ES VENTA REAL"
    );
}

/// Lo de otra cuenta no entra: el informe se entrega a BDP con lo de este restaurante.
#[sqlx::test(migrations = "./migrations")]
async fn no_se_cuelan_las_ventas_de_otra_cuenta(pool: PgPool) {
    let mio = restaurante(&pool).await;
    let ajeno = restaurante(&pool).await;
    let mia = venta(&pool, mio, dia(1), (1000, 100), Some(50)).await;
    let suya = venta(&pool, ajeno, dia(1), (2000, 200), Some(51)).await;
    pago(&pool, suya, 1, 2200, "exito").await;

    let informe = informe(pool, mio, Some(dia(1)), Some(dia(1))).await;

    assert_eq!(informe.ventas.len(), 1);
    assert_eq!(informe.ventas[0].venta_id, mia);
    assert!(informe.ventas[0].pagos.is_empty());
}

/// Un rango invertido se rechaza en vez de devolver una lista vacía que
/// parecería «no hubo ventas».
#[sqlx::test(migrations = "./migrations")]
async fn un_rango_invertido_se_rechaza(pool: PgPool) {
    let user_id = restaurante(&pool).await;
    let estado = estado(pool);
    let error = informe_piloto(
        State(estado),
        admin(user_id),
        Query(InformeQuery {
            desde: Some(dia(3)),
            hasta: Some(dia(1)),
        }),
    )
    .await
    .expect_err("3 → 1 no es un rango");
    assert!(error.to_string().contains("anterior"), "{error}");
}

/// El informe es de administración: un trabajador no lo ve.
#[sqlx::test(migrations = "./migrations")]
async fn solo_lo_ve_la_administracion(pool: PgPool) {
    let user_id = restaurante(&pool).await;
    let estado = estado(pool);
    let trabajador = AuthUser {
        user_id,
        role: UserRole::Trabajador,
        effective_role: UserRole::Trabajador,
        impersonator: None,
        trabajador_id: None,
    };
    let error = informe_piloto(
        State(estado),
        trabajador,
        Query(InformeQuery {
            desde: None,
            hasta: None,
        }),
    )
    .await
    .expect_err("un trabajador no ve el informe");
    assert!(
        matches!(error, glory_backend::errors::AppError::Forbidden(_)),
        "{error}"
    );
}
