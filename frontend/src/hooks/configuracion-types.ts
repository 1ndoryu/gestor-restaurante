/* [147A-F5.9] Tipos extraídos de useConfiguracion para cumplir límite de 120 líneas. */

import type { ActualizarConfiguracionRequest } from '../api/generated/gestionRestauranteAPI.schemas';

/* [128A-1/F8-1] Body local: el esquema generado por Orval aún no incluye los
 * permisos operativos locales, así que se extienden aquí sin tocar generated/. */
export type CuerpoConfiguracionLocal = ActualizarConfiguracionRequest & {
  permisos_pagos_locales?: string;
  permisos_facturacion_local?: string;
  /* [10AA-3] Parámetros de escritura BDP: el esquema generado aún no los trae. */
  push_modalidad?: string;
  bdp_tav_map?: Record<string, number>;
  bdp_almacen_default?: number;
  bdp_codreg_default?: number;
  bdp_articulo_rango_inicial?: number;
  /** [D28-auto-R] Cadencia (s) y perfil de la lectura automática de documentos; 0 = no leer sola. */
  bdp_documentos_auto_segundos?: number;
  bdp_documentos_perfil?: number | null;
  /** [D24-auto] Cadencia (s) de la relectura de maestros; 0 = solo a mano. */
  bdp_maestros_auto_segundos?: number;
  /** [D24-auto-2] Cadencia (s) de clientes, plano de sala y departamentos; 0 = solo a mano. */
  bdp_clientes_auto_segundos?: number;
  bdp_plano_auto_segundos?: number;
  bdp_departamentos_auto_segundos?: number;
  /** [28AA-8] Marca de las ventas de prueba del piloto; vacía la borra. */
  bdp_etiqueta_prueba?: string;
};

export interface EstadoConfiguracion {
  reserva_email_obligatorio: boolean;
  reserva_telefono_obligatorio: boolean;
  reserva_nombre_obligatorio: boolean;
  reserva_apellidos_obligatorio: boolean;
  iva_por_defecto: number;
  nombre_restaurante: string;
  groq_api_key: string;
  auto_venta_reserva: boolean;
  hora_desayuno_inicio: string;
  hora_desayuno_fin: string;
  hora_comida_inicio: string;
  hora_comida_fin: string;
  hora_cena_inicio: string;
  hora_cena_fin: string;
  url_haddock: string;
  haddock_api_token: string;
  haddock_sync_enabled: boolean;
  bdp_base_url: string;
  bdp_login: string;
  bdp_password: string;
  bdp_integrator_code: string;
  bdp_configurado: boolean;
  bdp_sync_enabled: boolean;
  bdp_pos_id: number;
  bdp_employee_id: number;
  bdp_items_profile_id: number;
  bdp_default_article_code: string;
  bdp_default_article_name: string;
  bdp_tender_map: string;
  bdp_order_type_map: string;
  bdp_default_customer_code: string;
  /** [28AA-8] Marca que encabeza el comentario de cada comanda; vacía = ninguna. */
  bdp_etiqueta_prueba: string;
  bdp_poll_interval_secs: number;
  bdp_poll_enabled: boolean;
  bdp_auto_sync_customers: boolean;
  /* [267A-4] Feature flags BDP */
  ff_bdp_auto_arm: boolean;
  ff_bdp_partial_payments: boolean;
  ff_bdp_cancel_order: boolean;
  ff_bdp_purchase_notes_read: boolean;
  ff_bdp_purchase_notes_draft: boolean;
  ff_bdp_purchase_notes_receive: boolean;
  /* [128A-1/F1] Conmutador de modo operativo BDP */
  modo_operacion: string;
  /* [128A-1/F4] Modalidad de anulación local de ventas */
  anulacion_modalidad: string;
  /* [128A-1/F8] Permisos operativos por acción (D8/M17) */
  permisos_catalogo_edicion: string;
  permisos_stock_ajuste: string;
  permisos_albaranes_gestion: string;
  permisos_anulacion_ventas: string;
  /* [128A-1/F8-1] Permisos de operaciones monetarias locales (F6) */
  permisos_pagos_locales: string;
  permisos_facturacion_local: string;
  /* [BKP-005] Configuración de backup BDP */
  bdp_sync_mode: string;
  bdp_backup_retention_days: number;
  bdp_auto_backup_before_write: boolean;
  /* [10AA-3] Parámetros de las escrituras a BDP (D1/D3/M13). */
  push_modalidad: string;
  bdp_tav_map: string;
  bdp_almacen_default: number;
  bdp_codreg_default: number;
  bdp_articulo_rango_inicial: number;
  bdp_documentos_auto_segundos: number;
  bdp_documentos_perfil: number | null;
  bdp_maestros_auto_segundos: number;
  bdp_clientes_auto_segundos: number;
  bdp_plano_auto_segundos: number;
  bdp_departamentos_auto_segundos: number;
  google_review_url: string;
  telefono_restaurante: string;
  url_reservas: string;
}

export const DEFAULTS: EstadoConfiguracion = {
  reserva_email_obligatorio: false,
  reserva_telefono_obligatorio: true,
  reserva_nombre_obligatorio: true,
  reserva_apellidos_obligatorio: false,
  iva_por_defecto: 10,
  nombre_restaurante: '',
  groq_api_key: '',
  auto_venta_reserva: false,
  hora_desayuno_inicio: '00:00:00',
  hora_desayuno_fin: '12:00:00',
  hora_comida_inicio: '12:00:00',
  hora_comida_fin: '18:00:00',
  hora_cena_inicio: '18:00:00',
  hora_cena_fin: '23:59:59',
  url_haddock: '',
  haddock_api_token: '',
  haddock_sync_enabled: false,
  bdp_base_url: '',
  bdp_login: '',
  bdp_password: '',
  bdp_integrator_code: '',
  bdp_configurado: false,
  bdp_sync_enabled: false,
  bdp_pos_id: 1,
  bdp_employee_id: 1,
  bdp_items_profile_id: 1,
  bdp_default_article_code: '',
  bdp_default_article_name: '',
  bdp_tender_map: '{}',
  bdp_order_type_map: '{}',
  bdp_default_customer_code: '',
  bdp_etiqueta_prueba: '',
  bdp_poll_interval_secs: 60,
  bdp_poll_enabled: false,
  bdp_auto_sync_customers: false,
  ff_bdp_auto_arm: false,
  ff_bdp_partial_payments: false,
  ff_bdp_cancel_order: false,
  ff_bdp_purchase_notes_read: false,
  ff_bdp_purchase_notes_draft: false,
  ff_bdp_purchase_notes_receive: false,
  modo_operacion: 'auto',
  anulacion_modalidad: 'credito_completo',
  permisos_catalogo_edicion: 'admin',
  permisos_stock_ajuste: 'admin',
  permisos_albaranes_gestion: 'admin',
  permisos_anulacion_ventas: 'admin',
  permisos_pagos_locales: 'admin',
  permisos_facturacion_local: 'admin',
  bdp_sync_mode: 'read_only',
  bdp_backup_retention_days: 30,
  bdp_auto_backup_before_write: true,
  push_modalidad: 'automatico',
  bdp_tav_map: '{}',
  bdp_almacen_default: 1,
  bdp_codreg_default: 1,
  bdp_articulo_rango_inicial: 90000000,
  bdp_documentos_auto_segundos: 0,
  bdp_documentos_perfil: null,
  bdp_maestros_auto_segundos: 0,
  bdp_clientes_auto_segundos: 0,
  bdp_plano_auto_segundos: 0,
  bdp_departamentos_auto_segundos: 0,
  google_review_url: '',
  telefono_restaurante: '',
  url_reservas: '',
};
