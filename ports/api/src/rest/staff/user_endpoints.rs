use crate::dtos::MyceliumProfileData;

use crate::models::active_backend_modules::SqlAppModule;
use actix_web::{post, web, HttpResponse, Responder};
use myc_core::{
    domain::dtos::email::Email, models::AccountLifeCycle,
    use_cases::super_users::staff::user::reset_user_totp,
};
use myc_http_tools::{
    utils::HttpJsonResponse,
    wrappers::default_response_to_http_response::handle_mapped_error,
};
use serde::Deserialize;
use shaku::HasComponent;
use utoipa::ToSchema;

// ? ---------------------------------------------------------------------------
// ? Configure application
// ? ---------------------------------------------------------------------------

pub fn configure(config: &mut web::ServiceConfig) {
    config.service(web::scope("/users").service(reset_user_totp_url));
}

// ? ---------------------------------------------------------------------------
// ? Define API structs
// ? ---------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResetUserTotpBody {
    /// Email of the user whose TOTP is reset
    email: String,
}

// ? ---------------------------------------------------------------------------
// ? Define API paths
//
// User
//
// ? ---------------------------------------------------------------------------

/// Reset a user's TOTP
///
/// Disable the TOTP of another user so they enroll again on their next
/// login. Audited and notified to the user by email. Staff cannot reset
/// their own TOTP.
#[utoipa::path(
    post,
    operation_id = "reset_user_totp",
    request_body = ResetUserTotpBody,
    responses(
        (
            status = 500,
            description = "Unknown internal server error.",
            body = HttpJsonResponse,
        ),
        (
            status = 403,
            description = "Forbidden: caller is not staff (MYC00019).",
            body = HttpJsonResponse,
        ),
        (
            status = 401,
            description = "Unauthorized.",
            body = HttpJsonResponse,
        ),
        (
            status = 400,
            description = "Invalid email, unknown user (MYC00009) or own \
            TOTP (MYC00018).",
            body = HttpJsonResponse,
        ),
        (
            status = 204,
            description = "TOTP reset.",
        ),
    ),
)]
#[post("/reset-totp")]
pub async fn reset_user_totp_url(
    body: web::Json<ResetUserTotpBody>,
    profile: MyceliumProfileData,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    app_module: web::Data<SqlAppModule>,
) -> impl Responder {
    let email = match Email::from_string(body.email.to_owned()) {
        Ok(email) => email,
        Err(err) => {
            return HttpResponse::BadRequest()
                .json(HttpJsonResponse::new_message(err.to_string()))
        }
    };

    match reset_user_totp(
        profile.to_profile(),
        email,
        life_cycle_settings.get_ref().to_owned(),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(_) => HttpResponse::NoContent().finish(),
        Err(err) => handle_mapped_error(err),
    }
}
