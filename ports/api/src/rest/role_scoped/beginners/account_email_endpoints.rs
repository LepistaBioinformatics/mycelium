use crate::{
    affected_profiles::AffectedProfiles,
    dtos::MyceliumProfileData,
    middleware::{require_interactive_account_owner, InteractiveOwnerRefusal},
    models::active_backend_modules::SqlAppModule,
    profile_cache::ProfileCacheEviction,
};

use actix_web::{
    delete, get, patch, post, web, HttpRequest, HttpResponse, Responder,
};
use myc_core::{
    domain::dtos::{account_email_entry::AccountEmailEntry, email::Email},
    models::AccountLifeCycle,
    use_cases::role_scoped::beginner::account_email::{
        confirm_account_email_addition, list_account_emails,
        make_account_email_principal, remove_account_email,
        request_account_email_addition,
    },
};
use myc_http_tools::{
    utils::HttpJsonResponse,
    wrappers::default_response_to_http_response::handle_mapped_error,
};
use serde::Deserialize;
use shaku::HasComponent;
use utoipa::ToSchema;
use uuid::Uuid;

// ? ---------------------------------------------------------------------------
// ? Configure application
// ? ---------------------------------------------------------------------------

pub fn configure(config: &mut web::ServiceConfig) {
    config
        .service(request_account_email_addition_url)
        .service(confirm_account_email_addition_url)
        .service(list_account_emails_url)
        .service(remove_account_email_url)
        .service(make_account_email_principal_url);
}

// ? ---------------------------------------------------------------------------
// ? Define API structs
// ? ---------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RequestAccountEmailAdditionBody {
    /// The address to add to the caller's account
    email: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmAccountEmailAdditionBody {
    /// The address the code was sent to
    email: String,

    /// The 8-digit code received by email
    code: String,
}

fn refused(refusal: InteractiveOwnerRefusal) -> HttpResponse {
    HttpResponse::Forbidden()
        .json(HttpJsonResponse::new_message(refusal.message()))
}

// ? ---------------------------------------------------------------------------
// ? Define API paths
// ? ---------------------------------------------------------------------------

/// Request an Address Addition
///
/// Sends an 8-digit code to the address. The answer is the same whether or
/// not the address belongs to another account.
///
#[utoipa::path(
    post,
    operation_id = "request_account_email_addition",
    request_body = RequestAccountEmailAdditionBody,
    responses(
        (status = 500, description = "Unknown internal server error.", body = HttpJsonResponse),
        (status = 429, description = "Too many codes requested (MYC00059).", body = HttpJsonResponse),
        (status = 409, description = "Address already on the account (MYC00053) or account full (MYC00054).", body = HttpJsonResponse),
        (status = 403, description = "Interactive sign-in by an address of the account required; connection strings are refused.", body = HttpJsonResponse),
        (status = 401, description = "Unauthorized.", body = HttpJsonResponse),
        (status = 400, description = "Invalid address.", body = HttpJsonResponse),
        (status = 202, description = "Code requested."),
    ),
)]
#[post("/emails")]
pub async fn request_account_email_addition_url(
    req: HttpRequest,
    body: web::Json<RequestAccountEmailAdditionBody>,
    profile: MyceliumProfileData,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    app_module: web::Data<SqlAppModule>,
) -> impl Responder {
    if let Err(refusal) =
        require_interactive_account_owner(&req, &profile.owners).await
    {
        return refused(refusal);
    }

    let email = match Email::from_string(body.email.to_owned()) {
        Ok(email) => email,
        Err(err) => {
            return HttpResponse::BadRequest()
                .json(HttpJsonResponse::new_message(err.to_string()))
        }
    };

    match request_account_email_addition(
        profile.to_profile(),
        email,
        life_cycle_settings.get_ref().to_owned(),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(()) => HttpResponse::Accepted().finish(),
        Err(err) => handle_mapped_error(err),
    }
}

/// Confirm an Address Addition
///
/// Adds the address to the caller's account as a secondary address.
///
#[utoipa::path(
    post,
    operation_id = "confirm_account_email_addition",
    request_body = ConfirmAccountEmailAdditionBody,
    responses(
        (status = 500, description = "Unknown internal server error.", body = HttpJsonResponse),
        (status = 403, description = "Interactive sign-in by an address of the account required; connection strings are refused.", body = HttpJsonResponse),
        (status = 401, description = "Unauthorized.", body = HttpJsonResponse),
        (status = 400, description = "Invalid, expired or spent code, or address unavailable (MYC00055).", body = HttpJsonResponse),
        (status = 201, description = "Address added.", body = AccountEmailEntry),
    ),
)]
#[post("/emails/confirm")]
pub async fn confirm_account_email_addition_url(
    req: HttpRequest,
    body: web::Json<ConfirmAccountEmailAdditionBody>,
    profile: MyceliumProfileData,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    app_module: web::Data<SqlAppModule>,
    eviction: web::Data<ProfileCacheEviction>,
) -> impl Responder {
    if let Err(refusal) =
        require_interactive_account_owner(&req, &profile.owners).await
    {
        return refused(refusal);
    }

    let email = match Email::from_string(body.email.to_owned()) {
        Ok(email) => email,
        Err(err) => {
            return HttpResponse::BadRequest()
                .json(HttpJsonResponse::new_message(err.to_string()))
        }
    };

    let affected = AffectedProfiles::of_account_emails(
        app_module.get_ref(),
        profile.acc_id,
    )
    .await;

    let added = confirm_account_email_addition(
        profile.to_profile(),
        email,
        body.code.to_owned(),
        life_cycle_settings.get_ref().to_owned(),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
    )
    .await;

    match added.and_then(AccountEmailEntry::try_from) {
        Ok(entry) => {
            affected.evict(&eviction).await;
            HttpResponse::Created().json(entry)
        }
        Err(err) => handle_mapped_error(err),
    }
}

/// List My Account Addresses
///
/// Lists the addresses of the caller's account, the principal first.
///
#[utoipa::path(
    get,
    operation_id = "list_account_emails",
    responses(
        (status = 500, description = "Unknown internal server error.", body = HttpJsonResponse),
        (status = 403, description = "Interactive sign-in by an address of the account required; connection strings are refused.", body = HttpJsonResponse),
        (status = 401, description = "Unauthorized.", body = HttpJsonResponse),
        (status = 200, description = "Addresses listed.", body = [AccountEmailEntry]),
    ),
)]
#[get("/emails")]
pub async fn list_account_emails_url(
    req: HttpRequest,
    profile: MyceliumProfileData,
    app_module: web::Data<SqlAppModule>,
) -> impl Responder {
    if let Err(refusal) =
        require_interactive_account_owner(&req, &profile.owners).await
    {
        return refused(refusal);
    }

    let listed = list_account_emails(
        profile.to_profile(),
        Box::new(&*app_module.resolve_ref()),
    )
    .await;

    match listed.and_then(AccountEmailEntry::from_users) {
        Ok(entries) => HttpResponse::Ok().json(entries),
        Err(err) => handle_mapped_error(err),
    }
}

/// Remove an Address
///
/// Removes a secondary address from the caller's account. The principal
/// address, the address of the current session and an address that owns a
/// tenant cannot be removed.
///
#[utoipa::path(
    delete,
    operation_id = "remove_account_email",
    params(
        ("user_id" = Uuid, Path, description = "The user holding the address."),
    ),
    responses(
        (status = 500, description = "Unknown internal server error.", body = HttpJsonResponse),
        (status = 409, description = "Principal address (MYC00056), address of the current session (MYC00057) or tenant owner (MYC00058).", body = HttpJsonResponse),
        (status = 403, description = "Interactive sign-in by an address of the account required; connection strings are refused.", body = HttpJsonResponse),
        (status = 401, description = "Unauthorized.", body = HttpJsonResponse),
        (status = 400, description = "The address is not on the caller's account.", body = HttpJsonResponse),
        (status = 204, description = "Address removed."),
    ),
)]
#[delete("/emails/{user_id}")]
pub async fn remove_account_email_url(
    req: HttpRequest,
    path: web::Path<Uuid>,
    profile: MyceliumProfileData,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    app_module: web::Data<SqlAppModule>,
    eviction: web::Data<ProfileCacheEviction>,
) -> impl Responder {
    let session_email =
        match require_interactive_account_owner(&req, &profile.owners).await {
            Ok(email) => email,
            Err(refusal) => return refused(refusal),
        };

    let affected = AffectedProfiles::of_account_emails(
        app_module.get_ref(),
        profile.acc_id,
    )
    .await;

    match remove_account_email(
        profile.to_profile(),
        session_email,
        path.into_inner(),
        life_cycle_settings.get_ref().to_owned(),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(()) => {
            affected.evict(&eviction).await;
            affected
                .queue_federated_revocation(app_module.get_ref())
                .await;
            HttpResponse::NoContent().finish()
        }
        Err(err) => handle_mapped_error(err),
    }
}

/// Make an Address the Principal
///
/// The address becomes the principal of the caller's account and takes its
/// second factor and known devices; the previous principal becomes a
/// secondary address. Both addresses are notified.
///
#[utoipa::path(
    patch,
    operation_id = "make_account_email_principal",
    params(
        ("user_id" = Uuid, Path, description = "The user holding the address."),
    ),
    responses(
        (status = 500, description = "Unknown internal server error.", body = HttpJsonResponse),
        (status = 403, description = "Interactive sign-in by an address of the account required; connection strings are refused.", body = HttpJsonResponse),
        (status = 401, description = "Unauthorized.", body = HttpJsonResponse),
        (status = 400, description = "The address is not on the caller's account.", body = HttpJsonResponse),
        (status = 204, description = "Principal changed."),
    ),
)]
#[patch("/emails/{user_id}/principal")]
pub async fn make_account_email_principal_url(
    req: HttpRequest,
    path: web::Path<Uuid>,
    profile: MyceliumProfileData,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    app_module: web::Data<SqlAppModule>,
    eviction: web::Data<ProfileCacheEviction>,
) -> impl Responder {
    if let Err(refusal) =
        require_interactive_account_owner(&req, &profile.owners).await
    {
        return refused(refusal);
    }

    let affected = AffectedProfiles::of_account_emails(
        app_module.get_ref(),
        profile.acc_id,
    )
    .await;

    match make_account_email_principal(
        profile.to_profile(),
        path.into_inner(),
        life_cycle_settings.get_ref().to_owned(),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(()) => {
            affected.evict(&eviction).await;
            HttpResponse::NoContent().finish()
        }
        Err(err) => handle_mapped_error(err),
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// *
// * The address rules are covered in the use cases. An in-process call that
// * reaches them needs an authenticated user and the SQL module, which need a
// * live database, so these tests stop at the HTTP contract. The profile
// * extractor runs before the handler body, so the interactive-owner guard
// * is covered by its own tests (`middleware/require_interactive_account_
// * owner.rs`) and end to end by the JSON-RPC dispatcher tests; here only
// * its mapping to 403 is checked.
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        openapi::ApiDoc, rest::role_scoped::beginners::account_endpoints,
    };

    use actix_web::{http::StatusCode, test as actix_test, App};
    use utoipa::OpenApi;

    const USER_ID: &str = "00000000-0000-0000-0000-000000000001";

    /// Mounted as in production: next to the account routes, whose
    /// `/{account_id}` must not catch the address routes
    #[actix_web::test]
    async fn routes_are_mounted_and_fail_without_credentials() {
        let app = actix_test::init_service(
            App::new().service(
                web::scope("/accounts")
                    .configure(configure)
                    .configure(account_endpoints::configure),
            ),
        )
        .await;

        let requests = [
            actix_test::TestRequest::post()
                .uri("/accounts/emails")
                .set_json(
                    serde_json::json!({ "email": "user-02@example.com" }),
                ),
            actix_test::TestRequest::post()
                .uri("/accounts/emails/confirm")
                .set_json(serde_json::json!({
                    "email": "user-02@example.com",
                    "code": "12345678",
                })),
            actix_test::TestRequest::get().uri("/accounts/emails"),
            actix_test::TestRequest::delete()
                .uri(&format!("/accounts/emails/{USER_ID}")),
            actix_test::TestRequest::patch()
                .uri(&format!("/accounts/emails/{USER_ID}/principal")),
        ];

        for request in requests {
            let response =
                actix_test::call_service(&app, request.to_request()).await;

            assert_ne!(response.status(), StatusCode::NOT_FOUND);
            assert_ne!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
            assert!(!response.status().is_success());
        }
    }

    #[actix_web::test]
    async fn every_refusal_of_the_guard_is_forbidden() {
        for refusal in [
            InteractiveOwnerRefusal::ConnectionString,
            InteractiveOwnerRefusal::NoCredential,
            InteractiveOwnerRefusal::NotAnOwner,
        ] {
            let message = refusal.message();
            let response = refused(refusal);

            assert_eq!(response.status(), StatusCode::FORBIDDEN);

            let body = actix_web::body::to_bytes(response.into_body())
                .await
                .unwrap();

            assert!(String::from_utf8_lossy(&body).contains(message));
        }
    }

    #[test]
    fn routes_are_documented_with_their_success_statuses() {
        let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = spec["paths"].as_object().unwrap();

        let operation = |suffix: &str, method: &str| {
            paths
                .iter()
                .find(|(path, _)| path.ends_with(suffix))
                .map(|(_, item)| item[method].clone())
                .unwrap_or_else(|| panic!("{suffix} missing from the spec"))
        };

        let expected = [
            ("/accounts/emails", "post", "202"),
            ("/accounts/emails/confirm", "post", "201"),
            ("/accounts/emails", "get", "200"),
            ("/accounts/emails/{user_id}", "delete", "204"),
            ("/accounts/emails/{user_id}/principal", "patch", "204"),
        ];

        for (suffix, method, status) in expected {
            let operation = operation(suffix, method);

            for status in [status, "403"] {
                assert!(
                    operation["responses"][status].is_object(),
                    "{method} {suffix} {status}"
                );
            }
        }

        assert!(spec["components"]["schemas"]["AccountEmailEntry"].is_object());
    }
}
