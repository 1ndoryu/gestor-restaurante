# Guion del piloto en el restaurante — nueve pasos

Tarea `28AA-4`. El plan de Guillermo del 28/10 (`Agente/usuario/plan-practico-avance-bdp-guillermo-2026-10-28.docx`, §7)
fija seis etapas; el mensaje del 26/11 las baja a un piloto y la respuesta del 27/11 dice «los
nueve pasos los tenemos preparados».

**Revisión del 1/12 con su respuesta a los nueve pasos.** Cinco cambios, todos suyos:

- La anulación se saca del paso 3 y pasa a ser un paso propio, **después** del conflicto: antes
  el guion anulaba la comanda y luego seguía trabajando sobre ella.
- La lectura de un servicio completo **deja de ser un paso nocturno**: exige un servicio entero y
  pasa a una fase previa en solo lectura.
- El paso de caída y recuperación incluye un **reinicio real de Windows**.
- Los tickets de prueba van **marcados** con el texto que acordó con el restaurante, y al
  terminar se le entrega la lista de comandas, tickets, importes y formas de pago.
- El demo vencido **no frena el piloto**: si aparece un fallo de código, se apaga esa función y se
  pide a BDP reactivar el demo antes de corregir. Ninguna corrección se prueba en producción.

Reglas que valen para todos los pasos:

- **Fuera del horario de servicio**, en la franja que acuerde Guillermo, con la web y el TPV a
  la vista y una copia reciente del restaurante hecha (§6 del plan).
- **Ninguna escritura automática.** Todo lo que escribe se hace con una categoría encendida a
  mano y se apaga al terminar el paso. La vuelta rápida a solo lectura
  (`POST /api/bdp/permisos-automaticos/solo-lectura`) apaga las ocho categorías de golpe, en una
  transacción y dejando rastro en el historial.
- **Cada paso deja una fila en la tabla de evidencias** (`evidencias-piloto-2026-11-28.md`).
  Sin evidencia, el paso no cuenta como superado.
- **Se para el piloto** ante comanda duplicada, cambio perdido, cobro o factura dudosa, o
  descuadre de stock: se apaga todo y se vuelve a solo lectura antes de seguir.

## Fase previa — lectura de un servicio completo (no es un paso nocturno)

Solo lectura, con el restaurante abierto y trabajando con normalidad. Se enciende `lectura` y se
deja correr un servicio entero; no hay que estar pendiente: la web registra los datos y después
se comparan. Se supera si, al revisar el servicio, la web y el TPV dan el mismo dato en
artículos, clientes, comandas conocidas y documentos: ninguna diferencia.

El servicio tiene que ser **de verdad**, no una simulación: es lo único que prueba que la lectura
aguanta volumen, comandas abiertas y cambios hechos en el terminal a lo largo de horas.

## Los nueve pasos

| # | Paso | Qué se enciende | Qué se hace | Se supera si |
|---|---|---|---|---|
| 1 | Diagnóstico del restaurante | nada (solo lectura) | `GET /api/configuracion/bdp/sync-dry-run` contra el TPV del restaurante (19 checks; `/diagnostico` solo da health/login/licencia) | Los 19 en verde y la salida archivada; los cuatro mapeos vacíos ya impiden encender las etapas que los exigen (`28AA-5`). **Dado por superado el 30/11**: 19 de 19 con `listo_para_sincronizar: true` tras desplegar `2f160cf` |
| 2 | Comanda creada desde la web | `comandas` | Crear una comanda de mesa desde la web | Aparece en el TPV con el mismo identificador, las mismas líneas y el mismo total |
| 3 | Modificación de esa comanda | `comandas` + `modificaciones` | Añadir línea, cambiar unidades, cambiar comentario, retirar línea | Cada cambio se ve en el TPV y la web relee lo que el TPV tiene, no lo que ella creía |
| 4 | Conflicto web ↔ TPV | las mismas dos | Cambiar la misma comanda primero desde la web y luego desde el TPV | La web detecta el cambio del TPV, marca la venta para revisión y no la reescribe sola; el botón «aceptar estado del TPV» (`POST /api/bdp/avisos/{id}/aceptar-tpv`) adopta sus líneas solo tras escribir la confirmación con el número de comanda |
| 5 | Anulación | `comandas` | Anular la comanda de los pasos 2–4 desde la web, ya sin más cambios; de reserva, una comanda nueva solo para esto | La anulación llega al TPV y la comanda queda cerrada allí; en la web no queda nada pendiente ni reintentándose |
| 6 | Comandas nacidas en el TPV | `comandas` + `modificaciones` | Crear una comanda en el TPV sin tocar la web | Entra sola en el ciclo siguiente, con líneas e importe, aunque la web no conocía su identificador |
| 7 | Cobros | `pagos` (`facturas` solo si se prueba la factura) | Pago parcial, segundo, tercero y un cuarto; doble clic; después uno de cada forma de pago que dijo el propietario (efectivo, tarjeta, transferencia, plataforma de reparto, invitación) | El TPV admite más de tres pagos sucesivos; un doble clic no cobra dos veces; ninguna factura sale duplicada |
| 8 | Caída y recuperación | las del paso en curso | Cortar brevemente el proceso de sincronización, luego WebLinkRestAPI y luego BDP.NET; provocar una pérdida de respuesta a mitad de cobro; y **reiniciar Windows** sin nadie delante | Al volver, la cola y los vínculos se recuperan sin duplicar comandas, cobros ni facturas, la web consulta antes de reintentar, y tras el reinicio de Windows la conexión, el terminal y la lectura vuelven solos, sin reinstalar nada ni renovar claves |
| 9 | Invitación y barra | `comandas` | Una invitación en un ticket real con el interruptor encendido un momento; y modificar una comanda de barra | La invitación sale a 0,00 en el ticket; la modificación de barra **no se aplica** —BDP cerró el 30/11 que no hay endpoint— y se documenta cómo se comporta el TPV del restaurante frente al demo |

Los pasos 1 a 5 son las etapas **1 y 2** del plan de Guillermo; el 6 cierra la lectura de comandas
nacidas en el terminal, el 7 es la etapa **4** y el 8 la de reinicios (4.5). El stock es la etapa
**3** y **no está en este guion**: el propietario dijo el 10/11 «cuando esté implantado se le sacará
partida comida personal stock etc.», así que queda pospuesta y no bloquea el piloto.
La etapa **5** (automático estable) no es un paso: es lo que queda encendido cuando los anteriores
están superados.

### El reinicio de Windows del paso 8

El PC no tiene contraseña de Windows. Lo que no vuelve solo tras el reinicio es la **sesión**:
Tailscale instala un servicio que arranca con Windows y se conecta sin nadie, pero la tarea
`bdp-tpv-arranque` corre **al iniciar sesión**, y en el demo su `TpvNet` abrió pidiendo la clave de
usuario del TPV (`arranque-tpv-demo-2026-11-28.md:66-71`; medido sobre el demo, no sobre el
terminal del restaurante). Si nadie inicia sesión, el PC vuelve encendido y conectado pero sin
terminal, y desde fuera no se abre una sesión de escritorio que no existe. Para el paso 8 hay tres
cosas que solo se saben allí: si Tailscale está como servicio en arranque automático, si la tarea
del TPV llega a lanzar el terminal sin sesión, y si el terminal del restaurante pide clave o entra
con el campo vacío.

Se hace en dos tiempos y no bloquea nada:

1. **Durante la noche**, reinicio real de Windows y comprobación de lo que vuelve solo —los
   servicios reales de Tailscale (`Tailscale` y `TailscaleUpdater`) y el resto de la cadena—.
2. **A la mañana siguiente**, cuando alguien abra la sesión en el restaurante, se comprueba que
   Tailscale y el terminal vuelven solos al iniciar sesión y que la lectura sigue viva. Si no
   vuelven, es un hallazgo del piloto y se anota.

Automatizar la entrada a Windows guarda la clave de esa máquina en el registro: lo decide el
restaurante, no nosotros. Si el arranque sin sesión resulta ser un problema en el restaurante, la
solución no es una clave en el registro, sino pedirle a BDP que el terminal arranque como servicio.

## Los tickets de prueba

El restaurante aceptó que los tickets del piloto **se queden mezclados con los reales** si van
identificados. No se crea serie especial ni se rectifican después.

- Cada venta de prueba lleva delante del comentario de la comanda el texto
  **«PRUEBA INTEGRACIÓN WEB–BDP – NO ES VENTA REAL»**, que se configura en la web y se apaga al
  terminar la noche.
- Se anotan el número de comanda y el número de ticket de cada prueba.
- Al terminar, se entrega a Guillermo la lista con sus importes y formas de pago, sacada del
  informe del piloto (`GET /api/bdp/piloto/informe`).

## Lo que hay que tener resuelto antes del paso 1

- **Formas de pago**: rellenado `BDP_TENDER_MAP_JSON` con las cinco que usará el restaurante, y
  validadas contra el terminal. Con el mapa vacío los cobros salen sin `TenderId` y la factura
  automática se salta en silencio.
- **Canales de mesa y barra**: rellenado `BDP_ORDER_TYPE_MAP_JSON`. Con el mapa vacío todo sale
  como barra. Mesa ya viaja con su tipo y su mesa; faltan barra y comedor confirmados en el piloto.
- **Perfil de documentos**: un código de perfil que exista de verdad en BDP y responda a la
  lectura (`ExportProfiles/Documents`). Ese sí puede necesitar a Adrián: si ningún perfil
  responde, Guillermo se lo pide a él.
- **Cliente por defecto** puede quedar vacío (las ventas sin cliente no envían `Customer`) y el
  **mapeo de IVA solo se exige para crear artículos**: la comanda resuelve el IVA por línea.
- El cuestionario del §3 **ya está contestado** (propietario, 10/11, en
  `respuestas-propietario-2026-11-10.md`): efectivo, tarjeta, transferencia, plataforma de
  reparto e invitación; canales mesa, barra, domicilio, web y plataformas; solo ticket o factura
  simplificada; sin propinas, cocina, camarero, stock ni escandallos.
- **Fecha del piloto**. Nunca se ha fijado (`chat.md:962`, `chat.md:1066`): fuera del horario de
  servicio y en la franja que él diga. La lectura previa va antes, en un servicio normal.

## Cómo se enciende y se apaga

Los interruptores son por categoría y **activar una no habilita otra** (`CATEGORIAS` en
`src/services/bdp_write_guard/permisos_automaticos.rs:28`). Son diez: `lectura`, `comandas`,
`modificaciones`, `descuentos`, `articulos_clientes`, `propinas_puntos`, `pagos`, `facturas`,
`stock` y `camarero`. Por encima de todas está el freno general: con `bdp_sync_mode` en
`solo_lectura` ninguna escribe aunque su interruptor esté encendido
(`permisos_automaticos.rs:4-5`).

- Encender o apagar una: `PUT /api/bdp/permisos-automaticos/{categoria}` con `{"activo": true}`.
- Volver a solo lectura de golpe: `POST /api/bdp/permisos-automaticos/solo-lectura`.
- Cada cambio queda en el historial y se ve en `GET /api/bdp/permisos-automaticos/actividad`.

**Las invitaciones no se encienden con un interruptor de permisos**: están apagadas en el código
(`INVITACIONES_HABILITADAS = false`, `src/services/invitacion.rs:21`) y probarlas exige
recompilar y desplegar con eso en `true`, y volver a `false` al terminar.

## Si el piloto descubre un fallo

Se apaga esa función, se deja el resto en solo lectura y **no se corrige contra el restaurante**.
Se pide a BDP reactivar el entorno demo y la corrección se prueba allí antes de volver a
producción. El demo vencido no impide empezar el piloto; solo impide corregir durante él.
