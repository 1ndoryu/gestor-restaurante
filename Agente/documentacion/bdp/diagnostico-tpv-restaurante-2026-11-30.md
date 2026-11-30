# Diagnóstico del TPV del restaurante — 30/11/2026

`21AB-4b`. Primer diagnóstico real contra el BDP del restaurante, desde producción
(`https://restaurante.wandori.us`), en solo lectura: login de administrador, `GET
/api/configuracion/bdp/diagnostico` y `GET /api/configuracion/bdp/sync-dry-run` (la comanda
viaja con `OnlyCheck`). Ninguna escritura en el TPV ni en producción.

## Por qué el 27/11 no respondía: no era el TPV

Las claves de Tailscale de los dos nodos habían caducado. Tailscale las vence a los 180 días
por defecto y ambos se dieron de alta en mayo:

| Nodo | Clave caducó | Estado el 30/11 |
|---|---|---|
| `restaurante-bdp` (PC del restaurante) | 16/11 | reconectado, clave nueva, caducidad desactivada |
| `coolify-vps1` (VPS de producción) | 17/11 | reautenticado; entra al tailnet y sale con `100.91.173.54` |

El PC del restaurante se reconectó al desactivarle la caducidad en el panel. El nodo de
producción necesitó `tailscale up` desde el propio host: `coolify-manager.exe tailscale
--hostname coolify-vps1` sin clave. **El `--hostname` es obligatorio en la reautenticación**:
sin él, `tailscale up` responde «requires mentioning all non-default flags» y el nodo se queda
pendiente sin dar URL de login. Pasar `--auth-key` en ese estado devuelve «invalid key: API key
does not exist» aunque la clave sea correcta; la clave no es la vía para un nodo ya registrado.

## Resultado: el TPV responde

```
health_ok        true
login_ok         true
licencia_ok      true
version          36 / aplicación 01
mensaje          BDP WebLink REST API conectado correctamente
```

## Los checks no son seis: son 19, y pasa 18

| Check | Resultado en el restaurante |
|---|---|
| Health | `IsAlive=true` |
| Sesión y versión | login y versión correctos |
| Mapeo de artículos | **562 artículos** mapeados Glory→BDP |
| Perfil de artículos | existe en el TPV |
| Artículo por defecto | «VARIOS» existe |
| Terminal POS, empleado, empleado permitido en POS | correctos |
| Formas de pago del POS (lectura) | responde |
| Departamentos y artículos del perfil | responden |
| CreateOrder OnlyCheck | el destino acepta `OnlyCheck` |
| **Tarifa del catálogo** | **FALLA: `[200109]` «alguno de los artículos contiene errores de validación»** |

Los cinco vacíos **no fallan**, pero bloquean su función (y ahora los bloquea también
`28AA-5` al encenderla):

| Mapeo vacío | Consecuencia |
|---|---|
| Mapa de IVA | dar de alta artículos desde la web falla hasta mapear cada IVA a su código TA |
| Formas de pago (tenders) | los cobros salen sin `TenderId` y la venta cobrada no se factura sola |
| Order types | todas las ventas salen como `Type=0` (barra) |
| Perfil de documentos | la lectura de documentos de venta no está activa |
| Cliente por defecto | las ventas sin cliente no envían `Customer` |

`listo_para_sincronizar: false` con el mensaje «BDP aún tiene checks pendientes antes de
activar escrituras reales». `escritura_real: false`: la comanda de prueba viajó con
`OnlyCheck`.

## Lo que queda abierto, y de quién es

1. **`[200109]` en la exportación del catálogo.** Es un dato del TPV, no de la web: BDP
   rechaza la exportación porque algún artículo de su catálogo tiene errores de validación.
   Hay que localizarlo en el terminal. Sin la exportación no se puede recalcular la tarifa.
2. **Los cinco mapeos.** Se rellenan con «Consultar BDP» una vez decidido qué forma de pago,
   qué canal y qué perfil de documentos usa cada cosa.
3. **La comanda `OnlyCheck`**: el check avisa de que el destino la aceptó, pero eso no prueba
   que una instalación real no persista. Solo una comanda real lo confirma.

## Cómo repetirlo

Con `PROD_ADMIN_EMAIL` / `PROD_ADMIN_PASSWORD` del `.env` (nunca en chat ni en commits), login
más `GET /api/configuracion/bdp/diagnostico` y `GET /api/configuracion/bdp/sync-dry-run`. El
diagnóstico tarda ~3 s; el dry-run, ~2,5 s.
