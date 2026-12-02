# Lectura del TPV del restaurante — formas de pago y perfil de documentos

Fecha: 2026-12-02. Destino: producción (`https://restaurante.wandori.us`) contra
`bdp_base_url = http://100.83.196.35:8068` (BDP 36.2). **Solo lectura**: se encendió
la etapa `lectura`, se consultó y se volvió a apagar; verificado al final
(`categoria: lectura, activo: false`).

## Formas de pago que publica el TPV

`GET /api/bdp/tenders` (18). Todas con `tipo: 1`.

| Id | Nombre | Lectura |
|---|---|---|
| 1 | Contado | efectivo genérico |
| 2 | SABADELL | tarjeta |
| 3 | La Caixa | tarjeta |
| 4 | BANKINTER | tarjeta |
| 5 | BANKIA | tarjeta |
| 6 | SANTANDER | tarjeta |
| 7 | EFECTIVO | efectivo |
| 15 | Manual CashGuard | efectivo (caja) |
| 16 | AMEX | tarjeta |
| 17 | TAKE WAY | plataforma |
| 18 | JUST EAT | plataforma |
| 19 | UMAPPI | plataforma |
| 20 | EFECT. JUST EAT | plataforma en efectivo |
| 21 | EFECT. UBER EATS | plataforma en efectivo |
| 22 | CREDITO CLIENTE | crédito |
| 23 | IBERCAJA | tarjeta |
| 24 | GLOVO | plataforma |
| 25 | UBER | plataforma |

No se ha escrito `bdp_tender_map` en producción (sigue `{}`): qué códigos usa el
restaurante para efectivo, tarjeta, transferencia y plataformas lo decide la
propietaria; el distribuidor solo ha dicho las cuatro categorías
(`respuestas-propietario-2026-11-10.md`).

## Perfil de exportación de documentos: no existe

Probados los perfiles **1 a 25** con `POST /API/ExportProfiles/Documents` a través
del check del dry-run (`check_documentos_perfil`). Resultado uniforme:

- 1 → `[403900]-PERFIL DE EXPORTACIÓN INCORRECTO` (existe, pero no es de documentos).
- 2 a 25 → `[403900]-NO EXISTE EL PERFIL DE EXPORTACIÓN N`.

Coincide con la medición del 2026-10-21 contra el BDP de demostración
(`Agente/completados/tareas-2026-10-21.md:740-760`): el 1 es el único que existe y no
sirve. Conclusión: **el TPV del restaurante no tiene un perfil de documentos válido**;
hay que pedírselo a Adrián antes de la fase de lectura, como pidió el distribuidor.

## Resto de la lectura (`GET /api/bdp/explorar`)

Departamentos 21, salones 7, empleados 3, clientes 5. Artículos: `[200109]-ALGUNO DE
LOS ARTÍCULOS CONTIENE ERRORES DE VALIDACIÓN` — sigue sin poder exportarse el catálogo
entero (`28AA-7`).

## Estado de producción al terminar

- `bdp_documentos_perfil = NULL` (la sonda lo dejó en 25 y se restauró con
  `coolify-manager.exe run-sql --name glory-rest`).
- Dry-run: 19/19 comprobaciones en verde, 0 fallos.
- `bdp_tender_map = {}`, `bdp_order_type_map = {}`, `bdp_default_customer_code = ""`,
  `bdp_sync_mode = read_only`, etapa `lectura` apagada.

## Guiones usados

`C:\tmp\bdp-lectura\` (`tenders2.mjs`, `perfil.mjs`, `cfg2.mjs`, `verif.mjs`), con las
credenciales leídas del `.env` del proyecto y nunca impresas.
