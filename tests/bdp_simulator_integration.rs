#![recursion_limit = "512"]

/* sentinel-disable-file limite-lineas limite-lineas-nivel-2 limite-lineas-nivel-3:
 * [039A-1] Harness de integración (37 tests, simulador único compartido): 1718
 * efectivas caen en el default `servicio`/500 porque el detector no calibra
 * /tests/ (FP-S4 pendiente de decisión global). Excepción firmada por el usuario
 * el 11-09; sub-plan: Agente/planes/plan-monolito-bdp-simulator-tests-2026-09-11.md. */

/* [267A-2] Tests de integración Rust contra el simulador BDP WebLink.
 *
 * Estos tests levantan el simulador Python UNA VEZ como subprocesso y comparten
 * la instancia entre todos los tests. Cada test resetea el estado del simulador
 * vía el admin API antes de ejecutarse.
 *
 * Requisitos: Python 3 en PATH.
 * Si Python no está disponible, los tests se ignoran automáticamente.
 *
 * Para ejecutar:
 *   cargo test --test bdp_simulator_integration -- --include-ignored
 */

use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use glory_backend::services::bdp_weblink::BdpWeblinkClient;
use glory_backend::services::bdp_weblink::BdpWeblinkError;
use glory_backend::services::bdp_weblink_catalog::{
    BdpAddOrderPaymentRequest, BdpAddOrderTipRequest, BdpAddPointsRequest, BdpCallWaiterRequest,
    BdpCancelOrderRequest, BdpCreateArticlesRequest, BdpCreateCustomerRequest,
    BdpCreateDepartmentRequest, BdpCreateOrderRequest, BdpExportArticlesRequest,
    BdpExportCustomersRequest, BdpExportDepartmentsRequest, BdpGetArticleRequest,
    BdpGetOrderRequest, BdpGetPointsRequest, BdpGetStockRequest, BdpInvoiceOrderRequest,
    BdpMassiveStockRequest, BdpModifyArticleRequest, BdpModifyPricesRequest, BdpOrderIdentifier,
    BdpOrderPayment, BdpStockInfoEntry, BdpUpdateStockRequest,
};

use chrono::{NaiveTime, Utc};
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

const SIMULATOR_PORT: u16 = 18765;
const SIMULATOR_URL: &str = "http://127.0.0.1:18765";
const ADMIN_KEY: &str = "test-clave-admin-segura";

/* [267A-2] Mutex global para serializar los tests contra el simulador.
 * El throttle BDP limita a 2 requests concurrentes por base_url.
 * Sin este mutex, los tests se bloquean mutuamente. */
static TEST_MUTEX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/* ── Simulador compartido: se inicia una sola vez ──────────────── */

static SIMULATOR: Mutex<Option<Child>> = Mutex::new(None);
static SIM_READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/* En la VPS 89 solo existe `python3`: buscar `python` a secas hacía que el
 * simulador no arrancara y todos estos tests se saltaran en verde. */
fn interprete_python() -> &'static str {
    ["python3", "python"]
        .into_iter()
        .find(|bin| {
            Command::new(bin)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
        .unwrap_or_else(|| {
            panic!("sin Python (ni python3 ni python) no se puede probar el simulador BDP")
        })
}

async fn ensure_simulator() -> bool {
    /* Si ya se intentó inicializar, devolver el resultado */
    if let Some(&ready) = SIM_READY.get() {
        return ready;
    }

    /* Verificar si el simulador ya está corriendo (test anterior o manual) */
    let client = reqwest::Client::new();
    let alive = client
        .post(format!("{SIMULATOR_URL}/Service/Health"))
        .json(&json!({}))
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .is_ok_and(|response| response.status().is_success());

    if alive {
        let _ = SIM_READY.set(true);
        return true;
    }

    /* Intentar lanzar el simulador Python */
    let server_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tools")
        .join("bdp-weblink-simulator")
        .join("server.py");

    if !server_path.exists() {
        eprintln!("SKIP: simulador no encontrado en {}", server_path.display());
        let _ = SIM_READY.set(false);
        return false;
    }

    let child = match Command::new(interprete_python())
        .arg(&server_path)
        .arg("--port")
        .arg(SIMULATOR_PORT.to_string())
        .arg("--admin-key")
        .arg(ADMIN_KEY)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("SKIP: no se pudo lanzar Python: {e}");
            let _ = SIM_READY.set(false);
            return false;
        }
    };

    /* Guardar el child para que no se muera */
    {
        let mut guard = SIMULATOR.lock().unwrap();
        *guard = Some(child);
    }

    /* Esperar a que el simulador esté listo */
    tokio::time::sleep(Duration::from_secs(1)).await;

    /* Health check */
    let ready = client
        .post(format!("{SIMULATOR_URL}/Service/Health"))
        .json(&json!({}))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .is_ok_and(|response| response.status().is_success());

    if ready {
        eprintln!("Simulador BDP arrancado en {SIMULATOR_URL}");
    } else {
        eprintln!("SKIP: simulador no respondió a health check");
    }
    let _ = SIM_READY.set(ready);
    ready
}

macro_rules! skip_if_no_simulator {
    ($guard:ident) => {
        /* 1. Verificar/arrancar simulador (sin mutex, seguro concurrente) */
        if !ensure_simulator().await {
            panic!("el simulador BDP no arrancó: el test no puede saltarse en verde");
        }
        /* 2. Adquirir mutex ANTES de reset — serializa acceso al simulador
         *    y evita que un test resetee el estado mientras otro ejecuta. */
        let $guard = TEST_MUTEX.lock().await;
        /* 3. Reset DENTRO del mutex — estado limpio garantizado */
        admin_post("/__simulator/reset", json!({})).await;
        /* 4. Pequeña pausa para que el throttle libere permits del test anterior */
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
}

/* ── Helpers HTTP al admin API del simulador ────────────────────── */

async fn admin_post(path: &str, payload: serde_json::Value) {
    let client = reqwest::Client::new();
    let _ = client
        .post(format!("{SIMULATOR_URL}{path}"))
        .header("X-Simulator-Key", ADMIN_KEY)
        .json(&payload)
        .send()
        .await;
}

async fn inject_fault(path: &str, fault: serde_json::Value) {
    let mut payload = fault;
    payload["Path"] = json!(path);
    admin_post("/__simulator/fault", payload).await;
}

/* ── Helper: stock actual de un artículo en el simulador ─────────── */
async fn simulator_stock_of(client: &BdpWeblinkClient<'_>, article: i64) -> f64 {
    client
        .get_stock(&BdpGetStockRequest {
            article,
            altern: 0,
            store: 1,
        })
        .await
        /* [D26g] `GetStock` del BDP real devuelve el número plano, no un objeto
         * por artículo; el simulador ya sigue ese contrato. */
        .unwrap()["Stock"]
        .as_f64()
        .unwrap_or(0.0)
}

/* ── Helper: configuración apuntando al simulador ──────────────── */

fn simulator_config() -> glory_backend::models::ConfiguracionRestaurante {
    glory_backend::models::ConfiguracionRestaurante {
        bdp_overwrite_clientes: false,
        id: Uuid::new_v4(),
        user_id: Uuid::new_v4(),
        reserva_email_obligatorio: false,
        reserva_telefono_obligatorio: true,
        reserva_nombre_obligatorio: true,
        reserva_apellidos_obligatorio: false,
        iva_por_defecto: Decimal::new(10, 0),
        nombre_restaurante: "Test Sim".to_string(),
        groq_api_key: None,
        auto_venta_reserva: false,
        hora_desayuno_inicio: NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
        hora_desayuno_fin: NaiveTime::from_hms_opt(11, 0, 0).unwrap(),
        hora_comida_inicio: NaiveTime::from_hms_opt(13, 0, 0).unwrap(),
        hora_comida_fin: NaiveTime::from_hms_opt(16, 0, 0).unwrap(),
        hora_cena_inicio: NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
        hora_cena_fin: NaiveTime::from_hms_opt(23, 0, 0).unwrap(),
        url_haddock: String::new(),
        haddock_api_token: String::new(),
        haddock_sync_enabled: false,
        bdp_base_url: SIMULATOR_URL.to_string(),
        bdp_login: "local".to_string(),
        bdp_password: "secret".to_string(),
        bdp_integrator_code: "SIM".to_string(),
        bdp_configurado: true,
        bdp_sync_enabled: true,
        bdp_pos_id: 1,
        bdp_employee_id: 1,
        bdp_items_profile_id: 1,
        bdp_catalog_price_type: 1,
        bdp_purchase_notes_profile_id: None,
        bdp_documentos_auto_segundos: 0,
        bdp_documentos_perfil: None,
        bdp_maestros_auto_segundos: 0,
        bdp_maestros_ultima_lectura: None,
        bdp_clientes_auto_segundos: 0,
        bdp_clientes_ultima_lectura: None,
        bdp_plano_auto_segundos: 0,
        bdp_plano_ultima_lectura: None,
        bdp_departamentos_auto_segundos: 0,
        bdp_etiqueta_prueba: String::new(),
        bdp_departamentos_ultima_lectura: None,
        bdp_default_article_code: "1001".into(),
        bdp_default_article_name: "Servicio".into(),
        bdp_tender_map: json!({"efectivo": "1"}),
        bdp_order_type_map: json!({"comedor": "0"}),
        bdp_default_customer_code: String::new(),
        bdp_poll_interval_secs: 60,
        bdp_poll_enabled: false,
        bdp_auto_sync_customers: false,
        bdp_sync_mode: "unidirectional".into(),
        bdp_backup_retention_days: 30,
        bdp_auto_backup_before_write: true,
        bdp_env_bootstrap_applied_at: None,
        ff_bdp_auto_arm: false,
        ff_bdp_partial_payments: true,
        ff_bdp_cancel_order: true,
        ff_bdp_purchase_notes_read: false,
        ff_bdp_purchase_notes_draft: false,
        ff_bdp_purchase_notes_receive: false,
        modo_operacion: "auto".to_string(),
        anulacion_modalidad: "credito_completo".to_string(),
        permisos_catalogo_edicion: "admin".to_string(),
        permisos_stock_ajuste: "admin".to_string(),
        permisos_albaranes_gestion: "admin".to_string(),
        permisos_anulacion_ventas: "admin".to_string(),
        permisos_pagos_locales: "admin".to_string(),
        permisos_facturacion_local: "admin".to_string(),
        push_modalidad: "automatico".to_string(),
        bdp_tav_map: json!({}),
        bdp_almacen_default: 1,
        bdp_codreg_default: 1,
        bdp_articulo_rango_inicial: 90_000_000,
        bdp_responsable_no_api: String::new(),
        bdp_order_end_type: 0,
        bdp_billing_details: false,
        google_review_url: String::new(),
        telefono_restaurante: String::new(),
        url_reservas: String::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
    }
}

/* El contrato de ModifyArticleAndUpdateProfile exige el ArticleListDataType
 * completo. Este helper pertenece únicamente a las pruebas del simulador:
 * no debe convertirse en una fuente de valores por defecto para producción,
 * porque esos valores deben conservarse mediante GetArticle. */
// Escenario completo de modificación: dividirlo ocultaría el orden de las llamadas al simulador.
#[allow(clippy::too_many_lines)]
fn full_modify_article_data(
    code: i64,
    description: &str,
    dept_code: i64,
    price: f64,
) -> serde_json::Value {
    json!({
        "DeptCode": dept_code,
        "DeptDescription": "Test S2",
        "MenuDish": false,
        "WebArticle": true,
        "POS_SupplementsProfileID": 0,
        "SelfOrdering_CommentsProfileID": 0,
        "SelfOrdering_SupplementsProfileID": 0,
        "POS_MenuID": 0,
        "POS_FastfoodID": 0,
        "POS_PackID": 0,
        "Is_Inventoriable": true,
        "BuyTAVCode": 0,
        "BuyTAVPer": 0,
        "TAVCode": 1,
        "TAVPer": 10,
        "AuxPrinters": "",
        "Commissionable": false,
        "ModifiablePrice": false,
        "DontPrintTicketValue0": false,
        "Weight": false,
        "DontNotifyUnitsPrice0": false,
        "NotifyModifyPriceUnits": false,
        "TwoForOne": false,
        "POS_CommentsProfileID": 0,
        "ErrorMessage": "",
        "PriceConfirmation": false,
        "FreeDescription": false,
        "IsCombinable": false,
        "CombinedDescription": "",
        "CombBasePrice1": 0,
        "CombBasePrice2": 0,
        "CombBasePrice3": 0,
        "CombBasePrice4": 0,
        "CombBasePrice5": 0,
        "CombAuxPrice1": 0,
        "CombAuxPrice2": 0,
        "CombAuxPrice3": 0,
        "CombAuxPrice4": 0,
        "CombAuxPrice5": 0,
        "ActivateAlwaysCombined": false,
        "MandatoryCombined": false,
        "CombinedAssocType": 0,
        "CombinedDepartmentAssoc": 0,
        "CombinedDepartmentAssocDescription": "",
        "CombinedMaxiscreenAssoc": 0,
        "CombinedMaxiscreenAssocDescription": "",
        "ApplyDiscountsInComb": false,
        "ArtDescription": description,
        "Price1": price,
        "Price2": 0,
        "Price3": 0,
        "Price4": 0,
        "Price5": 0,
        "Dct1": 0,
        "Dct2": 0,
        "Dct3": 0,
        "Dct4": 0,
        "Dct5": 0,
        "GraphDescrip1": "",
        "GraphDescrip2": "",
        "GraphDescrip3": "",
        "ExtendedArtDescription": "",
        "Proportion1Description": "",
        "Proportion2Active": false,
        "Proportion3Active": false,
        "Proportion4Active": false,
        "Proportion5Active": false,
        "Proportion6Active": false,
        "Proportion7Active": false,
        "Proportion8Active": false,
        "Proportion9Active": false,
        "Proportion2Amount": 0,
        "Proportion3Amount": 0,
        "Proportion4Amount": 0,
        "Proportion5Amount": 0,
        "Proportion6Amount": 0,
        "Proportion7Amount": 0,
        "Proportion8Amount": 0,
        "Proportion9Amount": 0,
        "Proportion2Description": "",
        "Proportion3Description": "",
        "Proportion4Description": "",
        "Proportion5Description": "",
        "Proportion6Description": "",
        "Proportion7Description": "",
        "Proportion8Description": "",
        "Proportion9Description": "",
        "Proportion2Price1": 0,
        "Proportion3Price1": 0,
        "Proportion4Price1": 0,
        "Proportion5Price1": 0,
        "Proportion6Price1": 0,
        "Proportion7Price1": 0,
        "Proportion8Price1": 0,
        "Proportion9Price1": 0,
        "Proportion2Price2": 0,
        "Proportion3Price2": 0,
        "Proportion4Price2": 0,
        "Proportion5Price2": 0,
        "Proportion6Price2": 0,
        "Proportion7Price2": 0,
        "Proportion8Price2": 0,
        "Proportion9Price2": 0,
        "Proportion2Price3": 0,
        "Proportion3Price3": 0,
        "Proportion4Price3": 0,
        "Proportion5Price3": 0,
        "Proportion6Price3": 0,
        "Proportion7Price3": 0,
        "Proportion8Price3": 0,
        "Proportion9Price3": 0,
        "Proportion2Price4": 0,
        "Proportion3Price4": 0,
        "Proportion4Price4": 0,
        "Proportion5Price4": 0,
        "Proportion6Price4": 0,
        "Proportion7Price4": 0,
        "Proportion8Price4": 0,
        "Proportion9Price4": 0,
        "Proportion2Price5": 0,
        "Proportion3Price5": 0,
        "Proportion4Price5": 0,
        "Proportion5Price5": 0,
        "Proportion6Price5": 0,
        "Proportion7Price5": 0,
        "Proportion8Price5": 0,
        "Proportion9Price5": 0,
        "Proportion2PluDiscount": 0,
        "Proportion2PluDiscountDescription": "",
        "Proportion3PluDiscount": 0,
        "Proportion3PluDiscountDescription": "",
        "Proportion4PluDiscount": 0,
        "Proportion4PluDiscountDescription": "",
        "Proportion5PluDiscount": 0,
        "Proportion5PluDiscountDescription": "",
        "Proportion6PluDiscount": 0,
        "Proportion6PluDiscountDescription": "",
        "Proportion7PluDiscount": 0,
        "Proportion7PluDiscountDescription": "",
        "Proportion8PluDiscount": 0,
        "Proportion8PluDiscountDescription": "",
        "Proportion9PluDiscount": 0,
        "Proportion9PluDiscountDescription": "",
        "ApplyDiscountsInProp": false,
        "NotAllowedAsInvitation": false,
        "ArtCode": code
    })
}

/* ═══════════════════════════════════════════════════════════════════
 * 1. HEALTH, LOGIN, VERSION
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_health_check() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let health = client.health().await.expect("health should succeed");
    assert!(health.is_alive, "Simulador debe reportar is_alive=true");
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_login_returns_token() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let session = client.login().await.expect("login should succeed");
    assert!(!session.token.is_empty(), "Token no debe estar vacío");
    assert!(session.expires_in_seconds > 0);
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_login_cached() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let s1 = client.login().await.unwrap();
    let s2 = client.login().await.unwrap();
    assert_eq!(s1.token, s2.token, "Segundo login debe usar caché");
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_get_version() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let version = client
        .get_version()
        .await
        .expect("get_version should succeed");
    assert!(version.revision.contains("SIMULATOR"));
}

/* ═══════════════════════════════════════════════════════════════════
 * 2. CATÁLOGO (LECTURA)
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_export_articles() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let response = client
        .export_articles(&BdpExportArticlesRequest::all_web_articles(1))
        .await
        .expect("export_articles should succeed");
    let articles = response["Articles"]
        .as_array()
        .expect("Articles should be array");
    assert!(
        !articles.is_empty(),
        "Debe haber al menos 1 artículo fixture"
    );
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_export_customers() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let response = client
        .export_customers(&BdpExportCustomersRequest::default())
        .await
        .expect("export_customers should succeed");
    let customers = response["Customers"]
        .as_array()
        .expect("Customers should be array");
    assert_ne!(customers.len(), 0);
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_get_tenders() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let response = client
        .get_tenders()
        .await
        .expect("get_tenders should succeed");
    assert!(response["Tenders"].as_array().is_some());
}

/* ═══════════════════════════════════════════════════════════════════
 * 3. CREAR COMANDA (CreateOrder)
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_create_order() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let request = BdpCreateOrderRequest {
        employee_id: 1,
        items_profile_id: 1,
        order_end_type: 0,
        order_operation_type: 0,
        invoice: Some(false),
        order: json!({
            "MarketId": 77,
            "MarketplaceOrderId": "GTEST0000000001",
            "PosId": 1,
            "Total": 15.50,
            "Items": [{"Id": 1001, "Name": "Café", "Units": 2, "Price": 7.75, "Total": 15.50}]
        }),
    };

    let response = client
        .create_order(&request)
        .await
        .expect("create_order should succeed");
    let order_id = response["OrderId"]
        .as_i64()
        .expect("OrderId should be integer");
    assert!(order_id > 0, "OrderId debe ser positivo");
    assert!(
        response["Order"].is_object(),
        "Respuesta debe incluir Order"
    );
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_create_order_idempotent() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let request = BdpCreateOrderRequest {
        employee_id: 1,
        items_profile_id: 1,
        order_end_type: 0,
        order_operation_type: 0,
        invoice: Some(false),
        order: json!({
            "MarketId": 77,
            "MarketplaceOrderId": "GIDEMPOT0000001",
            "PosId": 1, "Total": 10.0,
            "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 10.0, "Total": 10.0}]
        }),
    };

    let r1 = client.create_order(&request).await.unwrap();
    let r2 = client.create_order(&request).await.unwrap();
    assert_eq!(
        r1["OrderId"], r2["OrderId"],
        "Mismo MarketplaceOrderId → mismo OrderId"
    );
    assert!(
        r2["Duplicate"].as_bool().unwrap_or(false),
        "Segunda llamada debe marcar Duplicate"
    );

    /* Tercer llamada con diferente payload → debe fallar con error de conflicto */
    let mut conflict_request = request.clone();
    conflict_request.order["Total"] = json!(999.0);
    let r3 = client.create_order(&conflict_request).await;
    assert!(r3.is_err(), "Payload diferente debe ser rechazado");
}

/* ═══════════════════════════════════════════════════════════════════
 * 4. FLUJO COMPLETO: CREAR → PAGAR → FACTURAR
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
#[allow(clippy::too_many_lines)]
async fn simulator_full_lifecycle_create_pay_invoice() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    /* 1. Crear comanda */
    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GE2E_LIFECYCLE01",
                "PosId": 1, "Total": 25.0,
                "Items": [{"Id": 1001, "Name": "Menu", "Units": 1, "Price": 25.0, "Total": 25.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();
    assert!(order_id > 0);

    /* 2. Verificar estado pendiente */
    let get_resp = client
        .get_order(&BdpGetOrderRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
        })
        .await
        .unwrap();
    let status = get_resp["Order"]["Status"].as_i64().unwrap_or(-1);
    assert_eq!(
        status, 0,
        "Orden recién creada debe estar pendiente (Status=0)"
    );

    /* 3. Pago parcial */
    let pay1_resp = client
        .add_order_payment(&BdpAddOrderPaymentRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            payment: BdpOrderPayment {
                tender_id: 1,
                amount: Decimal::from(15),
                payment_id: "PE2E-PARTIAL-1".into(),
            },
            invoice: None,
            pos_id: Some(1),
            employee_id: Some(1),
            invoice_parameters: None,
        })
        .await
        .unwrap();
    let balance1 = pay1_resp["Balance"].as_f64().unwrap_or(-1.0);
    assert!(
        (balance1 - 10.0).abs() < 0.01,
        "Saldo después de pago parcial debe ser ~10.0, fue {balance1}"
    );

    /* 4. Pago restante */
    let pay2_resp = client
        .add_order_payment(&BdpAddOrderPaymentRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            payment: BdpOrderPayment {
                tender_id: 1,
                amount: Decimal::from(10),
                payment_id: "PE2E-REMAINING-1".into(),
            },
            invoice: None,
            pos_id: Some(1),
            employee_id: Some(1),
            invoice_parameters: None,
        })
        .await
        .unwrap();
    let balance2 = pay2_resp["Balance"].as_f64().unwrap_or(-1.0);
    assert!(
        (balance2 - 0.0).abs() < 0.01,
        "Saldo después de pago completo debe ser 0.0, fue {balance2}"
    );

    /* 5. Facturar */
    let inv_resp = client
        .invoice_order(&BdpInvoiceOrderRequest {
            pos_id: 1,
            employee_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            invoice_parameters: None,
        })
        .await
        .unwrap();
    let invoice_number = inv_resp["InvoiceNumber"]
        .as_str()
        .expect("InvoiceNumber debe existir");
    assert!(
        invoice_number.starts_with("SIM-"),
        "InvoiceNumber formato SIM-XXXXXX"
    );

    /* 6. Verificar estado final */
    let final_resp = client
        .get_order(&BdpGetOrderRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
        })
        .await
        .unwrap();
    assert_eq!(
        final_resp["Order"]["Status"].as_i64().unwrap(),
        3,
        "Orden facturada → Status=3"
    );
    assert_eq!(
        final_resp["Order"]["InvoiceNumber"].as_str().unwrap(),
        invoice_number
    );
    assert_eq!(
        final_resp["Order"]["Payments"].as_array().unwrap().len(),
        2,
        "Debe tener 2 pagos registrados"
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 5. PAGOS PARCIALES Y SOBREPAGO
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_overpayment_rejected() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GOVERPAY0000001",
                "PosId": 1, "Total": 10.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 10.0, "Total": 10.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();

    let result = client
        .add_order_payment(&BdpAddOrderPaymentRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            payment: BdpOrderPayment {
                tender_id: 1,
                amount: Decimal::from(20),
                payment_id: "POVERPAY001".into(),
            },
            invoice: None,
            pos_id: Some(1),
            employee_id: Some(1),
            invoice_parameters: None,
        })
        .await;

    assert!(result.is_err(), "Sobrepago debe ser rechazado");
    let err_msg = format!("{}", result.unwrap_err());
    assert!(
        err_msg.contains("saldo pendiente") || err_msg.contains("superior"),
        "Error debe mencionar saldo: {err_msg}"
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 6. CANCELACIÓN
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_cancel_order() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GCANCEL00000001",
                "PosId": 1, "Total": 5.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 5.0, "Total": 5.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();

    let cancel_resp = client
        .cancel_order(&BdpCancelOrderRequest {
            pos_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
        })
        .await
        .expect("cancel should succeed");

    assert_eq!(
        cancel_resp["Order"]["Status"].as_i64().unwrap(),
        2,
        "Orden cancelada → Status=2"
    );
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_cancel_already_invoiced_fails() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    /* Crear, pagar y facturar */
    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GCANINV0000001",
                "PosId": 1, "Total": 5.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 5.0, "Total": 5.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();
    client
        .add_order_payment(&BdpAddOrderPaymentRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            payment: BdpOrderPayment {
                tender_id: 1,
                amount: Decimal::from(5),
                payment_id: "PCINV01".into(),
            },
            invoice: None,
            pos_id: Some(1),
            employee_id: Some(1),
            invoice_parameters: None,
        })
        .await
        .unwrap();
    client
        .invoice_order(&BdpInvoiceOrderRequest {
            pos_id: 1,
            employee_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            invoice_parameters: None,
        })
        .await
        .unwrap();

    /* Intentar cancelar → debe fallar */
    let result = client
        .cancel_order(&BdpCancelOrderRequest {
            pos_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
        })
        .await;

    assert!(result.is_err(), "Cancelar orden facturada debe fallar");
    let err = format!("{}", result.unwrap_err());
    assert!(
        err.contains("facturada") || err.contains("cancel"),
        "Error debe mencionar estado: {err}"
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 7. CLIENTES
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_create_customer() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let resp = client
        .create_customer(&BdpCreateCustomerRequest {
            code: 9001,
            fiscal_name: "Test Rust SL".into(),
            commercial_name: "Test".into(),
            address: String::new(),
            post_code: String::new(),
            town: String::new(),
            province: String::new(),
            land_line: String::new(),
            mobile_phone: "600000000".into(),
            fin: String::new(),
            fin_type: 1,
            email: "test@example.invalid".into(),
            per_discount: 0.0,
            payment_mode: 1,
            representative: 1,
            area_code: 1,
            tav_code: 1,
            rate_code: 1,
            overwrite: false,
        })
        .await
        .expect("create_customer should succeed");

    assert_eq!(resp["ErrorMessage"].as_str().unwrap_or(""), "");
    assert!(resp["Customer"].is_object());
}

/* ═══════════════════════════════════════════════════════════════════
 * 8. FAULT INJECTION — ERRORES HTTP
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_fault_http_500_on_create_order() {
    skip_if_no_simulator!(_g);
    inject_fault("/API/Orders/Create", json!({"http_status": 500})).await;

    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let result = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GFAULT50000001",
                "PosId": 1, "Total": 5.0,
                "Items": [{"Id": 1001, "Name": "X", "Units": 1, "Price": 5.0, "Total": 5.0}]
            }),
        })
        .await;

    assert!(result.is_err());
    match result.unwrap_err() {
        BdpWeblinkError::Api { status, .. } => assert_eq!(status, 500),
        other => panic!("Esperaba Api error, obtuvo: {other}"),
    }
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_fault_remote_error_on_create_order() {
    skip_if_no_simulator!(_g);
    inject_fault(
        "/API/Orders/Create",
        json!({"remote_error": "[300035] serie no válida"}),
    )
    .await;

    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let result = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GFAULTREM00001",
                "PosId": 1, "Total": 5.0,
                "Items": [{"Id": 1001, "Name": "X", "Units": 1, "Price": 5.0, "Total": 5.0}]
            }),
        })
        .await;

    assert!(result.is_err());
    match result.unwrap_err() {
        BdpWeblinkError::Remote(msg) => {
            assert!(msg.contains("300035"), "Error debe contener código: {msg}");
        }
        other => panic!("Esperaba Remote error, obtuvo: {other}"),
    }
}

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_fault_invalid_json() {
    skip_if_no_simulator!(_g);
    inject_fault("/API/Orders/Get", json!({"invalid_json": true})).await;

    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let result = client
        .get_order(&BdpGetOrderRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(1),
        })
        .await;

    assert!(result.is_err(), "JSON inválido debe causar error");
    match result.unwrap_err() {
        BdpWeblinkError::Http(msg) => assert!(
            msg.contains("JSON") || msg.contains("invalida") || msg.contains("respuesta"),
            "Error: {msg}"
        ),
        other => panic!("Esperaba Http error, obtuvo: {other}"),
    }
}

/* ═══════════════════════════════════════════════════════════════════
 * 9. RECONCILIACIÓN (apply_then_disconnect)
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_reconcile_after_disconnect() {
    skip_if_no_simulator!(_g);
    inject_fault("/API/Orders/Create", json!({"apply_then_disconnect": true})).await;

    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let request = BdpCreateOrderRequest {
        employee_id: 1,
        items_profile_id: 1,
        order_end_type: 0,
        order_operation_type: 0,
        invoice: Some(false),
        order: json!({
            "MarketId": 77,
            "MarketplaceOrderId": "GRECON000000001",
            "PosId": 1, "Total": 10.0,
            "Items": [{"Id": 1001, "Name": "Recon", "Units": 1, "Price": 10.0, "Total": 10.0}]
        }),
    };

    /* El envío debe fallar (disconnect) */
    let result = client.create_order(&request).await;
    assert!(
        result.is_err(),
        "Disconnect debe causar error de transporte"
    );

    /* Pero la orden debe existir en el simulador → reconciliable por MarketplaceOrderId */
    let get_resp = client
        .get_order(&BdpGetOrderRequest {
            order_identifier: BdpOrderIdentifier::by_market(77, "GRECON000000001"),
        })
        .await
        .expect("GetOrder por MarketplaceOrderId debe funcionar tras disconnect");

    let order_id = get_resp["Order"]["OrderId"]
        .as_i64()
        .or_else(|| get_resp["OrderId"].as_i64())
        .filter(|id| *id > 0);
    assert!(
        order_id.is_some(),
        "Orden debe existir en simulador a pesar del disconnect"
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 10. FACTURACIÓN SIN PAGO → RECHAZADA
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_invoice_without_payment_rejected() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GINVNOPAY00001",
                "PosId": 1, "Total": 10.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 10.0, "Total": 10.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();

    let result = client
        .invoice_order(&BdpInvoiceOrderRequest {
            pos_id: 1,
            employee_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            invoice_parameters: None,
        })
        .await;

    assert!(result.is_err(), "Facturar sin pagar debe fallar");
    let err = format!("{}", result.unwrap_err());
    assert!(
        err.contains("saldo") || err.contains("pendiente"),
        "Error debe mencionar saldo: {err}"
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 11. PAGO A ORDEN INEXISTENTE
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_payment_to_nonexistent_order() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let result = client
        .add_order_payment(&BdpAddOrderPaymentRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(999_999),
            payment: BdpOrderPayment {
                tender_id: 1,
                amount: Decimal::from(10),
                payment_id: "PNOEXIST001".into(),
            },
            invoice: None,
            pos_id: Some(1),
            employee_id: Some(1),
            invoice_parameters: None,
        })
        .await;

    assert!(result.is_err(), "Pago a orden inexistente debe fallar");
    let err = format!("{}", result.unwrap_err());
    assert!(
        err.contains("inexistente") || err.contains("error"),
        "Error debe mencionar orden inexistente: {err}"
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 12. FACTURA IDEMPOTENTE
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_invoice_idempotent() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    /* Crear y pagar */
    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GINVIDEMPOT001",
                "PosId": 1, "Total": 10.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 10.0, "Total": 10.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();
    client
        .add_order_payment(&BdpAddOrderPaymentRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            payment: BdpOrderPayment {
                tender_id: 1,
                amount: Decimal::from(10),
                payment_id: "PIDEMPOT01".into(),
            },
            invoice: None,
            pos_id: Some(1),
            employee_id: Some(1),
            invoice_parameters: None,
        })
        .await
        .unwrap();

    /* Facturar dos veces */
    let inv1 = client
        .invoice_order(&BdpInvoiceOrderRequest {
            pos_id: 1,
            employee_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            invoice_parameters: None,
        })
        .await
        .unwrap();
    let inv2 = client
        .invoice_order(&BdpInvoiceOrderRequest {
            pos_id: 1,
            employee_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            invoice_parameters: None,
        })
        .await
        .unwrap();

    assert_eq!(
        inv1["InvoiceNumber"].as_str().unwrap(),
        inv2["InvoiceNumber"].as_str().unwrap(),
        "Factura idempotente debe devolver mismo InvoiceNumber"
    );
    assert!(
        inv2["Duplicate"].as_bool().unwrap_or(false),
        "Segunda factura debe marcar Duplicate"
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 13. GETORDER POR MARKETPLACE ID
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_get_order_by_marketplace_id() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let mkt_id = "GMKTLOOKUP0001";
    client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": mkt_id,
                "PosId": 1, "Total": 5.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 5.0, "Total": 5.0}]
            }),
        })
        .await
        .unwrap();

    let resp = client
        .get_order(&BdpGetOrderRequest {
            order_identifier: BdpOrderIdentifier::by_market(77, mkt_id),
        })
        .await
        .unwrap();

    assert_eq!(
        resp["Order"]["MarketplaceOrderId"].as_str().unwrap(),
        mkt_id
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 14. PAGO — VERIFICAR BALANCE EN RESPUESTA
 * ═══════════════════════════════════════════════════════════════════ */

#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_payment_returns_balance() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GPAYBAL00000001",
                "PosId": 1, "Total": 10.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 10.0, "Total": 10.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();

    let pay_resp = client
        .add_order_payment(&BdpAddOrderPaymentRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            payment: BdpOrderPayment {
                tender_id: 1,
                amount: Decimal::from(10),
                payment_id: "PPAYBAL001".into(),
            },
            invoice: None,
            pos_id: Some(1),
            employee_id: Some(1),
            invoice_parameters: None,
        })
        .await
        .unwrap();

    assert!(
        pay_resp["Balance"].as_f64().is_some(),
        "Respuesta debe incluir Balance"
    );
    assert!(
        (pay_resp["Balance"].as_f64().unwrap() - 0.0).abs() < 0.01,
        "Balance debe ser 0 tras pago completo"
    );
}

/* ═══════════════════════════════════════════════════════════════════
 * 15. FAULT: delay_ms — TIMEOUT HANDLING (R4)
 * ═══════════════════════════════════════════════════════════════════ */

/* [R4] Verifica que el cliente HTTP (timeout 20s) maneja correctamente
 * respuestas lentas inyectadas por el simulador. El fault delay_ms añade
 * artificial latency; si excede el timeout, debe mapearse a BdpWeblinkError::Http. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_fault_delay_ms_causes_timeout() {
    skip_if_no_simulator!(_g);
    /* 25s > 20s timeout del HTTP_CLIENT en bdp_weblink.rs */
    inject_fault("/API/Orders/Get", json!({"delay_ms": 25000})).await;

    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let result = tokio::time::timeout(
        Duration::from_secs(22),
        client.get_order(&BdpGetOrderRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(1),
        }),
    )
    .await;

    match result {
        Ok(inner) => {
            assert!(inner.is_err(), "Con delay_ms 25s, debe retornar error");
            match inner.unwrap_err() {
                BdpWeblinkError::Http(msg) => {
                    assert!(
                        msg.contains("timed out")
                            || msg.contains("timeout")
                            || msg.contains("error"),
                        "Error HTTP debe mencionar timeout: {msg}"
                    );
                }
                other => panic!("Esperaba Http error por timeout, obtuvo: {other}"),
            }
        }
        Err(elapsed) => {
            /* tokio timeout reached — el cliente HTTP colgó más de 22s,
             * lo cual es un bug (timeout debería ser 20s). */
            panic!("El test colgó >22s — el timeout del HTTP_CLIENT no funciona: {elapsed}");
        }
    }
}

/* ═══════════════════════════════════════════════════════════════════
 * 16. [049A-1/FASE 2/S2] HAPPY PATH Q2.1–Q2.13 CONTRA EL SIMULADOR
 *
 * Matriz de las 13 escrituras del padre (039A-1 §7 Q2):
 *   Q2.1  CreateArticlesAndUpdateProfiles  → simulator_create_article_happy_path
 *   Q2.2  ModifyArticleAndUpdateProfile +
 *         ModifyPricesArticles              → simulator_modify_article_and_prices_happy_path
 *   Q2.3  CreateDepartment                  → simulator_create_department_happy_path
 *   Q2.4  CreateOrder (comanda)             → simulator_create_order (+ idempotente)
 *   Q2.5  AddOrderPayment                   → simulator_full_lifecycle… (contrato) +
 *                                            simulator_subscription_blocked_* (⏸ suscripción)
 *   Q2.6  InvoiceOrder                      → ídem
 *   Q2.7  AddOrderTip                       → simulator_add_order_tip_happy_path
 *   Q2.8  AddPoints                         → simulator_add_points_happy_path
 *   Q2.9  UpdateStock + UpdateMassiveInventory → simulator_stock_update_and_massive_happy_path
 *   Q2.10 CallWaiter                        → simulator_call_waiter_happy_path
 *   Q2.11 CancelOrder                       → simulator_cancel_order (contrato) +
 *                                            simulator_subscription_blocked_* (⏸ suscripción)
 *   Q2.12 Reintento manual desde Sincronización → suite `tests/bdp_push.rs` (13 tests, cola:
 *                                            pendiente → reintento manual único → error visible,
 *                                            sin auto-flush); escenario UI completo en S8.
 *   Q2.13 push_modalidad + arming           → suite `tests/bdp_write_guard.rs` (4 tests: arm →
 *                                            consumir → auditar → cerrar a read_only antes del
 *                                            HTTP; cupo 1; expiry 5 min; lock advisory).
 *
 * Verificación local por operación: estado del simulador (vía lecturas del
 * propio cliente) + asserts de no-duplicación. La verificación de mapa/cola/
 * ledger/auditoría local por op vive en las suites bdp_push/bdp_write_guard.
 * ═══════════════════════════════════════════════════════════════════ */

/* Q2.1 — CreateArticlesAndUpdateProfiles: alta de artículo con código propio
 * y verificación de que el simulador lo guarda exactamente una vez. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_create_article_happy_path() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let resp = client
        .create_articles_and_update_profiles(&BdpCreateArticlesRequest {
            automatic_code: false,
            article_data: json!({
                "ArtCode": 910_001,
                "ArtDescription": "Articulo S2 Q2.1",
                "DeptCode": 2,
                "DeptDescription": "Test S2",
                "Price1": 3.50,
                "WebArticle": true,
            }),
            profiles_list: None,
            all_profiles: Some(true),
        })
        .await
        .expect("create article should succeed");
    assert_eq!(resp["ErrorMessage"].as_str().unwrap_or(""), "");
    assert!(
        resp["ListaErroresArticulo"].as_array().is_some(),
        "Respuesta debe incluir ListaErroresArticulo"
    );

    /* Verificar en el simulador (lectura vía el propio cliente) */
    let exported = client
        .export_articles(&BdpExportArticlesRequest::all_web_articles(1))
        .await
        .unwrap();
    let codes: Vec<i64> = exported["Articles"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["Code"].as_str().and_then(|c| c.parse().ok()))
        .collect();
    assert!(
        codes.contains(&910_001),
        "Artículo 910001 debe existir en el simulador"
    );
    assert_eq!(
        codes.iter().filter(|c| **c == 910_001).count(),
        1,
        "Sin duplicados: 910001 exactamente una vez"
    );
}

/* Q2.2 — ModifyArticleAndUpdateProfile + ModifyPricesArticles: modificar
 * descripción y precios de un artículo recién creado.
 *
 * IMPORTANTE (contrato 2026-09-06): ModifyArticleAndUpdateProfile exige el
 * ArticleData COMPLETO (~100 campos del ArticleListDataType, no solo los que
 * se modifican). Este test replica el patrón seguro: GetArticle → merge →
 * Modify. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_modify_article_and_prices_happy_path() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    /* 1) Crear artículo con payload completo (mínimo viable + defaults). */
    client
        .create_articles_and_update_profiles(&BdpCreateArticlesRequest {
            automatic_code: false,
            article_data: full_modify_article_data(910_002, "Articulo S2 Q2.2", 2, 5.25),
            profiles_list: None,
            all_profiles: Some(true),
        })
        .await
        .expect("create article should succeed");

    /* 2) Leer el artículo completo desde GetArticle y modificar descripción. */
    let get_resp = client
        .get_article(&BdpGetArticleRequest { art_code: 910_002 })
        .await
        .expect("get article debe funcionar tras create");
    let mut article_data = get_resp["ArticleData"].clone();
    article_data["ArtDescription"] = json!("Modificado S2 via GetArticle+merge");

    let mod_resp = client
        .modify_article_and_update_profile(&BdpModifyArticleRequest {
            article_data,
            profiles_list: Some(json!([{ "Profile": 1, "ProfileName": "PERFIL 1" }])),
            all_profiles: Some(false),
        })
        .await
        .expect("modify article debe funcionar con ArticleData completo");
    assert_eq!(mod_resp["ErrorMessage"].as_str().unwrap_or(""), "");

    /* 3) Modificar precios y verificar. */
    let prices_resp = client
        .modify_prices_articles(&BdpModifyPricesRequest {
            articles_data_list: json!([{"Article": 910_002, "Price1": 5.25}]),
        })
        .await
        .expect("modify prices should succeed");
    assert_eq!(prices_resp["ErrorMessage"].as_str().unwrap_or(""), "");

    /* 4) Verificar descripción actualizada en el simulador. */
    let exported = client
        .export_articles(&BdpExportArticlesRequest::all_web_articles(1))
        .await
        .unwrap();
    let item = exported["Articles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["Code"].as_str() == Some("910002"))
        .expect("Artículo 910002 debe existir");
    assert_eq!(
        item["ArtDescription"].as_str().unwrap_or(""),
        "Modificado S2 via GetArticle+merge",
        "La descripción debe reflejar la modificación"
    );
}

/* Q2.3 — CreateDepartment: alta de departamento y verificación en export. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_create_department_happy_path() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let resp = client
        .create_department(&BdpCreateDepartmentRequest {
            code: 910_001,
            description: "Depto S2 Q2.3".into(),
            short_description: "S2".into(),
            graph_description1: String::new(),
            graph_description2: String::new(),
            graph_description3: String::new(),
            printer_level: 1,
            overwrite: false,
        })
        .await
        .expect("create department should succeed");
    assert_eq!(resp["ErrorMessage"].as_str().unwrap_or(""), "");

    let exported = client
        .export_departments(&BdpExportDepartmentsRequest::default())
        .await
        .unwrap();
    let codes: Vec<i64> = exported["Departments"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["Code"].as_i64())
        .collect();
    assert!(
        codes.contains(&910_001),
        "Departamento 910001 debe existir en el simulador"
    );
    assert_eq!(
        codes.iter().filter(|c| **c == 910_001).count(),
        1,
        "Sin duplicados: 910001 exactamente una vez"
    );
}

/* Q2.7 — AddOrderTip: propina sobre una comanda creada. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_add_order_tip_happy_path() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GS2TIP00000001",
                "PosId": 1, "Total": 10.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 10.0, "Total": 10.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();

    let tip_resp = client
        .add_order_tip(&BdpAddOrderTipRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            amount: Decimal::from(2),
            add_tip: true,
        })
        .await
        .expect("add tip should succeed");
    assert_eq!(tip_resp["ErrorMessage"].as_str().unwrap_or(""), "");

    let get_resp = client
        .get_order(&BdpGetOrderRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
        })
        .await
        .unwrap();
    assert!(
        (get_resp["Order"]["Tip"].as_f64().unwrap_or(-1.0) - 2.0).abs() < 0.01,
        "Propina debe quedar registrada en la comanda"
    );
}

/* Q2.8 — AddPoints: puntos de fidelización y verificación por GetPoints. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_add_points_happy_path() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let resp = client
        .add_points(&BdpAddPointsRequest {
            customer: 100,
            points_added: Decimal::new(55, 1),
            reason: "S2 Q2.8 test".into(),
        })
        .await
        .expect("add points should succeed");
    assert_eq!(resp["ErrorMessage"].as_str().unwrap_or(""), "");
    assert!(
        (resp["Points"].as_f64().unwrap_or(-1.0) - 5.5).abs() < 0.01,
        "Respuesta debe reflejar los puntos acumulados"
    );

    let get_resp = client
        .get_points(&BdpGetPointsRequest { customer: 100 })
        .await
        .unwrap();
    assert!(
        (get_resp["Points"].as_f64().unwrap_or(-1.0) - 5.5).abs() < 0.01,
        "GetPoints debe devolver los puntos acumulados"
    );
}

/* Q2.10 — CallWaiter: llamada de camarero desde el plano de sala. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_call_waiter_happy_path() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let resp = client
        .call_waiter(&BdpCallWaiterRequest { table: 1, room: 1 })
        .await
        .expect("call waiter should succeed");
    assert_eq!(resp["ErrorMessage"].as_str().unwrap_or(""), "");
}

/* Q2.9 — UpdateStock + UpdateMassiveInventory: deltas de stock verificados
 * por GetStock (relativos, sin asumir el stock inicial del fixture). */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_stock_update_and_massive_happy_path() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let article: i64 = 1_000_000_000_001;
    let before = simulator_stock_of(&client, article).await;

    client
        .update_stock(&BdpUpdateStockRequest {
            article,
            altern: 0,
            units: Decimal::from(3),
            cod_reg: 1,
            store: 1,
            date_reg: "2026-09-05T10:00:00".into(),
        })
        .await
        .expect("update stock should succeed");
    let after_single = simulator_stock_of(&client, article).await;
    assert!(
        (after_single - before - 3.0).abs() < 0.01,
        "UpdateStock debe sumar 3 unidades ({before} → {after_single})"
    );

    client
        .update_massive_inventory(&BdpMassiveStockRequest {
            cod_reg: 1,
            store: 1,
            date_reg: "2026-09-05T10:05:00".into(),
            articles_list: vec![BdpStockInfoEntry {
                article,
                units: Decimal::from(2),
            }],
        })
        .await
        .expect("update massive inventory should succeed");
    let after_massive = simulator_stock_of(&client, article).await;
    assert!(
        (after_massive - after_single - 2.0).abs() < 0.01,
        "UpdateMassiveInventory debe sumar 2 unidades ({after_single} → {after_massive})"
    );
}

/* Q2.5/Q2.6/Q2.11 — Suscripción inactiva (bloqueo externo, padre §7):
 * pago, factura y cancelación responden "Subscripción no activada" → el
 * cliente devuelve Remote honesto y el simulador NO cambia estado (cero
 * daño, cero reintentos: cada fault se consume en una sola llamada).
 * La clasificación a `pendiente_suscripcion` SIN reintento automático la
 * prueba la suite `tests/bdp_push.rs` (ESTADO_PENDIENTE_SUSCRIPCION,
 * reintentos=1, solo manual). */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
// Flujo de suscripción bloqueada de principio a fin: dividirlo ocultaría la secuencia de estados.
#[allow(clippy::too_many_lines)]
async fn simulator_subscription_blocked_payment_invoice_cancel() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let order_resp = client
        .create_order(&BdpCreateOrderRequest {
            employee_id: 1,
            items_profile_id: 1,
            order_end_type: 0,
            order_operation_type: 0,
            invoice: Some(false),
            order: json!({
                "MarketId": 77,
                "MarketplaceOrderId": "GS2SUB00000001",
                "PosId": 1, "Total": 10.0,
                "Items": [{"Id": 1001, "Name": "Test", "Units": 1, "Price": 10.0, "Total": 10.0}]
            }),
        })
        .await
        .unwrap();
    let order_id = order_resp["OrderId"].as_i64().unwrap();

    /* Q2.5 — pago bloqueado por suscripción */
    inject_fault(
        "/API/Orders/Payment/Add",
        json!({"remote_error": "Subscripción no activada"}),
    )
    .await;
    let pay_result = client
        .add_order_payment(&BdpAddOrderPaymentRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            payment: BdpOrderPayment {
                tender_id: 1,
                amount: Decimal::from(10),
                payment_id: "PSUB01".into(),
            },
            invoice: None,
            pos_id: Some(1),
            employee_id: Some(1),
            invoice_parameters: None,
        })
        .await;
    match pay_result {
        Err(BdpWeblinkError::Remote(msg)) => {
            assert!(
                msg.contains("no activada"),
                "Mensaje de suscripción esperado: {msg}"
            );
        }
        other => panic!("Esperaba Remote por suscripción, obtuvo: {other:?}"),
    }

    /* Q2.6 — factura bloqueada por suscripción */
    inject_fault(
        "/API/Orders/Invoice",
        json!({"remote_error": "Subscripción no activada"}),
    )
    .await;
    let inv_result = client
        .invoice_order(&BdpInvoiceOrderRequest {
            pos_id: 1,
            employee_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
            invoice_parameters: None,
        })
        .await;
    match inv_result {
        Err(BdpWeblinkError::Remote(msg)) => {
            assert!(
                msg.contains("no activada"),
                "Mensaje de suscripción esperado: {msg}"
            );
        }
        other => panic!("Esperaba Remote por suscripción, obtuvo: {other:?}"),
    }

    /* Q2.11 — cancelación bloqueada por suscripción */
    inject_fault(
        "/API/Orders/Cancel",
        json!({"remote_error": "Subscripción no activada"}),
    )
    .await;
    let cancel_result = client
        .cancel_order(&BdpCancelOrderRequest {
            pos_id: 1,
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
        })
        .await;
    match cancel_result {
        Err(BdpWeblinkError::Remote(msg)) => {
            assert!(
                msg.contains("no activada"),
                "Mensaje de suscripción esperado: {msg}"
            );
        }
        other => panic!("Esperaba Remote por suscripción, obtuvo: {other:?}"),
    }

    /* Cero daño: la comanda sigue pendiente, sin pagos, sin factura */
    let final_resp = client
        .get_order(&BdpGetOrderRequest {
            order_identifier: BdpOrderIdentifier::by_order_id(order_id),
        })
        .await
        .unwrap();
    assert_eq!(
        final_resp["Order"]["Status"].as_i64().unwrap(),
        0,
        "La comanda debe seguir pendiente (Status=0): cero daño"
    );
    assert_eq!(
        final_resp["Order"]["Payments"].as_array().unwrap().len(),
        0,
        "No debe haber pagos registrados"
    );
    assert!(
        final_resp["Order"]["InvoiceNumber"].is_null(),
        "No debe haber factura asignada"
    );
}

/* [049A-1/S5] Payload inválido (HTTP 422) contra el simulador: el cliente
 * clasifica el 422 como `Api` (rechazo definitivo del BDP, no transitorio) y
 * el simulador NO crea ningún artículo fantasma: la exportación posterior no
 * contiene el código rechazado. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_payload_invalido_422_no_crea_fantasma() {
    skip_if_no_simulator!(_g);
    inject_fault(
        "/API/Articles/CreateAndUpdateProfiles",
        json!({"http_status": 422}),
    )
    .await;

    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    let result = client
        .create_articles_and_update_profiles(&BdpCreateArticlesRequest {
            automatic_code: false,
            article_data: json!({
                "ArtCode": 920_422,
                "ArtDescription": "Articulo rechazado S5",
                "DeptCode": 2,
                "Price1": 1.00,
            }),
            profiles_list: None,
            all_profiles: Some(true),
        })
        .await;

    match result {
        Err(BdpWeblinkError::Api { status, .. }) => assert_eq!(status, 422),
        other => panic!("Esperaba Api 422 (rechazo definitivo), obtuvo: {other:?}"),
    }

    /* Cero filas fantasma: el 422 no debe haber creado el artículo. */
    let exported = client
        .export_articles(&BdpExportArticlesRequest::all_web_articles(1))
        .await
        .unwrap();
    let codes: Vec<i64> = exported["Articles"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["Code"].as_str().and_then(|c| c.parse().ok()))
        .collect();
    assert!(
        !codes.contains(&920_422),
        "El artículo rechazado no debe existir en el simulador"
    );
}

/* S6 — Q2.1 duplicado deliberado: reenviar idéntico el alta de artículo no
 * produce doble alta: el simulador modela upsert por código (dict), y la
 * exportación posterior muestra el código exactamente una vez. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_duplicate_article_no_doble_alta() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let request = BdpCreateArticlesRequest {
        automatic_code: false,
        article_data: json!({
            "ArtCode": 910_101,
            "ArtDescription": "Articulo S6 idempotente",
            "DeptCode": 2,
            "DeptDescription": "Test S6",
            "Price1": 4.00,
            "WebArticle": true,
        }),
        profiles_list: None,
        all_profiles: Some(true),
    };

    /* Envío idéntico dos veces (misma operación, mismo payload) */
    for _ in 0..2 {
        let resp = client
            .create_articles_and_update_profiles(&request)
            .await
            .expect("create article should succeed");
        assert_eq!(resp["ErrorMessage"].as_str().unwrap_or(""), "");
    }

    /* Efecto único: el código existe exactamente una vez en la exportación */
    let exported = client
        .export_articles(&BdpExportArticlesRequest::all_web_articles(1))
        .await
        .unwrap();
    let codes: Vec<i64> = exported["Articles"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["Code"].as_str().and_then(|c| c.parse().ok()))
        .collect();
    assert_eq!(
        codes.iter().filter(|c| **c == 910_101).count(),
        1,
        "Duplicado deliberado: 910101 exactamente una vez, sin doble alta"
    );
}

/* S6 — Q2.3 duplicado deliberado: reenviar idéntico el alta de departamento
 * sin Overwrite es rechazado honestamente por el simulador ("departamento
 * duplicado") y la exportación muestra el código exactamente una vez. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_duplicate_department_rechazado_honesto() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);
    let request = BdpCreateDepartmentRequest {
        code: 910_101,
        description: "Depto S6 idempotente".into(),
        short_description: "S6".into(),
        graph_description1: String::new(),
        graph_description2: String::new(),
        graph_description3: String::new(),
        printer_level: 1,
        overwrite: false,
    };

    /* Primer envío: alta normal */
    let resp = client
        .create_department(&request)
        .await
        .expect("create department should succeed");
    assert_eq!(resp["ErrorMessage"].as_str().unwrap_or(""), "");

    /* Segundo envío idéntico: rechazo honesto vía Remote, sin duplicado */
    match client.create_department(&request).await {
        Err(BdpWeblinkError::Remote(msg)) => assert_eq!(
            msg, "departamento duplicado",
            "El duplicado debe rechazarse honestamente, no crear doble entidad"
        ),
        other => panic!("Esperaba Remote (duplicado rechazado), obtuvo: {other:?}"),
    }

    /* Efecto único */
    let exported = client
        .export_departments(&BdpExportDepartmentsRequest::default())
        .await
        .unwrap();
    let codes: Vec<i64> = exported["Departments"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["Code"].as_i64())
        .collect();
    assert_eq!(
        codes.iter().filter(|c| **c == 910_101).count(),
        1,
        "Duplicado deliberado: 910101 exactamente una vez"
    );
}

/* S7 — Q2.9 inventario masivo en bordes: 0 ítems, delta negativo y línea con
 * artículo inexistente NO sobreescriben el stock real. El contrato BDP
 * `UpdateMassiveInventory` es de DELTAS (no de reemplazo): un lote vacío es
 * no-op, un delta negativo legítimo se aplica como tal sin corromper, y una
 * línea de un artículo que no existe no toca el stock de los artículos
 * reales. La validación de "no negativos / motivo obligatorio" vive en la
 * app (conteos/guard), no en BDP — aquí se prueba que el BDP simulado no
 * destruye el estado por un borde. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_massive_inventory_bordes_no_sobreescriben_stock() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    /* Artículo real del fixture con stock conocido (1000000000001). */
    let real: i64 = 1_000_000_000_001;
    let before = simulator_stock_of(&client, real).await;

    /* 1) Lote VACÍO (0 ítems): no-op honesto, no toca el stock real. */
    client
        .update_massive_inventory(&BdpMassiveStockRequest {
            cod_reg: 1,
            store: 1,
            date_reg: "2026-09-05T11:00:00".into(),
            articles_list: vec![],
        })
        .await
        .expect("lote vacío debe aceptarse como no-op (ErrorMessage vacío)");
    let after_vacio = simulator_stock_of(&client, real).await;
    assert!(
        (after_vacio - before).abs() < 0.01,
        "Lote vacío no debe alterar el stock real ({before} → {after_vacio})"
    );

    /* 2) Delta NEGATIVO legítimo: se aplica como delta (conteo honesto),
     *    sin corromper a un valor absurdo. El stock sigue siendo finito y
     *    coherente con el delta aplicado (el BDP es de deltas). */
    client
        .update_massive_inventory(&BdpMassiveStockRequest {
            cod_reg: 1,
            store: 1,
            date_reg: "2026-09-05T11:05:00".into(),
            articles_list: vec![BdpStockInfoEntry {
                article: real,
                units: Decimal::from(-2),
            }],
        })
        .await
        .expect("delta negativo debe aplicarse como delta");
    let after_negativo = simulator_stock_of(&client, real).await;
    assert!(
        (after_negativo - (after_vacio - 2.0)).abs() < 0.01,
        "El delta negativo debe restar 2 ({after_vacio} → {after_negativo})"
    );

    /* 3) Línea con artículo INEXISTENTE: no debe tocar el stock real ni
     *    corromper el conteo del artículo válido. */
    let inexistente: i64 = 999_999_999_999;
    client
        .update_massive_inventory(&BdpMassiveStockRequest {
            cod_reg: 1,
            store: 1,
            date_reg: "2026-09-05T11:10:00".into(),
            articles_list: vec![
                BdpStockInfoEntry {
                    article: real,
                    units: Decimal::from(1),
                },
                BdpStockInfoEntry {
                    article: inexistente,
                    units: Decimal::from(50),
                },
            ],
        })
        .await
        .expect("lote mixto con artículo inexistente debe aceptarse");
    let after_mixto = simulator_stock_of(&client, real).await;
    assert!(
        (after_mixto - (after_negativo + 1.0)).abs() < 0.01,
        "La línea del artículo real debe sumar 1; la inexistente no corrompe \
         ({after_negativo} → {after_mixto})"
    );
}

/* Incidente 200109 (2026-09-05) — remediación simulada: neutralizar un
 * artículo web (WebArticle:true → false) vía ModifyArticleAndUpdateProfile.
 *
 * Réplica local del incidente real: en el BDP del dueño se creó 90000003 con
 * WebArticle:true (único artículo web), lo que rompió ExportArticles con
 * [200109]-ALGUNO DE LOS ARTÍCULOS CONTIENE ERRORES DE VALIDACIÓN. Como no
 * existe DeleteArticle, la única vía de remediación es ModifyArticle con
 * WebArticle:false. Este test valida contra el simulador que:
 *   1) un artículo creado WebArticle:true se puede neutralizar a false vía
 *      ModifyArticleAndUpdateProfile (el merge del simulador lo aplica);
 *   2) tras la neutralización el artículo ya NO aparece como web en el export.
 *
 * El simulador no replica la validación [200109] del export (devuelve todos
 * los artículos sin filtrar), pero sirve como sanity de contrato de la vía
 * Modify → WebArticle:false antes de la escritura real. */
#[tokio::test]
#[ignore = "requiere el simulador BDP local en 127.0.0.1"]
async fn simulator_neutralize_web_article_via_modify() {
    skip_if_no_simulator!(_g);
    let config = simulator_config();
    let client = BdpWeblinkClient::new(&config);

    /* 1) Alta del artículo como WebArticle:true (valor por defecto del
     *    helper), réplica del incidente real 90000003. */
    client
        .create_articles_and_update_profiles(&BdpCreateArticlesRequest {
            automatic_code: false,
            article_data: full_modify_article_data(910_003, "PRUEBA W1 2026-09-05", 1, 1.00),
            profiles_list: Some(json!([{ "Profile": 1, "ProfileName": "PERFIL 1" }])),
            all_profiles: Some(false),
        })
        .await
        .expect("create article should succeed");

    let created = client
        .export_articles(&BdpExportArticlesRequest::all_web_articles(1))
        .await
        .unwrap();
    let created_item = created["Articles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["Code"].as_str() == Some("910003"))
        .expect("910003 debe existir tras el alta");
    assert_eq!(
        created_item["WebArticle"].as_bool(),
        Some(true),
        "910003 debe estar como WebArticle:true tras el alta"
    );

    /* 2) Neutralización vía GetArticle → merge → Modify: se lee el artículo
     *    completo desde el simulador, se modifica solo WebArticle:false y se
     *    envía el ArticleData completo.
     *
     *    [Incidente 200109] ProfilesList explícita + AllProfiles:false es el
     *    patrón canónico del manual (# WEBLINK RESTAPI.md ModifyArticleAnd-
     *    UpdateProfile). AllProfiles:true en Modify causa NullReferenceExcep-
     *    tion en el BDP real. */
    let get_resp = client
        .get_article(&BdpGetArticleRequest { art_code: 910_003 })
        .await
        .expect("get article debe funcionar tras create");
    let mut article_data = get_resp["ArticleData"].clone();
    article_data["WebArticle"] = json!(false);

    let mod_resp = client
        .modify_article_and_update_profile(&BdpModifyArticleRequest {
            article_data,
            profiles_list: Some(json!([{ "Profile": 1, "ProfileName": "PERFIL 1" }])),
            all_profiles: Some(false),
        })
        .await
        .expect("modify to WebArticle:false should succeed");
    assert_eq!(
        mod_resp["ErrorMessage"].as_str().unwrap_or(""),
        "",
        "La neutralización debe responder con ErrorMessage vacío"
    );

    /* 3) Verificación: tras la neutralización el artículo ya no es web. */
    let exported = client
        .export_articles(&BdpExportArticlesRequest::all_web_articles(1))
        .await
        .unwrap();
    let item = exported["Articles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["Code"].as_str() == Some("910003"))
        .expect("910003 debe seguir existiendo tras neutralizar");
    assert_eq!(
        item["WebArticle"].as_bool(),
        Some(false),
        "910003 debe quedar como WebArticle:false tras la neutralización"
    );
}
