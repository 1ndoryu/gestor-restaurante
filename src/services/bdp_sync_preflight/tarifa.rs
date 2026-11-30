/* [28AA-6] Tarifa del catalogo: `TypePrice` 1-5 de `ExportArticles`, con el
 * perfil de items (`GetPOSList`) como segunda medida cuando `ExportArticles`
 * se niega con `[200109]`. Vive aparte de `configuracion.rs` porque tiene su
 * propio par de endpoints y sus pruebas. */

use serde_json::Value;

use super::campos::{number_f64, value_array};
use super::{BdpSyncDryRunCheck, BdpSyncDryRunResponse};
use crate::models::ConfiguracionRestaurante;
use crate::services::bdp_weblink::BdpWeblinkClient;
use crate::services::bdp_weblink_catalog::{
    BdpExportArticleItem, BdpExportArticlesRequest, BDP_ARTICLE_LIST_KEYS,
};

/// [28AA-6] Precio del articulo en la tarifa `1..=5`. `GetPOSList` manda el
/// precio de la tarifa 1 en `Price`; las demas, en `PriceN`. Sin dato es `None`
/// y el articulo no cuenta como "con precio".
fn precio_en_tarifa(item: &BdpExportArticleItem, tarifa: i32) -> Option<f64> {
    let elegido = match tarifa {
        1 => item.price1.as_ref().or(item.price2.as_ref()),
        2 => item.price2.as_ref(),
        3 => item.price3.as_ref(),
        4 => item.price4.as_ref(),
        5 => item.price5.as_ref(),
        _ => None,
    };
    elegido.and_then(|precio| f64::try_from(*precio).ok())
}

/// [21AB-4] Tarifa del catalogo (`TypePrice` 1-5 de `ExportArticles`). Se
/// comprueba que la tarifa configurada devuelve precios de verdad: una tarifa
/// sin precios deja el catalogo vacio sin dar error.
pub(super) async fn check_catalog_price_type(
    config: &ConfiguracionRestaurante,
    client: &BdpWeblinkClient<'_>,
    response: &mut BdpSyncDryRunResponse,
) {
    const ENDPOINT: &str = "/API/Articles/Export";
    let tarifa = config.bdp_catalog_price_type;
    if !(1..=5).contains(&tarifa) {
        response.checks.push(BdpSyncDryRunCheck::error(
            "Tarifa del catalogo",
            "bdp_catalog_price_type",
            format!("TypePrice={tarifa}: BDP solo admite tarifas de 1 a 5"),
        ));
        return;
    }

    let check = match client
        .export_articles(&BdpExportArticlesRequest::all_web_articles(tarifa))
        .await
    {
        Ok(valor) => {
            let articulos: Vec<Value> = value_array(&valor, BDP_ARTICLE_LIST_KEYS)
                .cloned()
                .unwrap_or_default();
            /* `ExportArticles` devuelve la tarifa pedida en `Price`; las
             * variantes `Price1..Price5` se aceptan por si otra version las
             * manda con sufijo. Lo que importa es que haya precio > 0: una
             * tarifa vacia deja el catalogo sin precios y sin error. */
            let campo = format!("Price{tarifa}");
            let campos = ["Price", "Price1", campo.as_str()];
            let con_precio = articulos
                .iter()
                .filter(|articulo| number_f64(articulo, &campos).is_some_and(|precio| precio > 0.0))
                .count();
            if articulos.is_empty() {
                BdpSyncDryRunCheck::error(
                    "Tarifa del catalogo",
                    ENDPOINT,
                    "La exportacion no devolvio articulos: el TPV no tiene articulos web",
                )
            } else if con_precio == 0 {
                BdpSyncDryRunCheck::error(
                    "Tarifa del catalogo",
                    ENDPOINT,
                    format!(
                        "Ninguno de los {} articulos exportados trae precio: la tarifa {tarifa} no esta configurada",
                        articulos.len()
                    ),
                )
            } else {
                BdpSyncDryRunCheck::ok(
                    "Tarifa del catalogo",
                    ENDPOINT,
                    format!("{con_precio} articulos con precio en la tarifa {tarifa}"),
                    Some(con_precio),
                    Some(format!("tarifa {tarifa}")),
                )
            }
        }
        /* [28AA-6] `[200109]` no dice que el TPV este roto: dice que algun
         * articulo del catalogo web no pasa la validacion de BDP y por eso
         * BDP se niega a exportarlo. El universo de articulos que
         * `CreateOrder` puede referenciar es el perfil de items
         * (`GetPOSList`), que ya es el fallback del snapshot. Se comprueba
         * la misma tarifa sobre el perfil: si trae articulos con precio, la
         * exportacion falla pero las comandas y los precios web funcionan,
         * y el check no puede seguir tumbando `listo_para_sincronizar`. */
        Err(error) if error.to_string().contains("[200109]") => {
            check_catalog_price_in_profile(client, tarifa, &error.to_string()).await
        }
        Err(error) => BdpSyncDryRunCheck::error(
            "Tarifa del catalogo",
            ENDPOINT,
            format!("No se pudo exportar el catalogo: {error}"),
        ),
    };
    response.checks.push(check);
}

/// [28AA-6] Tarifa comprobada sobre el perfil de items, que es lo que
/// `CreateOrder` referencia. Solo se llama cuando `ExportArticles` falla
/// con `[200109]`: el resultado dice si el catalogo web esta roto o si el
/// restaurante se queda sin escribir comandas.
async fn check_catalog_price_in_profile(
    client: &BdpWeblinkClient<'_>,
    tarifa: i32,
    error_export: &str,
) -> BdpSyncDryRunCheck {
    const NOMBRE: &str = "Tarifa del catalogo";
    const ENDPOINT: &str = "/API/Articles/GetPOSList";

    let perfil = match client.list_profile_articles().await {
        Ok(perfil) => perfil,
        Err(fallo) => {
            return BdpSyncDryRunCheck::error(
                NOMBRE,
                ENDPOINT,
                format!("ExportArticles fallo ({error_export}) y el perfil no respondio: {fallo}"),
            );
        }
    };
    if perfil.is_empty() {
        return BdpSyncDryRunCheck::error(
            NOMBRE,
            ENDPOINT,
            "ExportArticles fallo ([200109]) y el perfil devolvio una lista vacia: no hay \
             ningun articulo que verificar."
                .to_string(),
        );
    }
    let con_precio = perfil
        .iter()
        .filter(|item| precio_en_tarifa(item, tarifa).is_some_and(|precio| precio > 0.0))
        .count();
    if con_precio == 0 {
        return BdpSyncDryRunCheck::error(
            NOMBRE,
            ENDPOINT,
            format!(
                "Ninguno de los {} articulos del perfil trae precio en la tarifa {tarifa}: \
                 el catalogo web saldria sin precios. (ExportArticles fallo igualmente: \
                 [200109])",
                perfil.len()
            ),
        );
    }
    BdpSyncDryRunCheck::ok(
        NOMBRE,
        ENDPOINT,
        format!(
            "{con_precio} de {} articulos del perfil con precio en la tarifa {tarifa}. \
             ExportArticles falla con [200109] por articulos invalidos del catalogo web en \
             el terminal; eso no bloquea comandas ni precios, pero mientras siga asi no se \
             puede exportar el catalogo completo.",
            perfil.len()
        ),
        Some(con_precio),
        Some(format!("tarifa {tarifa}, perfil de items")),
    )
}

#[cfg(test)]
mod tests {
    use super::check_catalog_price_type;
    use crate::models::ConfiguracionRestaurante;
    use crate::services::bdp_sync_preflight::BdpSyncDryRunResponse;
    use crate::services::bdp_weblink::BdpWeblinkClient;
    use serde_json::{json, Value};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn config_de_prueba() -> ConfiguracionRestaurante {
        let mut config = crate::services::bdp_sync_preflight::tests::config();
        config.bdp_items_profile_id = 2;
        config
    }

    async fn login_en(server: &MockServer) {
        Mock::given(method("POST"))
            .and(path("/Auth/Login"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "ErrorMessage": "",
                "AuthSession": {"Token": "t", "ExpiresIn_InSecconds": 3540}
            })))
            .mount(server)
            .await;
    }

    /* [28AA-6] El restaurante devuelve [200109] en ExportArticles. Si el
     * perfil de items —el universo real de CreateOrder— responde y trae
     * precios, el check no puede seguir en rojo: la comanda se escribe y el
     * precio existe. Solo se cae si el perfil tampoco sirve. */
    async fn montar_export_200109_y_perfil(server: &MockServer, articulos_perfil: Value) {
        Mock::given(method("POST"))
            .and(path("/API/Articles/Export"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "ErrorMessage": "[200109]-ALGUNO DE LOS ARTÍCULOS CONTIENE ERRORES DE VALIDACIÓN"
            })))
            .mount(server)
            .await;
        Mock::given(method("POST"))
            .and(path("/API/Articles/GetPOSList"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "ErrorMessage": "",
                "ArticleListData": articulos_perfil
            })))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn el_200109_no_tumba_la_tarifa_si_el_perfil_tiene_precios() {
        let server = MockServer::start().await;
        login_en(&server).await;
        montar_export_200109_y_perfil(
            &server,
            json!([
                {"ArtCode": 1001, "ArtDescription": "CAFE", "Price": 1.5},
                {"ArtCode": 1002, "ArtDescription": "AGUA", "Price": 1.0}
            ]),
        )
        .await;
        let mut config = config_de_prueba();
        config.bdp_base_url = server.uri();
        let client = BdpWeblinkClient::new(&config);

        let mut response = BdpSyncDryRunResponse::new(true);
        check_catalog_price_type(&config, &client, &mut response).await;
        let check = response.checks.last().unwrap();
        assert!(check.ok, "{}", check.mensaje);
        assert_eq!(check.cantidad, Some(2), "{}", check.mensaje);
        /* El aviso de [200109] sigue visible: no se oculta el defecto del
         * catalogo web, solo se deja de bloquear por el. */
        assert!(
            check.mensaje.contains("[200109]") && check.mensaje.contains("no bloquea"),
            "{}",
            check.mensaje
        );
    }

    #[tokio::test]
    async fn el_200109_sigue_en_rojo_si_el_perfil_no_tiene_precios() {
        let server = MockServer::start().await;
        login_en(&server).await;
        montar_export_200109_y_perfil(
            &server,
            json!([{"ArtCode": 1001, "ArtDescription": "CAFE", "Price": 0.0}]),
        )
        .await;
        let mut config = config_de_prueba();
        config.bdp_base_url = server.uri();
        let client = BdpWeblinkClient::new(&config);

        let mut response = BdpSyncDryRunResponse::new(true);
        check_catalog_price_type(&config, &client, &mut response).await;
        let check = response.checks.last().unwrap();
        assert!(!check.ok);
        assert!(check.mensaje.contains("sin precios"), "{}", check.mensaje);
    }
}
