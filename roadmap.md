# Roadmap — RESTAURANTE

Sistema de restaurante con integración BDP (WebLink REST API). Backend Rust (Axum) sirve la API y la SPA React (`frontend/src/`); rama `main`. Se compila, prueba y analiza en la VPS 89 (taller) y se despliega en producción (`restaurante.wandori.us`, servicio Coolify `glory-rest`) siempre vía `coolify-manager-rs`. Stack, deploy y resumen ejecutivo BDP, íntegros en `Agente/completados/roadmap-historico-2026-10-19.md`.

## Siguiente bloque

- **La noche del piloto en el restaurante.** Es lo único que queda: los cuatro puntos de abajo se ejecutan seguidos cuando nos dejen el PC del restaurante encendido. El acceso ya está resuelto (19 de 19 checks en verde desde el deploy de `2f160cf`) y de Guillermo solo falta la fecha y el visto bueno al coste extra (`chat.md:894`). El guion de los nueve pasos y la tabla de evidencias están escritos.

## Pendientes

- [ ] `28AA-6` — **Cerrar la configuración operativa del restaurante.** Formas de pago reales consultadas en BDP (`GET /api/bdp/tenders`, «Consultar BDP») y mapeadas solo las que use el restaurante, cada código existente y activo; canales mesa y barra validados creando una comanda real de cada tipo (sin domicilio); perfil de documentos que exista y responda —si no lo hay, pedírselo a Adrián antes de la fase de lectura—; cliente por defecto vacío; IVA solo para artículos. La puerta `02AB-8` rechaza ya una forma de pago o un canal sin equivalencia y la modificación de una comanda de barra, antes de tocar el TPV. El propietario contestó el 10/11 (`Agente/documentacion/bdp/respuestas-propietario-2026-11-10.md`): efectivo, tarjeta, transferencia y plataforma de reparto; la invitación no es forma de pago. Diagnóstico de partida: `Agente/documentacion/bdp/diagnostico-tpv-restaurante-2026-11-30.md`. Leído el 02/12 (`Agente/documentacion/bdp/lectura-tpv-restaurante-2026-12-02.md`): 18 formas de pago con su id y su nombre, y **ningún perfil de documentos válido** (1 = otro perfil, 2–25 inexistentes): hay que pedírselo a Adrián antes de la fase de lectura. Falta que la propietaria elija los códigos de efectivo, tarjeta, transferencia y plataformas y qué canales son mesa y barra. Hecho = configuración cerrada y validada contra el BDP real.
- [ ] `28AA-5` — **Comprobar el bloqueo por función contra el BDP real.** Encender cada etapa con el TPV del restaurante y ver que se niega sin su dato y escribe con él (`src/services/bdp_write_guard/bloqueos.rs`). Hecho = cada función probada contra el real.
- [ ] `28AA-7` — **Localizar el artículo del `[200109]`.** Solo lectura con `ExportArticles` por rangos de códigos (bisección, ~20 peticiones para 562 artículos). Corregir es escritura (`ModifyArticleAndUpdateProfile`) y la autoriza la usuaria esa noche; si no, queda el código anotado en el diagnóstico. No bloquea el piloto: catálogo y precios se leen por el perfil. Hecho = el artículo identificado por código.
- [ ] `28AA-4` — **Ejecutar las nueve etapas del guion.** `Agente/documentacion/bdp/guion-piloto-restaurante-2026-11-28.md`, con su fila de evidencia en `evidencias-piloto-2026-11-28.md`. Antes del paso 2, poner la marca de prueba en Configuración y quitarla al terminar; al final, sacar el informe con el rango de la noche (`28AA-8`, ya implementado). El paso 3 mide además si la licencia real arrastra los topes del demo (6 líneas por comanda, mesas 1–3); el 5 («adoptar el estado del TPV») se hace aquí porque el demo ya caducó. La etapa 0 no se da por resuelta por la conectividad del 03/11, sino por el paso 2 (un servicio completo comparado). Hecho = las etapas 0–5 ejecutadas con su fila de evidencia.

## Bloqueos

- **El TPV demo caducó el 1/12/2026 y ya no hace falta.** Guillermo usó el entorno de pruebas (`rest-dev`) y lo que quedaba por medir allí —el paso 5 del guion, «adoptar el estado del TPV»— se hace en el restaurante. La renovación de la licencia la gestiona él; es opcional.
- Licencia WebLinkRestAPI (servicio 84): resuelta el 28/10/2026 (`Agente/completados/tareas-2026-10-28.md`).
- Punto 4.5 de la lista de Guillermo: hecho el 29/10 (reinicio manual decidido por la usuaria). **Corrección del 28/11:** decía que WebLinkRestAPI no tiene proceso propio (sirve HTTP.sys) y era falso desde el 24/11: WebLinkRestAPI **es** `TpvNet.exe` (puerto 8070 sobre HTTP.sys) y BDP.NET es `SvrWCF.exe` (9011/9021), que no está en el camino de escritura (`Agente/documentacion/bdp/pruebas-segunda-lista-2026-11-23.md:170-182`). Reiniciar WebLinkRestAPI es reiniciar `TpvNet`, y eso lo hace ahora la tarea `bdp-tpv-arranque`.
- Mesa 1 (`cd4224d1`): era mesa con comanda abierta (300033), no tipo de comanda; ya se comprueba antes de crear (02/11).
- 24 `.sqlx` «D» en la 89: causa determinada (réplica atrasada en `02ee3c5`, anterior a `e8d4e23`; sin pérdida). Pendiente solo sincronizar la réplica con `main` (la usuaria decide cuándo; no se toca por iniciativa propia).
- Piloto con hardware: D03a y D09a (impresora de cocina); D31 no bloquea el piloto (cocina y llamada al camarero quedan apagadas hasta que el restaurante las confirme, y el ajuste es del terminal); D32 necesita responsables nominales aprobados por Guillermo y el restaurante.
- Límites declarados por la usuaria el 28/10/2026: D21 séptimo aviso «cambiar estado» (Monitor de Cocina); D27 (cierre de turno sin movimiento de stock en el TPV del cliente); D23-m (comandas abiertas, sin decisión de producto); el TPV no emite aviso al cambiar líneas (4.3): ver `02AB-2`.

## Planes activos

- `Agente/planes/plan-modo-prueba-bdp-2026-10-31.md` — `31AA-1` — entorno de pruebas en la 89 conectado al BDP del portátil, con aviso fijo.
- `Agente/planes/plan-correcciones-piloto-bdp-2026-10-26.md` — correcciones antes del piloto BDP (pruebas locales sin licencia hechas; falta repetir con la licencia 84 y el piloto). Guía de Guillermo: `Agente/usuario/plan-practico-avance-bdp-guillermo-2026-10-28.docx` (piloto por etapas 0–5).
- `Agente/planes/anexo-b8-aceptacion-2026-10-08.md` — `anexo-b8-aceptacion-2026-10-08` — fichas de aceptación D, pendientes de ejecución.
- `Agente/planes/plan-50k-2026-09-16.md` — `169A-5` — escalar a 50.000 personas con caché, CDN y re-medición.
- `Agente/planes/plan-alcance-local-bdp-2026-10-01.md` — `01AA-1` — alcance real con el TPV local licenciado.
- `Agente/planes/plan-auditoria-completa-2026-03-30.md` — `plan-auditoria-completa-2026-03-30` — auditoría completa del proyecto (abierta desde marzo).
- `Agente/planes/plan-catalogo-bdp-front-honesto-2026-09-15.md` — `plan-catalogo-bdp-front-honesto-2026-09-15` — catálogo BDP: front honesto y estado del push.
- `Agente/planes/plan-compras-bdp-2026-07-25.md` — `plan-compras-bdp-2026-07-25` — compras BDP fase 1 (lectura de albaranes).
- `Agente/planes/plan-correccion-auditoria-sentinel-2026-08-08.md` — `plan-correccion-auditoria-sentinel-2026-08-08` — simplificación y confiabilidad de Sentinel.
- `Agente/planes/plan-deploy-desde-cero-2026-09-18.md` — `plan-deploy-desde-cero-2026-09-18` — deploy a producción desde cero (BD limpia, env, usuario seguro); sin ejecutar.
- `Agente/planes/plan-deploy-produccion-intuitividad-2026-08-08.md` — `plan-deploy-produccion-intuitividad-2026-08-08` — intuitividad y despliegue BDP; borrador sin ejecutar.
- `Agente/planes/plan-desbordamiento-plano-2026-03-31.md` — `plan-desbordamiento-plano-2026-03-31` — desbordamiento del plano de sala (abierto desde marzo).
- `Agente/planes/plan-fase-d-avisos-bdp-2026-09-19.md` — `199A-1` — receptor de avisos BDP hacia la web.
- `Agente/planes/plan-fase-d-bdp-local-2026-10-10.md` — `plan-fase-d-bdp-local-2026-10-10` — fase D sobre BDP local.
- `Agente/planes/fase-d-bdp-local-2026-10-10/plan-fase-d-bdp-local-2026-10-10-07-bitacora-parte-1.md` — bitácora de la fase D local (parte 1; la parte 2 en la misma carpeta, `-08-bitacora-parte-2.md`).
- `Agente/planes/plan-fase-d-cierre-2026-10-20.md` — `10AA-3` — cierre del resto de la fase D.
- `Agente/planes/plan-glory-rs-template-2026-03-28.md` — `plan-glory-rs-template-2026-03-28` — glory-rs como framework reutilizable (abierto desde marzo).
- `Agente/planes/plan-origen50k-2026-09-17.md` — `179A-1` — abaratar el origen y llegar a 50k.
- `Agente/planes/plan-pagos-parciales-bdp-2026-07-25.md` — `plan-pagos-parciales-bdp-2026-07-25` — pagos parciales BDP (AddOrderPayment); pruebas con simulador pendientes.
- `Agente/planes/plan-pendientes-bdp-2026-07-23.md` — `plan-pendientes-bdp-2026-07-23` — pendientes de la integración BDP.
- `Agente/planes/plan-perf-vps-2026-09-16.md` — `plan-perf-vps-2026-09-16` — despliegue seguro en VPS e informe de rendimiento sin tocar el BDP real.
- `Agente/planes/plan-pruebas-escritura-bdp-real-2026-08-04.md` — `plan-pruebas-escritura-bdp-real-2026-08-04` — pruebas reales de escritura BDP (cliente, comanda, pago, factura); la fase 2.3 espera.
- `Agente/planes/plan-revision-integral-bdp-2026-09-14.md` — `149A-1` — revisión integral BDP desde cero, con confirmación visual.
- `Agente/planes/plan-saas-servidor-seguridad-2026-09-09.md` — `099A-1` — paquete restaurante: hosting UE, MFA, SaaS y seguridad.
- `Agente/planes/plan-seguridad-escrituras-bdp-2026-09-14.md` — `149A-2` — escrituras BDP con auditoría, simulaciones y confirmación visual.
- `Agente/planes/plan-stock-bdp-gestionable-2026-07-25.md` — `plan-stock-bdp-gestionable-2026-07-25` — stock BDP: página individual de solo lectura.
- `Agente/planes/plan-sync-importar-exportar-bdp-2026-09-15.md` — `159A-2` — unificar los botones de sync en Importar/Exportar.
- `Agente/planes/plan-verificacion-guia-guillermo-2026-10-05.md` — `plan-verificacion-guia-guillermo-2026-10-05` — verificación de la guía de Guillermo (8 bloques); ninguno verificado.
- `Agente/planes/plan-visibilidad-bdp-frontend-2026-07-23.md` — `plan-visibilidad-bdp-frontend-2026-07-23` — completar la visibilidad BDP en el frontend.
