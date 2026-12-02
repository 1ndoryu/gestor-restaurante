/* [267A-9/F4.1] FASE 7: sync_venta y helpers, movidos tal cual desde bdp_sync.rs.
 * Sin cambios de mensajes, SQL, guardas ni orden. BdpSyncService sigue definido en el hub.
 * Partido por bloque; todas las funciones son métodos de BdpSyncService. */

mod articulos;
mod contexto;
/* [02AB-8] Canal y forma de pago se comprueban antes de enviar. */
mod equivalencias;
/* [21AB-12] Adoptar el estado que el TPV tiene ahora (conciliación desde la web). */
mod convergencia;
mod envio;
/* [18AB-2] Factura aparte, después de que BDP confirme el cobro. */
mod facturacion;
mod flujo;
mod modificacion;
pub(crate) use modificacion::mensaje_conflicto;
mod payload;
mod reactivacion;
mod utilidades;
mod validacion;

/// Errores clasificados para decidir si reintentar.
pub(crate) enum BdpSyncError {
    /// Rechazo conocido: no se aplicó una operación válida y no se reintenta.
    Rejected(String),
    /// Timeout, HTTP anómalo o JSON inválido: BDP pudo haber aplicado la orden.
    AmbiguousTransport(String),
}

pub(crate) enum OrderSendFailure {
    Rejected(String),
    Ambiguous(String),
}
