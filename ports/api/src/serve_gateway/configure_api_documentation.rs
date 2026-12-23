use crate::openapi::ApiDoc;

use actix_web::web;
use serde_json::Value;
use utoipa::OpenApi;
use utoipa_redoc::{Redoc, Servable};
use utoipa_swagger_ui::{oauth, Config, SwaggerUi};

/// Mount the gateway's own API documentation (Redoc, then Swagger UI)
pub(super) fn configure_api_documentation(
    config: &mut web::ServiceConfig,
    redoc_config: Value,
) {
    config
        .service(Redoc::with_url_and_config(
            "/doc/redoc",
            ApiDoc::openapi(),
            move || redoc_config,
        ))
        .service(
            SwaggerUi::new("/doc/swagger/{_:.*}")
                .url("/doc/openapi.json", ApiDoc::openapi())
                .oauth(
                    oauth::Config::new()
                        .client_id("client-id")
                        .scopes(vec![String::from("openid")])
                        .use_pkce_with_authorization_code_grant(true),
                )
                .config(
                    Config::default()
                        .filter(true)
                        .show_extensions(true)
                        .persist_authorization(true)
                        .show_common_extensions(true)
                        .request_snippets_enabled(true),
                ),
        );
}
