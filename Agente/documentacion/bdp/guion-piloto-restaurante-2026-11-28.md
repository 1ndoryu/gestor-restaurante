# Guion del piloto en el restaurante — nueve pasos

Tarea `28AA-4`. El plan de Guillermo del 28/10 (`Agente/usuario/plan-practico-avance-bdp-guillermo-2026-10-28.docx`, §7)
fija seis etapas; el mensaje del 26/11 las baja a un piloto y la respuesta del 27/11 dice «los
nueve pasos los tenemos preparados».

**Revisión del 1/12 con su respuesta a los nueve pasos.** Seis cambios, todos suyos:

- La anulación se saca del paso 3 y pasa a ser un paso propio, **después** del conflicto: antes
  el guion anulaba la comanda y luego seguía trabajando sobre ella.
- La lectura de un servicio completo **deja de ser un paso nocturno**: exige un servicio entero y
  pasa a una fase previa en solo lectura.
- El paso de caída y recuperación incluye un **reinicio real de Windows**.
- Los tickets de prueba van **marcados** con el texto que acordó con el restaurante, y al
  terminar se le entrega la lista de comandas, tickets, importes y formas de pago.
- El paso 1 no cuenta como superado por conectar: hasta cerrar la **configuración operativa**
  (formas de pago reales, canales, perfil de documentos) la conectividad no basta.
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

**Orden del conjunto**, que es el que propuso Guillermo el 1/12: primero la fase de lectura de un
servicio normal, después la comparación con los datos del día siguiente, después el piloto
nocturno de los nueve pasos, luego se enciende **solo** lo que haya pasado, y durante el primer
servicio real se supervisa con la vuelta a solo lectura disponible en cualquier momento. Delivery,
stock, cocina, inventarios, devoluciones y modificación de comandas de barra quedan fuera.

## Fase previa — lectura de un servicio completo (no es un paso nocturno)

Solo lectura, con el restaurante abierto y trabajando con normalidad. Se enciende `lectura` y se
deja correr un servicio entero; no hay que estar pendiente: la web registra los datos y después
se comparan. Se supera si, al revisar el servicio, la web y el TPV dan el mismo dato en
artículos, clientes, comandas conocidas y documentos: ninguna diferencia. La comparación se hace
al servicio siguiente con el arranque normal: no prueba que algo vuelva solo, para eso está el
paso 8.

El servicio tiene que ser **de verdad**, no una simulación: es lo único que prueba que la lectura
aguanta volumen, comandas abiertas y cambios hechos en el terminal a lo largo de horas.

## Configuración operativa (parte del paso 1)

Conectado no es lo mismo que configurado. El paso 1 no se cierra hasta que esté hecho y comprobado:

- **Formas de pago reales**: se consultan las que publica el BDP del restaurante
  (`GET /api/bdp/tenders` y el botón «Consultar BDP» de Configuración) y se mapean **solo** las
  que el restaurante va a usar (efectivo, tarjeta, transferencia y plataformas). Cada código
  tiene que existir y estar activo en su BDP; uno inexistente sale en rojo.
- **Ninguna forma de pago sin equivalencia**: la web la rechaza antes de enviar y lo explica. Antes
  viajaba sin `Payments`, la comanda quedaba sin cobrar y la factura se saltaba en silencio.
- **Canales de mesa y barra**: mapeados y validados creando una comanda real de cada tipo. El
  canal y el domicilio no se validan aquí: domicilio queda fuera del piloto.
- **Perfil de documentos**: tiene que existir de verdad en BDP y responder a
  `ExportProfiles/Documents`. Si no hay ninguno válido, se lo pedimos a Adrián **antes** de la
  fase de lectura, no después.
- **Cliente por defecto**: vacío (las ventas sin cliente no envían `Customer`).
- **Mapeo de IVA**: solo se exige para dar de alta artículos; la comanda resuelve el IVA por línea.

## Los nueve pasos

| # | Paso | Qué se enciende | Qué se hace | Se supera si |
|---|---|---|---|---|
| 1 | Diagnóstico del restaurante | nada (solo lectura) | `GET /api/configuracion/bdp/sync-dry-run` contra el TPV del restaurante (19 checks; `/diagnostico` solo da health/login/licencia) | Los 19 en verde y la salida archivada; los cuatro mapeos vacíos ya impiden encender las etapas que los exigen (`28AA-5`). **Conectividad dada por superada el 30/11**: 19 de 19 con `listo_para_sincronizar: true` tras desplegar `2f160cf`. El paso **no está superado del todo** hasta cerrar la configuración operativa del apartado siguiente: conectado no es lo mismo que configurado |
| 2 | Comanda creada desde la web | `comandas` | Crear una comanda **de mesa** desde la web (no de domicilio) | Aparece en el TPV con el mismo identificador, las mismas líneas y el mismo total |
| 3 | Modificación de esa comanda | `comandas` + `modificaciones` | Añadir línea, cambiar unidades, cambiar comentario, retirar línea | Cada cambio se ve en el TPV y la web relee lo que el TPV tiene, no lo que ella creía |
| 4 | Conflicto web ↔ TPV | las mismas dos | Cambiar la misma comanda primero desde la web y luego desde el TPV | La web detecta el cambio del TPV, marca la venta para revisión y no la reescribe sola; el botón «aceptar estado del TPV» (`POST /api/bdp/avisos/{id}/aceptar-tpv`) adopta sus líneas solo tras escribir la confirmación con el número de comanda |
| 5 | Anulación | `comandas` | Crear una comanda **nueva y sin pagos** solo para esto, comprobar que existe en BDP y anularla desde la web. No se usa la de modificación y conflicto: mezclar los dos escenarios hace imposible saber qué falló | La anulación llega al TPV y la comanda queda cancelada o deja de estar disponible allí; en la web no queda nada pendiente, en error ni reintentándose |
| 6 | Comandas nacidas en el TPV | `comandas` + `modificaciones` | Crear una comanda en el TPV sin tocar la web | Entra sola en el ciclo siguiente, con líneas e importe, aunque la web no conocía su identificador |
| 7 | Cobros | `pagos` (`facturas` solo si se prueba la factura) | Pago parcial, segundo, tercero y un cuarto; doble clic; después uno de cada forma de pago que publique el BDP real y use el restaurante (efectivo, tarjeta, transferencia y plataformas) | El TPV admite más de tres pagos sucesivos; un doble clic no cobra dos veces; ninguna factura sale duplicada |
| 8 | Caída y recuperación | las del paso en curso | Cortar brevemente el proceso de sincronización, luego WebLinkRestAPI y luego BDP.NET; provocar una pérdida de respuesta a mitad de cobro; y **reiniciar Windows** (ver el apartado siguiente: antes hay que confirmar lo que vuelve solo) | Al volver, la cola y los vínculos se recuperan sin duplicar comandas, cobros ni facturas, la web consulta antes de reintentar, y tras el reinicio de Windows la lectura vuelve a BDP desde fuera sin intervención manual, sin reinstalar nada ni renovar claves |
| 9 | Invitación y barra | `comandas` | Crear una comanda de **barra** desde la web y comprobar que aparece en BDP como barra, con las mismas líneas y total; intentar editarla desde la web; y una invitación en un ticket real con la función encendida un momento | La comanda de barra se crea bien; al editarla, la web **se niega antes de enviar** y lo explica (una comanda de barra ya creada se modifica en el TPV; BDP no tiene esa operación). La invitación conserva el artículo y sale a 0,00 en el ticket |

Los pasos 1 a 5 son las etapas **1 y 2** del plan de Guillermo; el 6 cierra la lectura de comandas
nacidas en el terminal, el 7 es la etapa **4** y el 8 la de reinicios (4.5). El stock es la etapa
**3** y **no está en este guion**: el propietario dijo el 10/11 «cuando esté implantado se le sacará
partida comida personal stock etc.», así que queda pospuesta y no bloquea el piloto.
La etapa **5** (automático estable) no es un paso: es lo que queda encendido cuando los anteriores
están superados.

### El reinicio de Windows del paso 8

El reinicio se hace **al final de la noche**, como última acción del piloto, y no se hace a ciegas:
antes hay que confirmar, en el propio PC, estas cinco cosas.

1. Windows entra solo al escritorio, sin pedir contraseña ni elegir usuario.
2. BDP y WebLinkRestAPI arrancan solos con el sistema.
3. El proceso de conexión de la web arranca solo, sin abrir la aplicación a mano.
4. La herramienta de acceso remoto está disponible tras el reinicio.
5. La web vuelve a leer BDP sin reinstalar nada ni renovar claves.

Se asume, sin comprobarlo, que la cuenta de Windows no tiene contraseña: en ese caso el equipo
entra solo al arrancar. Si alguna de las cinco no se puede comprobar antes, el reinicio espera a
que haya una persona en el restaurante; sin nadie delante, un equipo que se queda en la pantalla
de inicio de sesión nos deja fuera hasta el día siguiente.

El paso se supera cuando, **después de reiniciar Windows**, BDP se puede leer desde fuera sin
ninguna intervención manual. Que alguien lo arranque por la mañana no prueba nada: esa sesión es
de una persona, no del equipo.

## Los tickets de prueba

El restaurante aceptó que los tickets del piloto **se queden mezclados con los reales** si van
identificados. No se crea serie especial ni se rectifican después.

- Cada venta de prueba lleva delante del comentario de la comanda el texto
  **«PRUEBA INTEGRACIÓN WEB–BDP – NO ES VENTA REAL»**, que se configura en la web y se apaga al
  terminar la noche.
- **El texto tiene que salir en el ticket que emite BDP**, no solo en el comentario de la web. Con
  el primer ticket del piloto se abre o se imprime el documento desde el TPV y se comprueba a la
  vista. Si no aparece, **se deja de emitir tickets de prueba** hasta llevarlo a un campo que BDP
  sí imprima: el marcador en la web no sirve si el cliente recibe un ticket indistinguible.
- Se anotan el número de comanda, el número de ticket, el importe y las formas de pago de cada
  prueba.
- Al terminar, se entrega a Guillermo la lista con sus importes y formas de pago, sacada del
  informe del piloto (`GET /api/bdp/piloto/informe`).

## Lo que hay que tener resuelto antes del paso 1

- **Formas de pago**: `BDP_TENDER_MAP_JSON` con las que publica su BDP y va a usar el
  restaurante, consultadas antes en «Consultar BDP». Una forma sin equivalencia, o sin forma,
  hoy rechaza el envío antes de tocar el TPV; antes viajaba sin `Payments` y la factura se
  saltaba en silencio.
- **Canales de mesa y barra**: `BDP_ORDER_TYPE_MAP_JSON` con todos los canales que se van a usar.
  Un canal sin equivalencia también rechaza el envío con su motivo; antes caía en barra.
- **Perfil de documentos**: un código de perfil que exista de verdad en BDP y responda a la
  lectura (`ExportProfiles/Documents`). Ese sí puede necesitar a Adrián: si ningún perfil
  responde, Guillermo se lo pide a él.
- **Cliente por defecto** puede quedar vacío (las ventas sin cliente no envían `Customer`) y el
  **mapeo de IVA solo se exige para crear artículos**: la comanda resuelve el IVA por línea.
- El cuestionario del §3 **ya está contestado** (propietario, 10/11, en
  `respuestas-propietario-2026-11-10.md`): efectivo, tarjeta, transferencia y plataforma de
  reparto; canales mesa, barra, domicilio, web y plataformas; solo ticket o factura simplificada;
  sin propinas, cocina, camarero, stock ni escandallos. **La invitación no es una forma de pago**:
  es una marca por línea, se prueba aparte en el paso 9 y no entra en el mapa de formas de pago.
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
recompilar y desplegar con eso en `true`, y volver a `false` al terminar. La invitación **no es
una forma de pago**: no entra en `BDP_TENDER_MAP_JSON` y se prueba aparte en el paso 9.

## Si el piloto descubre un fallo

Se apaga esa función, se deja el resto en solo lectura y **no se corrige contra el restaurante**.
Se pide a BDP reactivar el entorno demo y la corrección se prueba allí antes de volver a
producción. El demo vencido no impide empezar el piloto; solo impide corregir durante él.
