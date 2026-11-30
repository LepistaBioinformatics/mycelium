use crate::{
    middleware::check_credentials_with_multi_identity_provider,
    models::active_backend_modules::SqlAppModule,
};

use actix_web::{get, web, HttpRequest, HttpResponse, Responder};
use myc_core::{
    domain::dtos::login_tracking::LoginActivityEntry,
    use_cases::role_scoped::beginner::login_tracking::list_own_login_events,
};
use myc_http_tools::{
    utils::HttpJsonResponse,
    wrappers::default_response_to_http_response::{
        fetch_many_response_kind, handle_mapped_error,
    },
};
use mycelium_base::dtos::PaginatedRecord;
use serde::Deserialize;
use shaku::HasComponent;
use tracing::warn;
use utoipa::IntoParams;

// ? ---------------------------------------------------------------------------
// ? Configure application
// ? ---------------------------------------------------------------------------

pub fn configure(config: &mut web::ServiceConfig) {
    config.service(list_own_login_events_url);
}

// ? ---------------------------------------------------------------------------
// ? Define API structs
// ? ---------------------------------------------------------------------------

/// The caller's own login events; there is no user parameter
#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct LoginActivityPageParams {
    /// Page number, starting at 1 (default 1)
    page: Option<i32>,

    /// Events per page (default 10, at most 100)
    page_size: Option<i32>,
}

// ? ---------------------------------------------------------------------------
// ? Define API paths
// ? ---------------------------------------------------------------------------

/// List My Login Activity
///
/// Lists the login events of the authenticated user, newest first. Always the
/// caller's own events.
///
#[utoipa::path(
    get,
    operation_id = "list_own_login_events",
    params(LoginActivityPageParams),
    responses(
        (
            status = 500,
            description = "Unknown internal server error.",
            body = HttpJsonResponse,
        ),
        (
            status = 403,
            description = "Forbidden.",
            body = HttpJsonResponse,
        ),
        (
            status = 401,
            description = "Unauthorized.",
            body = HttpJsonResponse,
        ),
        (
            status = 204,
            description = "No login event on this page.",
        ),
        (
            status = 200,
            description = "Login events listed.",
            body = PaginatedRecord<LoginActivityEntry>,
        ),
    ),
)]
#[get("/login-activity")]
pub async fn list_own_login_events_url(
    req: HttpRequest,
    query: web::Query<LoginActivityPageParams>,
    sql_app_module: web::Data<SqlAppModule>,
) -> impl Responder {
    let (email, _) =
        match check_credentials_with_multi_identity_provider(req).await {
            Err(err) => {
                warn!("err: {:?}", err);
                return HttpResponse::InternalServerError()
                    .json(HttpJsonResponse::new_message(err));
            }
            Ok(res) => res,
        };

    match list_own_login_events(
        email,
        query.page,
        query.page_size,
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(res) => fetch_many_response_kind(res),
        Err(err) => handle_mapped_error(err),
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// *
// * The listing rules are covered in the use case. An in-process call that
// * reaches it needs an authenticated user and the SQL module, which need a
// * live database, so these tests stop at the HTTP contract.
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openapi::ApiDoc;

    use actix_web::{http::StatusCode, test as actix_test, App};
    use utoipa::OpenApi;

    #[actix_web::test]
    async fn route_is_mounted_and_fails_without_credentials() {
        let app = actix_test::init_service(
            App::new().service(web::scope("/users").configure(configure)),
        )
        .await;

        let request = actix_test::TestRequest::get()
            .uri("/users/login-activity?page=2&pageSize=5")
            .to_request();

        let response = actix_test::call_service(&app, request).await;

        assert_ne!(response.status(), StatusCode::NOT_FOUND);
        assert!(!response.status().is_success());
    }

    #[test]
    fn route_is_documented_without_a_user_parameter() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();

        let operation = spec["paths"]
            .as_object()
            .unwrap()
            .iter()
            .find(|(path, _)| path.ends_with("/users/login-activity"))
            .map(|(_, item)| &item["get"])
            .expect("route missing from the OpenAPI spec");

        let mut names: Vec<&str> = operation["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|param| param["name"].as_str())
            .collect();
        names.sort();

        assert_eq!(names, ["page", "pageSize"]);

        for status in ["200", "204", "401", "403"] {
            assert!(operation["responses"][status].is_object(), "{status}");
        }
    }
}
