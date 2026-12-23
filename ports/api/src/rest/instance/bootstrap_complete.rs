use crate::{
    affected_profiles::AffectedProfiles,
    models::active_backend_modules::SqlAppModule,
    profile_cache::ProfileCacheEviction,
};

use actix_web::{post, web, HttpResponse, Responder};
use myc_core::{
    domain::{
        dtos::email::Email,
        entities::{
            AccountRegistration, InstanceSettingsFetching,
            InstanceSettingsRegistration, TokenInvalidation, UserFetching,
            UserRegistration, UserUpdating,
        },
    },
    models::AccountLifeCycle,
    use_cases::super_users::staff::bootstrap::{
        claim_staff_bootstrap, validate_bootstrap_secret,
        verify_bootstrap_email_code,
    },
};
use myc_http_tools::wrappers::default_response_to_http_response::handle_mapped_error;
use serde::{Deserialize, Serialize};
use shaku::HasComponent;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapCompleteBody {
    secret: String,
    email: String,
    code: String,
}

/// Empty JSON object: the claim page parses the body on success.
#[derive(Serialize, ToSchema)]
pub struct BootstrapCompleteResponse {}

/// Complete the staff bootstrap: verify the emailed code and claim the
/// initial Staff account.
///
/// Public (no auth). Verifies the bootstrap secret and the email ownership
/// code (`verify_bootstrap_email_code`), then -- only on success -- calls
/// `claim_staff_bootstrap` (compare-and-set: only the first claim wins). No session is issued:
/// the operator logs in normally afterwards (hosted login, where the TOTP
/// policy applies).
#[utoipa::path(
    post,
    operation_id = "staff_bootstrap_complete",
    request_body = BootstrapCompleteBody,
    responses(
        (
            status = 200,
            description = "Staff account claimed; no session is issued.",
            body = BootstrapCompleteResponse,
        ),
        (
            status = 401,
            description = "Invalid secret, invalid/expired code, or already claimed.",
        ),
    ),
    security(()),
)]
#[post("/bootstrap/complete")]
pub async fn bootstrap_complete_url(
    body: web::Json<BootstrapCompleteBody>,
    app_module: web::Data<SqlAppModule>,
    core_config: web::Data<AccountLifeCycle>,
    eviction: Option<web::Data<ProfileCacheEviction>>,
) -> impl Responder {
    let email = match Email::from_string(body.email.to_owned()) {
        Ok(email) => email,
        Err(_) => return HttpResponse::Unauthorized().finish(),
    };

    let configured_secret = match &core_config.staff_bootstrap_secret {
        Some(resolver) => resolver.async_get_or_error().await.ok(),
        None => None,
    };

    if let Err(err) = validate_bootstrap_secret(
        &body.secret,
        configured_secret.as_deref(),
        Box::new(&*app_module.resolve_ref() as &dyn InstanceSettingsFetching),
    )
    .await
    {
        return handle_mapped_error(err);
    }

    let ensured = match verify_bootstrap_email_code(
        email,
        body.code.to_owned(),
        Box::new(&*app_module.resolve_ref() as &dyn UserFetching),
        Box::new(&*app_module.resolve_ref() as &dyn UserRegistration),
        Box::new(&*app_module.resolve_ref() as &dyn UserUpdating),
        Box::new(&*app_module.resolve_ref() as &dyn TokenInvalidation),
    )
    .await
    {
        Ok(ensured) => ensured,
        Err(err) => return handle_mapped_error(err),
    };

    // The upgrade is stored even when the claim below fails
    if ensured.upgraded {
        AffectedProfiles::of_principal_upgrade(ensured.user.email.email())
            .evict_if_registered(eviction.as_ref().map(|data| data.get_ref()))
            .await;
    }

    if let Err(err) = claim_staff_bootstrap(
        ensured.user,
        Box::new(&*app_module.resolve_ref() as &dyn AccountRegistration),
        Box::new(
            &*app_module.resolve_ref() as &dyn InstanceSettingsRegistration
        ),
    )
    .await
    {
        return handle_mapped_error(err);
    };

    HttpResponse::Ok().json(BootstrapCompleteResponse {})
}
