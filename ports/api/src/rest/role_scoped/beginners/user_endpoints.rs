use crate::middleware::{
    check_credentials_with_multi_identity_provider, parse_issuer_from_request,
};

use crate::models::active_backend_modules::SqlAppModule;
use actix_web::{get, post, web, HttpRequest, HttpResponse, Responder};
use myc_core::{
    domain::dtos::user::User,
    models::{AccountLifeCycle, TotpPolicyConfig},
    use_cases::role_scoped::beginner::user::{
        check_token_and_activate_user, create_default_user, totp_disable,
        totp_finish_activation, totp_start_activation,
    },
};
use myc_http_tools::{
    responses::GatewayError, utils::HttpJsonResponse,
    wrappers::default_response_to_http_response::handle_mapped_error, Email,
};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use shaku::HasComponent;
use tracing::warn;
use utoipa::{IntoParams, ToResponse, ToSchema};

// ? ---------------------------------------------------------------------------
// ? Configure application
// ? ---------------------------------------------------------------------------

pub fn configure(config: &mut web::ServiceConfig) {
    config
        .service(check_email_registration_status_url)
        .service(create_default_user_url)
        .service(check_user_token_url)
        .service(totp_start_activation_url)
        .service(totp_finish_activation_url)
        .service(totp_disable_url);
}

// ? ---------------------------------------------------------------------------
// ? Define API structs
// ? ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ToResponse, ToSchema)]
#[response(description = "Email status")]
#[serde(rename_all = "camelCase")]
pub struct CheckEmailStatusResponse {
    email: String,
    status: String,
    provider: Option<String>,
    has_account: bool,
}

#[derive(Deserialize, ToSchema, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct TotpActivationStartedParams {
    qr_code: Option<bool>,
}

#[derive(Serialize, ToResponse, ToSchema)]
#[response(description = "TOTP activation started")]
#[serde(rename_all = "camelCase")]
pub struct TotpActivationStartedResponse {
    totp_url: Option<String>,
}

#[derive(Serialize, ToResponse, ToSchema)]
#[response(description = "TOTP activation finished")]
#[serde(rename_all = "camelCase")]
pub struct TotpActivationFinishedResponse {
    finished: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TotpUpdatingValidationBody {
    token: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateDefaultUserBody {
    email: String,
    first_name: Option<String>,
    last_name: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CheckTokenBody {
    token: String,
    email: String,
}

// ? ---------------------------------------------------------------------------
// ? Define API paths
//
// User
//
// ? ---------------------------------------------------------------------------

/// DEPRECATED: Check email status
///
/// This endpoint is deprecated. Please use the /status endpoint instead.
///
///
#[utoipa::path(
    get,
    operation_id = "check_email_registration_status",
    responses(
        (
            status = 410,
            description = "This endpoint is deprecated. Please use the /status endpoint instead.",
            body = HttpJsonResponse,
        ),
    ),
    security(()),
)]
#[get("/status")]
pub async fn check_email_registration_status_url() -> impl Responder {
    HttpResponse::Gone().json(HttpJsonResponse::new_message(
        "This endpoint is deprecated. Please use the /status endpoint instead.",
    ))
}

/// Register user
///
/// This route should be used to register a new user with an external
/// identity provider. The Bearer token is required: the user will be
/// registered with the provider informed in the token. Local users are
/// created by the hosted login.
///
#[utoipa::path(
    post,
    operation_id = "create_default_user",
    params(
        (
            "Authorization" = String,
            Header,
            description = "A Bearer token issued by an external identity \
            provider. The user will be registered with the provider informed \
            in the token.",
        )
    ),
    request_body = CreateDefaultUserBody,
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
            status = 201,
            description = "User successfully created.",
            body = User,
        ),
    ),
    security(()),
)]
#[post("")]
pub async fn create_default_user_url(
    req: HttpRequest,
    body: web::Json<CreateDefaultUserBody>,
    sql_app_module: web::Data<SqlAppModule>,
) -> impl Responder {
    let provider = match parse_issuer_from_request(req.clone()).await {
        Err(err) => match err {
            GatewayError::Unauthorized(_) => None,
            _ => {
                warn!("Invalid issuer: {err}");

                return HttpResponse::BadRequest().json(
                    HttpJsonResponse::new_message(
                        "Invalid issuer.".to_string(),
                    ),
                );
            }
        },
        Ok((issuer, _)) => Some(issuer),
    };

    match create_default_user(
        body.email.to_owned(),
        body.first_name.to_owned(),
        body.last_name.to_owned(),
        provider,
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(_) => HttpResponse::Created()
            .json(json!({"message": "User created successfully"})),
        Err(err) => handle_mapped_error(err),
    }
}

/// Check token and activate user
///
/// This route should be used to check the token and activate the user.
///
#[utoipa::path(
    post,
    operation_id = "check_user_token",
    request_body = CheckTokenBody,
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
            status = 200,
            description = "Activation token is valid.",
            body = bool,
        ),
    ),
    security(()),
)]
#[post("/validate-activation-token")]
pub async fn check_user_token_url(
    body: web::Json<CheckTokenBody>,
    app_module: web::Data<SqlAppModule>,
) -> impl Responder {
    let email = match Email::from_string(body.email.to_owned()) {
        Err(err) => {
            warn!("Invalid email: {}", err);
            return HttpResponse::BadRequest().json(
                HttpJsonResponse::new_message(
                    "Invalid email address.".to_string(),
                ),
            );
        }
        Ok(email) => email,
    };

    match check_token_and_activate_user(
        body.token.to_owned(),
        email,
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(_) => HttpResponse::Ok().finish(),
        Err(err) => handle_mapped_error(err),
    }
}

/// Enable TOTP
///
/// This route should be used to enable the TOTP app. Before enabling the TOTP
/// the user must be authenticated.
///
#[utoipa::path(
    post,
    operation_id = "totp_start_activation",
    params(TotpActivationStartedParams),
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
            status = 200,
            description = "Totp Activation Started.",
            body = TotpActivationStartedResponse,
        ),
        (
            status = 200,
            description = "Totp Activation Started.",
            body = String,
        ),
    ),
)]
#[post("/totp/enable")]
pub async fn totp_start_activation_url(
    req: HttpRequest,
    query: web::Query<TotpActivationStartedParams>,
    life_cycle_settings: web::Data<AccountLifeCycle>,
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

    let as_qr_code = query.qr_code.to_owned().unwrap_or(false);

    match totp_start_activation(
        email,
        query.qr_code,
        life_cycle_settings.get_ref().to_owned(),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok((totp_url, qr_code)) => {
            if as_qr_code && qr_code.is_some() {
                return HttpResponse::build(StatusCode::OK)
                    .content_type("image/jpeg")
                    .body(qr_code.unwrap());
            };

            HttpResponse::Ok().json(TotpActivationStartedResponse { totp_url })
        }
        Err(err) => handle_mapped_error(err),
    }
}

/// Validate TOTP app
///
/// This route should be used to validate the TOTP app after enabling it.
///
#[utoipa::path(
    post,
    operation_id = "totp_finish_activation",
    request_body = TotpUpdatingValidationBody,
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
            status = 200,
            description = "Totp Activation Finished.",
            body = TotpActivationFinishedResponse,
        ),
    ),
)]
#[post("/totp/validate-app")]
pub async fn totp_finish_activation_url(
    req: HttpRequest,
    body: web::Json<TotpUpdatingValidationBody>,
    life_cycle_settings: web::Data<AccountLifeCycle>,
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

    match totp_finish_activation(
        email,
        body.token.to_owned(),
        life_cycle_settings.get_ref().to_owned(),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(_) => HttpResponse::Ok()
            .json(TotpActivationFinishedResponse { finished: true }),
        Err(err) => handle_mapped_error(err),
    }
}

/// Disable TOTP
///
/// This route should be used to disable the TOTP app.
///
#[utoipa::path(
    post,
    operation_id = "totp_disable",
    request_body = TotpUpdatingValidationBody,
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
            description = "Totp disabled.",
        ),
    ),
)]
#[post("/totp/disable")]
pub async fn totp_disable_url(
    req: HttpRequest,
    body: web::Json<TotpUpdatingValidationBody>,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    totp_policy: web::Data<TotpPolicyConfig>,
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

    match totp_disable(
        email,
        body.token.to_owned(),
        life_cycle_settings.get_ref().to_owned(),
        totp_policy.get_ref(),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(_) => HttpResponse::NoContent().finish(),
        Err(err) => handle_mapped_error(err),
    }
}
