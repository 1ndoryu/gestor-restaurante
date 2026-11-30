/* [263A-17] Handlers de configuración del restaurante.
 * GET /api/configuracion — obtener config actual (crea defaults si no existe).
 * PATCH /api/configuracion — actualizar campos parcialmente.
 * [283A-23] GET/PUT /api/configuracion/integraciones — credentials marketing. */

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use validator::Validate;

use crate::errors::AppError;
use crate::middleware::AuthUser;
use crate::models::{
    ActualizarConfiguracionRequest, ActualizarIntegracionesRequest, ConfiguracionRestaurante,
    IntegracionMarketingPublica, UserRole,
};
use crate::repositories::{BdpSyncCursorRepository, BdpWriteArmingRepository, NuevoArmado};
use crate::services::bdp_weblink::{BdpAuthSession, BdpVersionResponse, BdpWeblinkClient};
use crate::services::bdp_weblink_catalog::{
    BdpGetApplicationVersionRequest, APLICACION_LICENCIA_TERMINAL, BDP_PATH_GET_APPLICATION_VERSION,
};
use crate::services::{
    alcance_usa_uuid_propio, entidad_uuid, tipo_destino_de_alcance, BdpBackupService,
    BdpSyncDryRunResponse, BdpSyncPreflightService, ConfiguracionService,
    IntegracionMarketingService,
};
use crate::AppState;

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Serialize, ToSchema)]
pub struct BdpDiagnosticoResponse {
    pub configurado: bool,
    pub sync_habilitado: bool,
    pub modo_operacion: String,
    pub health_ok: bool,
    pub login_ok: bool,
    pub session_expires_in_seconds: Option<i64>,
    pub version: Option<i32>,
    pub sub_version: Option<i32>,
    pub application: Option<String>,
    pub application_description: Option<String>,
    /// [L10/D01] Cuarto valor de la ficha: la licencia 84 del terminal.
    pub licencia_ok: bool,
    pub licencia: Option<BdpLicenciaResponse>,
    pub mensaje: String,
}

/// [L10/D01] Respuesta de `GetApplicationVersion` para la aplicación 84. Misma
/// forma que `GetVersion`: los cuatro valores de la ficha quedan en un solo sitio.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "PascalCase")]
pub struct BdpLicenciaResponse {
    #[serde(default)]
    pub version: i32,
    #[serde(default)]
    pub subversion: i32,
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub application: String,
    #[serde(default)]
    pub application_description: String,
    #[serde(default)]
    pub error_message: String,
}

impl BdpDiagnosticoResponse {
    fn sin_configurar(sync_habilitado: bool) -> Self {
        Self::base(false, sync_habilitado, "BDP no esta configurado")
    }

    fn health_error(sync_habilitado: bool, mensaje: impl Into<String>) -> Self {
        Self::base(true, sync_habilitado, mensaje)
    }

    fn login_error(sync_habilitado: bool, mensaje: impl Into<String>) -> Self {
        Self {
            health_ok: true,
            ..Self::base(true, sync_habilitado, mensaje)
        }
    }

    fn version_error(
        sync_habilitado: bool,
        expires_in_seconds: i64,
        mensaje: impl Into<String>,
    ) -> Self {
        Self {
            health_ok: true,
            login_ok: true,
            session_expires_in_seconds: Some(expires_in_seconds),
            ..Self::base(true, sync_habilitado, mensaje)
        }
    }

    fn version_ok(
        sync_habilitado: bool,
        expires_in_seconds: i64,
        version: BdpVersionResponse,
    ) -> Self {
        Self {
            health_ok: true,
            login_ok: true,
            session_expires_in_seconds: Some(expires_in_seconds),
            version: Some(version.version),
            sub_version: Some(version.sub_version),
            application: Some(version.application),
            application_description: Some(version.application_description),
            mensaje: "BDP WebLink REST API conectado correctamente".to_string(),
            ..Self::base(true, sync_habilitado, "")
        }
    }

    fn base(configurado: bool, sync_habilitado: bool, mensaje: impl Into<String>) -> Self {
        Self {
            configurado,
            sync_habilitado,
            modo_operacion: "auto".to_string(),
            health_ok: false,
            login_ok: false,
            session_expires_in_seconds: None,
            version: None,
            sub_version: None,
            application: None,
            application_description: None,
            licencia_ok: false,
            licencia: None,
            mensaje: mensaje.into(),
        }
    }
}

/// Obtener la configuración del restaurante (crea defaults si es primera vez)
#[utoipa::path(
    get,
    path = "/api/configuracion",
    tag = "Configuracion",
    responses(
        (status = 200, description = "Configuración actual", body = ConfiguracionRestaurante),
        (status = 401, description = "No autorizado", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
pub async fn obtener_configuracion(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<ConfiguracionRestaurante>, AppError> {
    let config = ConfiguracionService::obtener(&state.pool, auth.user_id).await?;
    Ok(Json(config))
}

/// [10AA-3] Validación de los campos BDP del PATCH, extraída del handler para
/// que `actualizar_configuracion` quede por debajo del límite de líneas de clippy.
fn validar_campos_bdp(req: &ActualizarConfiguracionRequest) -> Result<(), AppError> {
    for (name, map, min) in [
        ("bdp_tender_map", req.bdp_tender_map.as_ref(), 1_i64),
        ("bdp_order_type_map", req.bdp_order_type_map.as_ref(), 0_i64),
    ] {
        if let Some(map) = map {
            let object = map
                .as_object()
                .ok_or_else(|| AppError::Validation(format!("{name} debe ser un objeto JSON")))?;
            for (key, value) in object {
                let parsed = value
                    .as_i64()
                    .or_else(|| value.as_str()?.trim().parse::<i64>().ok());
                if key.trim().is_empty() || parsed.is_none_or(|value| value < min) {
                    return Err(AppError::Validation(format!(
                        "{name} contiene una clave vacía o un ID inválido en '{key}'"
                    )));
                }
            }
        }
    }
    if req
        .bdp_poll_interval_secs
        .is_some_and(|seconds| !(10..=600).contains(&seconds))
    {
        return Err(AppError::Validation(
            "bdp_poll_interval_secs debe estar entre 10 y 600".into(),
        ));
    }
    if let Some(code) = req.bdp_default_article_code.as_deref() {
        if !code.trim().is_empty() && code.trim().parse::<i64>().ok().is_none_or(|id| id <= 0) {
            return Err(AppError::Validation(
                "bdp_default_article_code debe ser un código numérico positivo".into(),
            ));
        }
    }
    if let Some(code) = req.bdp_default_customer_code.as_deref() {
        if !code.trim().is_empty() && code.trim().parse::<i64>().ok().is_none_or(|id| id <= 0) {
            return Err(AppError::Validation(
                "bdp_default_customer_code debe ser un código numérico positivo".into(),
            ));
        }
    }
    Ok(())
}

/// [28AA-5] Aplica el PATCH sobre una copia de lo guardado y comprueba que
/// ninguna función **ya encendida** se quede sin su dato. Solo mira las etapas
/// activas en la base: si nada está encendido, el PATCH pasa siempre y la
/// persona puede rellenar la configuración en el orden que quiera.
async fn validar_funciones_resultantes(
    state: &AppState,
    stored: &ConfiguracionRestaurante,
    req: &ActualizarConfiguracionRequest,
) -> Result<(), AppError> {
    use crate::services::{exigir_funcion, FuncionBdp};

    let mut final_ = stored.clone();
    if let Some(map) = req.bdp_tender_map.as_ref() {
        final_.bdp_tender_map = map.clone();
    }
    if let Some(map) = req.bdp_order_type_map.as_ref() {
        final_.bdp_order_type_map = map.clone();
    }
    if let Some(map) = req.bdp_tav_map.as_ref() {
        final_.bdp_tav_map = map.clone();
    }
    if let Some(id) = req.bdp_pos_id {
        final_.bdp_pos_id = id;
    }
    if let Some(id) = req.bdp_employee_id {
        final_.bdp_employee_id = id;
    }
    if let Some(id) = req.bdp_items_profile_id {
        final_.bdp_items_profile_id = id;
    }

    let mut funciones = Vec::new();
    let comandas = crate::services::etapa_activa(&state.pool, stored.user_id, "comandas")
        .await
        .map_err(AppError::Internal)?;
    let modificaciones =
        crate::services::etapa_activa(&state.pool, stored.user_id, "modificaciones")
            .await
            .map_err(AppError::Internal)?;
    let pagos = crate::services::etapa_activa(&state.pool, stored.user_id, "pagos")
        .await
        .map_err(AppError::Internal)?;
    let facturas = crate::services::etapa_activa(&state.pool, stored.user_id, "facturas")
        .await
        .map_err(AppError::Internal)?;
    if comandas || modificaciones {
        funciones.push(FuncionBdp::Comandas);
    }
    if pagos {
        funciones.push(FuncionBdp::Cobros);
    }
    if pagos || facturas {
        funciones.push(FuncionBdp::Facturas);
    }
    for funcion in funciones {
        exigir_funcion(funcion, &final_)?;
    }
    Ok(())
}

/// Actualizar la configuración del restaurante (parcial)
#[utoipa::path(
    patch,
    path = "/api/configuracion",
    tag = "Configuracion",
    request_body = ActualizarConfiguracionRequest,
    responses(
        (status = 200, description = "Configuración actualizada", body = ConfiguracionRestaurante),
        (status = 401, description = "No autorizado", body = ErrorResponse),
        (status = 422, description = "Error de validación", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
pub async fn actualizar_configuracion(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(mut req): Json<ActualizarConfiguracionRequest>,
) -> Result<Json<ConfiguracionRestaurante>, AppError> {
    /* [149A-3/H-06] Escalada de privilegios: un trabajador podía cambiar la configuración
     * (incluido el modo y, con ello, habilitar escrituras al BDP). Solo el propietario. */
    auth.require_role(&[UserRole::Admin])?;
    if req.bdp_sync_mode.is_some() {
        return Err(AppError::Validation(
            "bdp_sync_mode solo puede cambiarse mediante /configuracion/bdp/sync-mode".into(),
        ));
    }
    req.validate()
        .map_err(|e| AppError::Validation(e.to_string()))?;
    validar_campos_bdp(&req)?;
    let invalida_armado_bdp = req.bdp_base_url.is_some()
        || req.bdp_login.is_some()
        || req.bdp_password.is_some()
        || req.bdp_integrator_code.is_some()
        || req.bdp_pos_id.is_some()
        || req.bdp_employee_id.is_some()
        || req.bdp_items_profile_id.is_some()
        || req.bdp_default_article_code.is_some()
        || req.bdp_tender_map.is_some()
        || req.bdp_order_type_map.is_some()
        || req.bdp_default_customer_code.is_some()
        || req.bdp_order_end_type.is_some()
        || req.bdp_billing_details.is_some()
        || req.bdp_overwrite_clientes.is_some()
        || req.bdp_auto_sync_customers.is_some()
        || req.bdp_sync_enabled.is_some();

    if invalida_armado_bdp {
        /* [287A-4] El cierre de modo forma parte del mismo UPDATE que activa o
         * desactiva BDP. Aunque falle después el borrado del arming, el guard
         * ya ve read_only y ninguna escritura puede salir. */
        req.bdp_sync_mode = Some("read_only".to_string());
    }

    /* [208A-2/C5] H5: no se puede persistir un estado contradictorio
     * (modo_operacion=standalone con bdp_sync_enabled=true). Si el resultado
     * final del PATCH sería ese, se fuerza bdp_sync_enabled=false: el modo
     * independiente no sincroniza con BDP, por mucho que el interruptor
     * general siga activo por compatibilidad (M1 ya hacía ganar al switch
     * maestro en runtime; aquí se corrige el almacenamiento). */
    let stored = ConfiguracionService::obtener(&state.pool, auth.user_id).await?;
    let modo_final = req
        .modo_operacion
        .clone()
        .unwrap_or_else(|| stored.modo_operacion.clone());
    let sync_final = req.bdp_sync_enabled.unwrap_or(stored.bdp_sync_enabled);
    if modo_final == "standalone" && sync_final {
        req.bdp_sync_enabled = Some(false);
    }

    /* [D-auto] En automático el sondeo de estados se enciende solo salvo que se
     * pida lo contrario en la misma petición. */
    let modalidad_final = req
        .push_modalidad
        .clone()
        .unwrap_or_else(|| stored.push_modalidad.clone());
    if encender_poll_con_automatico(&modalidad_final, req.bdp_poll_enabled) {
        req.bdp_poll_enabled = Some(true);
    }

    /* [28AA-5] Bloqueo por función sobre el estado RESULTANTE (lo guardado
     * pisado por el cambio), no solo sobre lo enviado: borrar el mapa de
     * formas de pago o poner la caja a 0 con las etapas encendidas dejaría
     * los cobros viajando sin forma de pago. */
    validar_funciones_resultantes(&state, &stored, &req).await?;

    let mut config = ConfiguracionService::actualizar(&state.pool, auth.user_id, &req).await?;
    if invalida_armado_bdp {
        /* [187A-1] Cambiar cualquier dato que afecte destino o payload anula
         * permisos preparados. Aunque el UPDATE de configuración ya ocurrió,
         * la huella también impediría consumir un armado si esta transacción
         * fallara, conservando el comportamiento fail-closed. */
        let mut tx = state
            .pool
            .begin()
            .await
            .map_err(|error| AppError::Internal(format!("No se pudo desarmar BDP: {error}")))?;
        BdpWriteArmingRepository::desarmar_tx(&mut tx, auth.user_id)
            .await
            .map_err(|error| {
                AppError::Internal(format!("No se pudo borrar armado BDP: {error}"))
            })?;
        tx.commit().await.map_err(|error| {
            AppError::Internal(format!("No se pudo confirmar desarmado BDP: {error}"))
        })?;
        config.bdp_sync_mode = "read_only".to_string();
    }

    /* [128A-1/F1/M3] El switch maestro cambió: invalidar la cache de modo. */
    if req.modo_operacion.is_some() || invalida_armado_bdp {
        state.modo_operacion.invalidar(auth.user_id);
    }
    Ok(Json(config))
}

/// Request para cambiar el modo de sincronización BDP
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CambiarBdpSyncModeRequest {
    /// Nuevo modo: `read_only`, `unidirectional` o `automatic`.
    #[validate(length(min = 1, message = "modo es requerido"))]
    pub modo: String,
    /// Confirmación explícita de que el usuario autoriza escrituras reales en BDP.
    #[serde(default)]
    pub confirmar_escritura: bool,
    /// Debe coincidir literalmente con la URL BDP guardada al habilitar escritura.
    #[serde(default)]
    pub confirmar_destino: String,
    #[serde(default)]
    pub alcances: Vec<String>,
    #[serde(default)]
    pub duracion_minutos: i32,
    #[serde(default)]
    pub max_operaciones: i32,
    #[serde(default)]
    pub motivo: String,
    /// Tipo de destino del armado: el dominio literal (`venta`, `cliente`,
    /// `articulo`, `stock`, `cliente_puntos`…), el mismo que usa el worker.
    pub target_entity_type: Option<String>,
    /// Destino exacto. UUID de la entidad cuando el alcance opera sobre `venta`
    /// o `cliente`; en el resto, el código local que identifica la entidad
    /// (código de artículo, de cliente de puntos…), del que se deriva el UUID
    /// de arming y auditoría. [10AA-3-B]
    pub target_entity_id: Option<String>,
}

/// [D-auto] ¿Hay que encender la relectura de estados? La cola automática envía
/// la comanda al BDP; sin el sondeo su estado se queda congelado en la web.
/// Solo se respeta un apagado explícito en la misma petición.
fn encender_poll_con_automatico(modalidad: &str, poll_pedido: Option<bool>) -> bool {
    modalidad == "automatico" && poll_pedido.is_none()
}

const VALID_BDP_WRITE_SCOPES: &[&str] = &[
    "create_order",
    "create_customer",
    "add_payment",
    "invoice",
    /* [198A-1/F1] Escrituras Glory -> BDP nuevas (catálogo, stock, deptos, comandas, plano, fidelización). */
    "create_article",
    "modify_article",
    "modify_prices",
    "create_department",
    "create_family",
    "regularize_stock",
    "transfer_stock",
    "inventory",
    "cancel_order",
    "add_tip",
    "add_points",
    /* [21AB-5] Modificar una comanda viva, aparte de crearla. */
    "modify_order",
];

/// [10AA-3-B] Regla del armado de pruebas: el objetivo debe ser del mismo tipo
/// que el alcance. `cancel_order` faltaba aquí y el armado de una anulación
/// devolvía 422 aunque el alcance fuese válido, así que la anulación local
/// nunca llegaba al BDP. Después faltaban los otros nueve alcances, que el
/// worker identifica por el dominio literal: el tipo esperado de cada uno lo
/// declara `tipo_destino_de_alcance`.
fn alcance_casa_con_objetivo(alcances: &[String], target_type: &str) -> bool {
    !alcances.is_empty()
        && alcances
            .iter()
            .all(|scope| tipo_destino_de_alcance(scope) == Some(target_type))
}

/// [10AA-3-B] UUID que exigen el armado y la auditoría para el destino indicado.
///
/// Los alcances sobre `venta` o `cliente` llevan el UUID propio de la entidad;
/// el resto llevan el código local, y el UUID se deriva con la misma función
/// que usa el worker, para que el armado manual se reutilice de verdad.
fn destino_a_uuid(alcance: &str, target_type: &str, target_id: &str) -> Result<Uuid, AppError> {
    if alcance_usa_uuid_propio(alcance) {
        return Uuid::parse_str(target_id.trim()).map_err(|_| {
            AppError::Validation(
                "El destino de este alcance es una venta o un cliente: target_entity_id debe ser su UUID."
                    .into(),
            )
        });
    }
    let codigo = target_id.trim();
    if codigo.is_empty() {
        return Err(AppError::Validation(
            "El destino de este alcance es una entidad identificada por código: target_entity_id no puede estar vacío."
                .into(),
        ));
    }
    Ok(entidad_uuid(target_type, codigo))
}

#[cfg(test)]
mod tests {
    use super::{alcance_casa_con_objetivo, destino_a_uuid, encender_poll_con_automatico};
    use crate::services::entidad_uuid;
    use uuid::Uuid;

    fn alcances(valores: &[&str]) -> Vec<String> {
        valores.iter().map(|valor| (*valor).to_string()).collect()
    }

    /// [D-auto] Pasar a automático enciende la relectura de estados; un apagado
    /// explícito en la misma petición manda, y en manual no se toca nada.
    #[test]
    fn automatico_enciende_el_sondeo_de_estados_salvo_apagado_explicito() {
        assert!(encender_poll_con_automatico("automatico", None));
        assert!(!encender_poll_con_automatico("automatico", Some(false)));
        assert!(!encender_poll_con_automatico("automatico", Some(true)));
        assert!(!encender_poll_con_automatico("manual", None));
    }

    /// Tipos de destino que declara el worker de push.
    const TIPOS: [&str; 8] = [
        "venta",
        "cliente",
        "articulo",
        "departamento",
        "familia",
        "stock",
        "propina",
        "cliente_puntos",
    ];

    /// [10AA-3-B] Los 15 alcances válidos deben poder armarse, y solo sobre el
    /// tipo de destino que usa el worker. Antes, 10 de ellos devolvían 422
    /// siempre y su escritura no salía nunca.
    #[test]
    fn cada_alcance_arma_solo_sobre_su_tipo_de_destino() {
        let casos = [
            ("create_order", "venta"),
            ("add_payment", "venta"),
            ("invoice", "venta"),
            ("cancel_order", "venta"),
            ("create_customer", "cliente"),
            ("create_article", "articulo"),
            ("modify_article", "articulo"),
            ("modify_prices", "articulo"),
            ("create_department", "departamento"),
            ("create_family", "familia"),
            ("regularize_stock", "stock"),
            ("transfer_stock", "stock"),
            ("inventory", "stock"),
            ("add_tip", "propina"),
            ("add_points", "cliente_puntos"),
        ];
        assert_eq!(casos.len(), 15, "los 15 alcances válidos, ni uno menos");
        for (alcance, tipo) in casos {
            for otro in TIPOS {
                assert_eq!(
                    alcance_casa_con_objetivo(&alcances(&[alcance]), otro),
                    otro == tipo,
                    "{alcance} con destino {otro}"
                );
            }
        }
    }

    #[test]
    fn alcance_desconocido_o_lista_vacia_no_arma() {
        assert!(!alcance_casa_con_objetivo(
            &alcances(&["alcance_inventado"]),
            "venta"
        ));
        assert!(!alcance_casa_con_objetivo(&[], "venta"));
    }

    /// [10AA-3-B] El armado manual y el worker deben derivar el mismo UUID: si
    /// divergen, el armado no se reutiliza y la operación muere en silencio.
    #[test]
    fn el_destino_por_codigo_deriva_el_mismo_uuid_que_el_worker() {
        let derivado =
            destino_a_uuid("add_points", "cliente_puntos", "CLI-77").expect("derivar el UUID");
        assert_eq!(derivado, entidad_uuid("cliente_puntos", "CLI-77"));
        /* El código se recorta: un espacio de más no debe invalidar el armado. */
        assert_eq!(
            destino_a_uuid("add_points", "cliente_puntos", "  CLI-77 ").expect("derivar"),
            derivado
        );
    }

    #[test]
    fn venta_y_cliente_exigen_uuid_propio_y_no_derivan() {
        let venta = Uuid::new_v4();
        assert_eq!(
            destino_a_uuid("cancel_order", "venta", &venta.to_string()).expect("UUID de venta"),
            venta
        );
        assert!(destino_a_uuid("cancel_order", "venta", "PRUEBA-1").is_err());
        assert!(destino_a_uuid("add_points", "cliente_puntos", "   ").is_err());
    }
}

/// Cambiar el modo de sincronización BDP (`read_only` / `unidirectional` / `automatic`)
///
/// En modo `read_only` ningún dato se envía a BDP (solo lectura).
/// En modo `unidirectional` Glory → BDP (ventas, clientes).
/// En modo `automatic` Glory → BDP sin confirmación por operación: cada
/// escritura sigue auditada y sujeta a preflight, pero no requiere armado
/// temporal ni vuelve sola a `read_only`.
/// Las importaciones BDP→Glory son lecturas explícitas y no requieren un modo
/// de escritura distinto. `bidirectional` permanece bloqueado hasta definir un
/// contrato real para esa capacidad.
#[utoipa::path(
    put,
    path = "/api/configuracion/bdp/sync-mode",
    tag = "Configuracion",
    request_body = CambiarBdpSyncModeRequest,
    responses(
        (status = 200, description = "Modo actualizado", body = ConfiguracionRestaurante),
        (status = 401, description = "No autorizado", body = ErrorResponse),
        (status = 422, description = "Modo inválido", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
/* [187A-1] La puerta de armado (destino, alcance, objetivo, snapshot y huella)
 * vive en `armar_escritura_manual` y se valida antes de persistir cualquier autorización. */
pub async fn cambiar_bdp_sync_mode(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CambiarBdpSyncModeRequest>,
) -> Result<Json<ConfiguracionRestaurante>, AppError> {
    /* [149A-3/H-06] `read_only` ↔ `unidirectional`/`automatic` habilita escrituras reales al BDP:
     * solo el propietario puede cambiarlo. */
    auth.require_role(&[UserRole::Admin])?;
    req.validate()
        .map_err(|e| AppError::Validation(e.to_string()))?;

    if !matches!(
        req.modo.as_str(),
        "read_only" | "unidirectional" | "automatic"
    ) {
        return Err(AppError::Validation(
            "Modo BDP inválido; use read_only, unidirectional o automatic. bidirectional está bloqueado hasta que exista un contrato implementado y auditado.".into(),
        ));
    }

    match req.modo.as_str() {
        "unidirectional" => armar_escritura_manual(&state, auth.user_id, &req).await?,
        "automatic" => activar_automatico(&state, auth.user_id, &req).await?,
        _ => BdpWriteArmingRepository::desarmar(&state.pool, auth.user_id)
            .await
            .map_err(|error| AppError::Internal(format!("No se pudo desarmar BDP: {error}")))?,
    }

    let update = ActualizarConfiguracionRequest {
        bdp_sync_mode: Some(req.modo),
        ..Default::default()
    };
    let config = ConfiguracionService::actualizar(&state.pool, auth.user_id, &update).await?;
    /* [128A-1/F1/M3] El cambio de sync-mode puede alterar el modo efectivo. */
    state.modo_operacion.invalidar(auth.user_id);
    Ok(Json(config))
}

/// Comprueba confirmación, destino exacto y acceso de escritura, comunes a los modos que escriben.
/// Devuelve la configuración actual y la URL canónica del destino.
async fn verificar_destino_escritura(
    state: &AppState,
    user_id: Uuid,
    req: &CambiarBdpSyncModeRequest,
    mensaje_confirmacion: &str,
) -> Result<(ConfiguracionRestaurante, String), AppError> {
    if !req.confirmar_escritura {
        return Err(AppError::Validation(mensaje_confirmacion.into()));
    }

    let actual = ConfiguracionService::obtener(&state.pool, user_id).await?;
    let target = BdpBackupService::canonical_target(&actual).map_err(AppError::Validation)?;
    if req.confirmar_destino.trim().trim_end_matches('/') != target {
        return Err(AppError::Validation(
            "La confirmación del destino no coincide exactamente con la URL BDP configurada."
                .into(),
        ));
    }
    Ok((actual, target))
}

/// Modo `unidirectional`: valida el armado de prueba (alcance, objetivo, respaldo y
/// snapshot) y lo persiste como autorización de una sola operación.
async fn armar_escritura_manual(
    state: &AppState,
    user_id: Uuid,
    req: &CambiarBdpSyncModeRequest,
) -> Result<(), AppError> {
    let (actual, target) = verificar_destino_escritura(
        state,
        user_id,
        req,
        "Se requiere confirmación explícita para habilitar escrituras reales en BDP.",
    )
    .await?;
    if req.alcances.len() != 1
        || req
            .alcances
            .iter()
            .any(|scope| !VALID_BDP_WRITE_SCOPES.contains(&scope.as_str()))
        || !(1..=15).contains(&req.duracion_minutos)
        || req.max_operaciones != 1
        || req.motivo.trim().len() < 5
    {
        return Err(AppError::Validation(
            "El armado de pruebas requiere un único alcance, duración 1-15 minutos, exactamente una operación y un motivo explícito."
                .into(),
        ));
    }
    let target_type = req.target_entity_type.as_deref().unwrap_or("");
    let target_crudo = req.target_entity_id.as_deref().ok_or_else(|| {
        AppError::Validation(
            "El armado requiere el destino exacto: el UUID de la venta o del cliente, o el código local de la entidad."
                .into(),
        )
    })?;
    if !alcance_casa_con_objetivo(&req.alcances, target_type) {
        return Err(AppError::Validation(
            "El objetivo no coincide con el alcance: cada uno exige el tipo de destino que declara tipo_destino_de_alcance (venta, cliente, articulo, departamento, familia, stock, propina, cliente_puntos)."
                .into(),
        ));
    }
    let target_id = destino_a_uuid(&req.alcances[0], target_type, target_crudo)?;
    if !actual.bdp_auto_backup_before_write {
        return Err(AppError::Validation(
            "No se puede habilitar escritura: bdp_auto_backup_before_write está desactivado."
                .into(),
        ));
    }

    let fingerprint =
        BdpBackupService::connection_fingerprint(&actual).map_err(AppError::Validation)?;
    let snapshot_id: Option<Uuid> = BdpWriteArmingRepository::buscar_snapshot_vigente(
        &state.pool,
        user_id,
        &target,
        &fingerprint,
    )
    .await
    .map_err(|e| AppError::Internal(format!("Error verificando snapshot BDP: {e}")))?;

    let snapshot_id = snapshot_id.ok_or_else(|| {
        AppError::Validation(
            "No se puede habilitar escritura: falta un snapshot completo de esta conexión BDP exacta, vigente y sin lecturas fallidas."
                .into(),
        )
    })?;

    BdpWriteArmingRepository::armar(
        &state.pool,
        NuevoArmado {
            user_id,
            base_url: target,
            scopes: req.alcances.clone(),
            target_entity_type: target_type.to_string(),
            target_entity_id: target_id,
            reason: req.motivo.trim().to_string(),
            duracion_minutos: req.duracion_minutos,
            max_operaciones: req.max_operaciones,
            snapshot_id,
            connection_fingerprint: fingerprint,
        },
    )
    .await
    .map_err(|error| AppError::Internal(format!("No se pudo crear armado BDP: {error}")))?;
    Ok(())
}

/// Modo `automatic`: autorización permanente sin armado por operación.
/// Exige la misma confirmación, destino exacto, respaldo previo y snapshot vigente que el
/// modo manual; no hay objetivo/alcance por operación y el modo no vuelve solo a `read_only`.
async fn activar_automatico(
    state: &AppState,
    user_id: Uuid,
    req: &CambiarBdpSyncModeRequest,
) -> Result<(), AppError> {
    let (actual, target) = verificar_destino_escritura(
        state,
        user_id,
        req,
        "Se requiere confirmación explícita para activar el modo automático de escritura en BDP.",
    )
    .await?;
    if !actual.bdp_auto_backup_before_write {
        return Err(AppError::Validation(
            "No se puede activar el modo automático: bdp_auto_backup_before_write está desactivado."
                .into(),
        ));
    }

    let fingerprint =
        BdpBackupService::connection_fingerprint(&actual).map_err(AppError::Validation)?;
    let snapshot_ok: bool = BdpWriteArmingRepository::buscar_snapshot_vigente(
        &state.pool,
        user_id,
        &target,
        &fingerprint,
    )
    .await
    .map_err(|e| AppError::Internal(format!("Error verificando snapshot BDP: {e}")))?
    .is_some();

    if !snapshot_ok {
        return Err(AppError::Validation(
            "No se puede activar el modo automático: falta un snapshot completo de esta conexión BDP exacta, vigente y sin lecturas fallidas."
                .into(),
        ));
    }
    /* [28AA-5] Base mínima para cualquier escritura: caja, empleado y perfil.
     * Antes se podía encender el automático con los tres a 0 y el primer envío
     * se perdía contra el TPV. */
    for funcion in [
        crate::services::FuncionBdp::Comandas,
        crate::services::FuncionBdp::Cobros,
        crate::services::FuncionBdp::Facturas,
    ] {
        crate::services::exigir_funcion(funcion, &actual)?;
    }

    /* Sin armados colgados: en automático no hay armado por operación. */
    BdpWriteArmingRepository::desarmar(&state.pool, user_id)
        .await
        .map_err(|error| AppError::Internal(format!("No se pudo desarmar BDP: {error}")))?;
    Ok(())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/configuracion",
            get(obtener_configuracion).patch(actualizar_configuracion),
        )
        .route(
            "/configuracion/integraciones",
            get(obtener_integraciones).put(actualizar_integraciones),
        )
        .route("/configuracion/bdp/diagnostico", get(diagnosticar_bdp))
        .route(
            "/configuracion/bdp/sync-dry-run",
            get(diagnosticar_bdp_sync_dry_run),
        )
        .route(
            "/configuracion/bdp/sync-mode",
            axum::routing::put(cambiar_bdp_sync_mode),
        )
}

/// Diagnosticar conexión BDP/WebLink sin exponer credenciales
#[utoipa::path(
    get,
    path = "/api/configuracion/bdp/diagnostico",
    tag = "Configuracion",
    responses(
        (status = 200, description = "Diagnóstico BDP", body = BdpDiagnosticoResponse),
        (status = 401, description = "No autorizado", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
pub async fn diagnosticar_bdp(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<BdpDiagnosticoResponse>, AppError> {
    let response = ejecutar_diagnostico_bdp(&state, &auth).await?;
    /* [L10/D01] Cada diagnóstico configurado deja su registro en bdp_sync_cursor. */
    if response.configurado {
        let error = (!registro_ok(&response)).then_some(response.mensaje.as_str());
        BdpSyncCursorRepository::registrar_salud(
            &state.pool,
            auth.user_id,
            &posicion_salud(&response),
            error,
        )
        .await?;
    }
    Ok(Json(response))
}

/* [L10/D01] Éxito = los cuatro valores de la ficha: salud, acceso, versión y
 * licencia 84. Si falta la licencia, el registro queda incompleto y lo dice. */
fn registro_ok(response: &BdpDiagnosticoResponse) -> bool {
    response.health_ok && response.login_ok && response.version.is_some() && response.licencia_ok
}

fn posicion_salud(response: &BdpDiagnosticoResponse) -> serde_json::Value {
    serde_json::json!({
        "health_ok": response.health_ok,
        "login_ok": response.login_ok,
        "session_expires_in_seconds": response.session_expires_in_seconds,
        "version": response.version,
        "sub_version": response.sub_version,
        "application": response.application,
        /* [L10/D01] El bloque entero de la licencia, no solo el booleano: la
         * ficha pide que los valores queden registrados. */
        "licencia_ok": response.licencia_ok,
        "licencia": response.licencia,
        "comprobado_en": chrono::Utc::now().to_rfc3339(),
    })
}

/* [L10/D01] Licencia 84 del terminal sobre la sesión ya abierta. Un fallo aquí no
 * invalida salud, acceso ni versión: se anota y el registro queda incompleto. */
async fn consultar_licencia(
    client: &BdpWeblinkClient<'_>,
    token: &str,
) -> Result<BdpLicenciaResponse, String> {
    client
        .post_authenticated(
            BDP_PATH_GET_APPLICATION_VERSION,
            &BdpGetApplicationVersionRequest {
                application: APLICACION_LICENCIA_TERMINAL,
            },
            token,
        )
        .await
        .map_err(|error| error.to_string())
}

async fn ejecutar_diagnostico_bdp(
    state: &AppState,
    auth: &AuthUser,
) -> Result<BdpDiagnosticoResponse, AppError> {
    /* [149A-3/H-06] El diagnóstico abre sesión real contra el BDP: solo el propietario. */
    auth.require_role(&[UserRole::Admin])?;
    let config = ConfiguracionService::obtener(&state.pool, auth.user_id).await?;
    let configurado = bdp_configurado(&config);
    /* [128A-1/F1-3] M3: el diagnóstico usa la cache real del conmutador. */
    let modo = state
        .modo_operacion
        .modo_efectivo(&state.pool, auth.user_id)
        .await?
        .as_str();

    if !configurado {
        let mut response = BdpDiagnosticoResponse::sin_configurar(config.bdp_sync_enabled);
        response.modo_operacion = modo.to_string();
        return Ok(response);
    }

    let client = BdpWeblinkClient::new(&config);
    match client.health().await {
        Ok(health) if health.is_alive => {}
        Ok(_) => {
            let mut response = BdpDiagnosticoResponse::health_error(
                config.bdp_sync_enabled,
                "BDP respondio Health pero IsAlive=false",
            );
            response.modo_operacion = modo.to_string();
            return Ok(response);
        }
        Err(error) => {
            let mut response = BdpDiagnosticoResponse::health_error(
                config.bdp_sync_enabled,
                format!("No se pudo contactar BDP Health: {error}"),
            );
            response.modo_operacion = modo.to_string();
            return Ok(response);
        }
    }

    let session = match client.login().await {
        Ok(session) => session,
        Err(error) => {
            let mut response = BdpDiagnosticoResponse::login_error(
                config.bdp_sync_enabled,
                format!("BDP Health OK, Login fallo: {error}"),
            );
            response.modo_operacion = modo.to_string();
            return Ok(response);
        }
    };

    Ok(diagnostico_con_sesion(&client, &session, &config, modo).await)
}

/// Cierra el diagnóstico con la sesión ya abierta: `GetVersion` y, si sale bien, la
/// licencia del terminal. Se separa del cuerpo principal porque el `match` de tres
/// ramas con la licencia anidada dentro pasaba de largo la regla `funcion-larga-rs`.
async fn diagnostico_con_sesion(
    client: &BdpWeblinkClient<'_>,
    session: &BdpAuthSession,
    config: &ConfiguracionRestaurante,
    modo: &str,
) -> BdpDiagnosticoResponse {
    let version: Result<BdpVersionResponse, _> = client
        .post_authenticated(
            "/Service/GetVersion",
            &serde_json::json!({}),
            &session.token,
        )
        .await;

    match version {
        Ok(version) if version.error_message.trim().is_empty() => {
            let mut response = BdpDiagnosticoResponse::version_ok(
                config.bdp_sync_enabled,
                session.expires_in_seconds,
                version,
            );
            response.modo_operacion = modo.to_string();
            /* [L10/D01] Cuarto valor de la ficha. Si falla, los otros tres siguen
             * valiendo: se anota el motivo en el mensaje y el registro lo refleja. */
            match consultar_licencia(client, &session.token).await {
                Ok(licencia) => {
                    response.licencia_ok = licencia.error_message.trim().is_empty();
                    if !response.licencia_ok {
                        response.mensaje = format!(
                            "BDP conectado, pero GetApplicationVersion (aplicación {APLICACION_LICENCIA_TERMINAL}) devolvió error: {}",
                            licencia.error_message
                        );
                    }
                    response.licencia = Some(licencia);
                }
                Err(error) => {
                    response.mensaje = format!(
                        "BDP conectado, pero no se pudo consultar la licencia {APLICACION_LICENCIA_TERMINAL}: {error}"
                    );
                }
            }
            response
        }
        Ok(version) => {
            let mut response = BdpDiagnosticoResponse::version_error(
                config.bdp_sync_enabled,
                session.expires_in_seconds,
                format!(
                    "Login OK, GetVersion devolvio error: {}",
                    version.error_message
                ),
            );
            response.modo_operacion = modo.to_string();
            response
        }
        Err(error) => {
            let mut response = BdpDiagnosticoResponse::version_error(
                config.bdp_sync_enabled,
                session.expires_in_seconds,
                format!("Login OK, GetVersion fallo: {error}"),
            );
            response.modo_operacion = modo.to_string();
            response
        }
    }
}

fn bdp_configurado(config: &ConfiguracionRestaurante) -> bool {
    !config.bdp_base_url.trim().is_empty()
        && !config.bdp_login.trim().is_empty()
        && !config.bdp_password.trim().is_empty()
        && !config.bdp_integrator_code.trim().is_empty()
}

/* [169A-2] Query opt-in del dry-run: con `tender_id` el OnlyCheck final valida
 * el payload exacto de pago-en-creación (P1 silencioso, cero creación BDP).
 * Sin `tender_id`, el dry-run sin pago de siempre. */
#[derive(Debug, Deserialize)]
pub struct BdpDryRunQuery {
    pub tender_id: Option<i32>,
}

/// Validar el contrato BDP contra el TPV configurado. La comanda se envía con
/// `OnlyCheck`, que el TPV no debe persistir.
#[utoipa::path(
    get,
    path = "/api/configuracion/bdp/sync-dry-run",
    tag = "Configuracion",
    params(("tender_id" = Option<i32>, Query, description = "Tender del POS para validar pago-en-creación en OnlyCheck (P1, cero creación)")),
    responses(
        (status = 200, description = "Dry-run de sincronización BDP", body = BdpSyncDryRunResponse),
        (status = 401, description = "No autorizado", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
pub async fn diagnosticar_bdp_sync_dry_run(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<BdpDryRunQuery>,
) -> Result<Json<BdpSyncDryRunResponse>, AppError> {
    /* [149A-3/H-06] El preflight contacta el BDP real: solo el propietario. */
    auth.require_role(&[UserRole::Admin])?;
    let config = ConfiguracionService::obtener(&state.pool, auth.user_id).await?;
    Ok(Json(
        BdpSyncPreflightService::execute(&state.pool, auth.user_id, &config, query.tender_id).await,
    ))
}

/* ========== Integraciones de marketing ========== */

/// Obtener estado de integraciones (sin exponer credentials)
#[utoipa::path(
    get,
    path = "/api/configuracion/integraciones",
    tag = "Configuracion",
    responses(
        (status = 200, description = "Estado de integraciones", body = IntegracionMarketingPublica),
        (status = 401, description = "No autorizado", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
pub async fn obtener_integraciones(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<IntegracionMarketingPublica>, AppError> {
    /* [149A-3/H-06] Credenciales de marketing (SMTP/Twilio/Meta): solo el propietario. */
    auth.require_role(&[UserRole::Admin])?;
    let integ = IntegracionMarketingService::obtener_publica(&state.pool, auth.user_id).await?;
    Ok(Json(integ))
}

/// Actualizar credentials de integraciones de marketing
#[utoipa::path(
    put,
    path = "/api/configuracion/integraciones",
    tag = "Configuracion",
    request_body = ActualizarIntegracionesRequest,
    responses(
        (status = 200, description = "Integraciones actualizadas", body = IntegracionMarketingPublica),
        (status = 401, description = "No autorizado", body = ErrorResponse),
        (status = 422, description = "Error de validación", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
pub async fn actualizar_integraciones(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ActualizarIntegracionesRequest>,
) -> Result<Json<IntegracionMarketingPublica>, AppError> {
    /* [149A-3/H-06] Solo el propietario puede cambiar credenciales de integraciones. */
    auth.require_role(&[UserRole::Admin])?;
    req.validate()
        .map_err(|e| AppError::Validation(e.to_string()))?;
    let integ = IntegracionMarketingService::actualizar(&state.pool, auth.user_id, &req).await?;
    Ok(Json(integ))
}
