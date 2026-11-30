mod api_key;
mod auth;
/* [147A-F6] módulos BDP — sincronización Glory → BDP WebLink REST API */
pub mod bdp_avisos;
mod bdp_backup;
pub mod bdp_cadencias_maestros;
mod bdp_config_bootstrap;
pub mod bdp_documentos_venta;
mod bdp_explorer;
mod bdp_import_departamentos;
pub mod bdp_maestros_auto;
pub mod bdp_operaciones_no_api;
pub(crate) mod bdp_order_poller;
pub mod bdp_pagos_empleados_auto;
pub mod bdp_purchase_sync;
pub mod bdp_push;
mod bdp_sync;
mod bdp_sync_catalogo;
mod bdp_sync_factura;
mod bdp_sync_pago;
mod bdp_sync_preflight;
mod bdp_sync_stock;
mod bdp_sync_venta;
pub mod bdp_throttle;
pub mod bdp_weblink;
pub mod bdp_weblink_catalog;
mod bdp_write_guard;
mod campana;
mod canal_reserva;
mod chatbot;
mod cliente;
mod configuracion;
mod dashboard;
mod digitalizacion;
pub mod email;
mod etiqueta;
mod gasto;
mod haddock;
mod integracion_marketing;
/* [18AB-4] Frontera de la invitación: rechaza lo que la ficha BDP prohíbe. */
mod invitacion;
mod meta_whatsapp;
mod modo_operacion;
mod notificacion;
mod permisos;
mod plano_sala;
mod plantilla_whatsapp;
mod recordatorio;
mod reserva;
mod twilio;
mod venta;
/* [18AB-3] Puertas de la anulación contra BDP (estado y pagos remotos). */
mod venta_anulacion_bdp;
/* [21AB-5a] Pago parcial local y su tope de saldo. */
mod venta_pago_local;

pub use api_key::ApiKeyService;
pub use auth::AuthService;
pub use bdp_avisos::{
    cuentas_con_trabajo, procesar_lote, AccionAviso, AvisoPreparado, BdpAvisosService, CamposAviso,
    Consulta, ConsultaPedido, FilaAviso, ResultadoInbox, ResumenLote, MAX_INTENTOS,
};
pub use bdp_backup::{
    AuditoriaDirecta, BdpAuditEntry, BdpBackupService, BdpSnapshot, RestoreResult,
};
pub use bdp_config_bootstrap::{
    BdpBootstrapOutcome, BdpBootstrapSettings, BdpConfigBootstrapService,
};
pub use bdp_explorer::{BdpExploracionResultado, BdpExplorerService, ExploracionCategoria};
pub use bdp_import_departamentos::aplanar_departamentos;
pub use bdp_import_departamentos::{BdpImportDepartamentosResult, BdpImportDepartamentosService};
pub use bdp_order_poller::BdpOrderPollerService;
pub(crate) use bdp_order_poller::{bdp_estado_nombre, bdp_estado_orden};
pub use bdp_push::{
    payload_cancelar, payload_crear_articulo, payload_crear_departamento, payload_crear_familia,
    payload_inventario, payload_modificar_articulo, payload_propina, payload_puntos,
    payload_regularizacion, BdpPushFila, BdpPushFlushResumen, BdpPushFlushService,
    BdpPushPendiente, BdpPushService,
};
/* [D26g] Revisión manual del libro de stock: el endpoint que destraba una
 * operación ambigua (el guard la bloqueaba sin salida). */
pub use bdp_push::{
    descartar_auditoria_stock, listar_auditorias_stock_bloqueadas, AuditoriaStockBloqueada,
    DecisionRevisionStock, FilaRevisionStock, ResolucionStock,
};
pub use bdp_push::{listar_revisiones_stock, resolver_revision_stock};
pub use bdp_sync::BdpSyncService;
/* [21AB-5a] Saldo de la comanda tal como lo ve el TPV. */
pub use bdp_sync_catalogo::SyncTablesResult;
pub use bdp_sync_pago::{OrigenSaldo, SaldoVenta};
pub use bdp_sync_preflight::{BdpSyncDryRunCheck, BdpSyncDryRunResponse, BdpSyncPreflightService};
pub(crate) use bdp_sync_venta::mensaje_conflicto;
pub use bdp_throttle::{BdpThrottleManager, BDP_THROTTLE};
pub use bdp_weblink::{BdpVersionResponse, BdpWeblinkClient};
pub use bdp_weblink_catalog::{
    BdpCatalogSyncResult, BdpCreateCustomerRequest, BdpDepartmentsExportFromProfileRequest,
    BdpExportArticlesRequest, BdpExportCustomersRequest, BdpGetPricesArticlesResponse,
    BdpGetRoomTablesResponse, BdpGetRoomsTablesResponse, BdpRoomData,
};
pub use bdp_write_guard::bloqueos::{exigir_funcion, FuncionBdp};
pub use bdp_write_guard::permisos_automaticos::{
    actividad_reciente, apagar_todas_las_etapas, categoria_automatica_valida, categoria_de_scope,
    etapa_activa, fijar_permiso, listar_permisos, motivo_bloqueo, CambioActividad,
    PermisoCategoria, ETAPAS,
};
pub use bdp_write_guard::{
    alcance_usa_uuid_propio, entidad_uuid, tipo_destino_de_alcance, BdpWriteGuard,
    EscrituraAutorizar,
};
pub use campana::CampanaService;
pub use canal_reserva::CanalReservaService;
pub use chatbot::ChatbotService;
pub use cliente::ClienteService;
pub use configuracion::ConfiguracionService;
pub use dashboard::DashboardService;
pub use digitalizacion::DigitalizacionService;
pub use email::EmailService;
pub use etiqueta::EtiquetaService;
pub use gasto::GastoService;
pub use haddock::HaddockService;
pub use integracion_marketing::IntegracionMarketingService;
pub use invitacion::{InvitacionService, INVITACIONES_HABILITADAS};
pub use meta_whatsapp::MetaWhatsappService;
pub use modo_operacion::{
    ModoEfectivo, ServicioModoOperacion, MODO_AUTO, MODO_BDP, MODO_STANDALONE,
};
pub use notificacion::{NotifHub, NotificacionService};
pub use permisos::{
    permiso_habilitado, verificar_permiso, verificar_seccion, AccionPermiso, NivelPermiso,
};
pub use plano_sala::PlanoSalaService;
pub use plantilla_whatsapp::PlantillaService;
pub use recordatorio::RecordatorioService;
pub use reserva::ReservaService;
pub use twilio::TwilioService;
pub use venta::VentaService;
