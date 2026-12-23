use crate::{
    dtos::{MyceliumProfileData, TenantData},
    rest::shared::PaginationParams,
};

use crate::models::active_backend_modules::SqlAppModule;
use crate::{
    affected_profiles::AffectedProfiles, profile_cache::ProfileCacheEviction,
};
use actix_web::{delete, get, patch, post, web, HttpResponse, Responder};
use myc_core::{
    domain::dtos::{
        email::Email,
        guest_flags_change_request::{
            GuestFlagsChangeRequest, RequestedGuestFlags,
        },
        guest_user::GuestUser,
        guest_user_on_account::GuestUserOnAccount,
        profile::LicensedResources,
        security_group::PermissionedRole,
    },
    models::AccountLifeCycle,
    use_cases::role_scoped::subscriptions_manager::guest::{
        guest_user_to_subscription_account, list_guest_on_subscription_account,
        list_licensed_accounts_of_email,
        revoke_user_guest_to_subscription_account,
        update_flags_from_subscription_account,
    },
};
use myc_http_tools::{
    utils::HttpJsonResponse,
    wrappers::default_response_to_http_response::{
        delete_response_kind, fetch_many_response_kind,
        get_or_create_response_kind, handle_mapped_error,
    },
};
use mycelium_base::dtos::PaginatedRecord;
use serde::Deserialize;
use shaku::HasComponent;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

// ? ---------------------------------------------------------------------------
// ? Configure application
// ? ---------------------------------------------------------------------------

pub fn configure(config: &mut web::ServiceConfig) {
    config
        .service(list_licensed_accounts_of_email_url)
        .service(guest_user_url)
        .service(update_flags_from_subscription_account_url)
        .service(uninvite_guest_url)
        .service(list_guest_on_subscription_account_url);
}

// ? ---------------------------------------------------------------------------
// ? Define API structs
// ? ---------------------------------------------------------------------------

#[derive(Deserialize, ToSchema, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct GuestUserBody {
    email: String,
}

#[derive(Deserialize, ToSchema, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFlagsFromSubscriptionAccountBody {
    /// The email of the guest to update. Required when several guests share
    /// the role on the account.
    email: Option<String>,

    /// Permit flags replacing the current ones. Cannot be combined with the
    /// partial lists.
    permit_flags: Option<Vec<String>>,

    /// Deny flags replacing the current ones. Cannot be combined with the
    /// partial lists.
    deny_flags: Option<Vec<String>>,

    /// Permit flags to add to the current ones.
    #[schema(max_items = 256)]
    add_permit_flags: Option<Vec<String>>,

    /// Permit flags to remove from the current ones. Absent flags are
    /// ignored.
    #[schema(max_items = 256)]
    remove_permit_flags: Option<Vec<String>>,

    /// Deny flags to add to the current ones.
    #[schema(max_items = 256)]
    add_deny_flags: Option<Vec<String>>,

    /// Deny flags to remove from the current ones. Absent flags are ignored.
    #[schema(max_items = 256)]
    remove_deny_flags: Option<Vec<String>>,
}

impl UpdateFlagsFromSubscriptionAccountBody {
    /// The replacing and partial lists, as sent
    fn flags_change_request(&self) -> GuestFlagsChangeRequest {
        GuestFlagsChangeRequest {
            replace: RequestedGuestFlags {
                permit: self.permit_flags.to_owned(),
                deny: self.deny_flags.to_owned(),
            },
            add: RequestedGuestFlags {
                permit: self.add_permit_flags.to_owned(),
                deny: self.add_deny_flags.to_owned(),
            },
            remove: RequestedGuestFlags {
                permit: self.remove_permit_flags.to_owned(),
                deny: self.remove_deny_flags.to_owned(),
            },
        }
    }
}

#[derive(Deserialize, ToSchema, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListLicensedAccountsOfEmailParams {
    /// The email which the guest user is connected to
    email: String,

    /// The roles which the guest user was invited to
    roles: Option<Vec<PermissionedRole>>,

    /// The guest user was verified
    was_verified: Option<bool>,
}

// ? ---------------------------------------------------------------------------
// ? Define API paths
//
// Guest
//
// ? ---------------------------------------------------------------------------

/// List subscription accounts which email was guest
#[utoipa::path(
    get,
    operation_id = "list_licensed_accounts_of_email",
    params(
        (
            "x-mycelium-tenant-id" = Uuid,
            Header,
            description = "The tenant unique id."
        ),
        ListLicensedAccountsOfEmailParams,
    ),
    responses(
        (
            status = 500,
            description = "Unknown internal server error.",
            body = HttpJsonResponse,
        ),
        (
            status = 204,
            description = "Not found.",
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
            description = "Fetching success.",
            body = [LicensedResources],
        ),
    ),
)]
#[get("")]
pub async fn list_licensed_accounts_of_email_url(
    tenant: TenantData,
    query: web::Query<ListLicensedAccountsOfEmailParams>,
    profile: MyceliumProfileData,
    app_module: web::Data<SqlAppModule>,
) -> impl Responder {
    let email = match Email::from_string(query.email.to_owned()) {
        Err(err) => {
            return HttpResponse::BadRequest().json(
                HttpJsonResponse::new_message(format!("Invalid email: {err}")),
            )
        }
        Ok(res) => res,
    };

    match list_licensed_accounts_of_email(
        profile.to_profile(),
        tenant.tenant_id().to_owned(),
        email.to_owned(),
        query.roles.to_owned(),
        query.was_verified.to_owned(),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(res) => fetch_many_response_kind(res),
        Err(err) => handle_mapped_error(err),
    }
}

/// Guest a user to work on account.
///
/// This action gives the ability of the target account (specified through
/// the `account` argument) to perform actions specified in the `role`
/// path argument.
#[utoipa::path(
    post,
    operation_id = "guest_user",
    params(
        (
            "x-mycelium-tenant-id" = Uuid,
            Header,
            description = "The tenant unique id."
        ),
        ("account_id" = Uuid, Path, description = "The account primary key."),
        ("role_id" = Uuid, Path, description = "The guest-role unique id."),
    ),
    request_body = GuestUserBody,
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
            status = 400,
            description = "Bad request.",
            body = HttpJsonResponse,
        ),
        (
            status = 201,
            description = "Guesting done.",
            body = GuestUser,
        ),
        (
            status = 200,
            description = "Guest already exist.",
            body = GuestUser,
        ),
    ),
)]
#[post("/accounts/{account_id}/roles/{role_id}")]
pub async fn guest_user_url(
    tenant: TenantData,
    path: web::Path<(Uuid, Uuid)>,
    body: web::Json<GuestUserBody>,
    profile: MyceliumProfileData,
    life_cycle_settings: web::Data<AccountLifeCycle>,
    sql_app_module: web::Data<SqlAppModule>,
    eviction: web::Data<ProfileCacheEviction>,
) -> impl Responder {
    let (account_id, role_id) = path.to_owned();

    let email = match Email::from_string(body.email.to_owned()) {
        Err(err) => {
            return HttpResponse::BadRequest()
                .json(HttpJsonResponse::new_message(err.to_string()))
        }
        Ok(res) => res,
    };

    let affected = AffectedProfiles::of_email(body.email.to_owned());

    match guest_user_to_subscription_account(
        profile.to_profile(),
        tenant.tenant_id().to_owned(),
        email,
        role_id,
        account_id,
        life_cycle_settings.get_ref().to_owned(),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(res) => {
            affected.evict(&eviction).await;
            get_or_create_response_kind(res)
        }
        Err(err) => handle_mapped_error(err),
    }
}

/// Update the permit and deny flags of a guest on a subscription account.
///
/// The body takes one of two forms, which cannot be mixed:
///
/// - Replace: `permitFlags` and `denyFlags` replace the current lists. An
///   omitted list is replaced by an empty one.
/// - Partial: `addPermitFlags`, `removePermitFlags`, `addDenyFlags` and
///   `removeDenyFlags` are merged into the current lists. Removing a flag
///   the guest does not have is ignored.
///
/// `MYC00048` (400) refuses mixing the two forms, a list with more than 256
/// items, a flag both added and removed in the same kind, and a flag to
/// remove that is empty or longer than 256 characters. `MYC00045` (400)
/// refuses added or replacing flags outside the guest flag alphabet.
///
/// The response is the guest with its flag lists after the change, also
/// when the change was a no-op.
#[utoipa::path(
    patch,
    operation_id = "update_flags_from_subscription_account",
    params(
        (
            "x-mycelium-tenant-id" = Uuid,
            Header,
            description = "The tenant unique id."
        ),
        ("account_id" = Uuid, Path, description = "The account primary key."),
        ("role_id" = Uuid, Path, description = "The guest-role unique id."),
    ),
    request_body = UpdateFlagsFromSubscriptionAccountBody,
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
            status = 400,
            description = "Bad request.",
            body = HttpJsonResponse,
        ),
        (
            status = 201,
            description = "Flags updated.",
            body = GuestUserOnAccount,
        ),
        (
            status = 200,
            description = "Flags already updated.",
            body = GuestUserOnAccount,
        ),
    ),
)]
#[patch("/accounts/{account_id}/roles/{role_id}")]
pub async fn update_flags_from_subscription_account_url(
    tenant: TenantData,
    path: web::Path<(Uuid, Uuid)>,
    body: web::Json<UpdateFlagsFromSubscriptionAccountBody>,
    profile: MyceliumProfileData,
    sql_app_module: web::Data<SqlAppModule>,
    eviction: web::Data<ProfileCacheEviction>,
) -> impl Responder {
    let (account_id, role_id) = path.to_owned();

    let guest_email = match body.email.to_owned().map(Email::from_string) {
        Some(Err(err)) => {
            return HttpResponse::BadRequest()
                .json(HttpJsonResponse::new_message(err.to_string()))
        }
        Some(Ok(email)) => Some(email),
        None => None,
    };

    let flags_change_request = body.flags_change_request();

    let revocation =
        AffectedProfiles::of_account(sql_app_module.get_ref(), account_id)
            .await;

    match update_flags_from_subscription_account(
        profile.to_profile(),
        tenant.tenant_id().to_owned(),
        role_id,
        account_id,
        guest_email,
        flags_change_request,
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(update) => {
            if update.changed {
                AffectedProfiles::of_flags_update(
                    sql_app_module.get_ref(),
                    body.email.to_owned(),
                    role_id,
                )
                .await
                .evict(&eviction)
                .await;
                revocation
                    .queue_federated_revocation(sql_app_module.get_ref())
                    .await;
            }
            HttpResponse::Accepted().json(update.guest)
        }
        Err(err) => handle_mapped_error(err),
    }
}

/// Uninvite user to perform a role to account
#[utoipa::path(
    delete,
    operation_id = "uninvite_guest",
    params(
        (
            "x-mycelium-tenant-id" = Uuid,
            Header,
            description = "The tenant unique id."
        ),
        ("account_id" = Uuid, Path, description = "The account primary key."),
        ("role_id" = Uuid, Path, description = "The guest-role unique id."),
        GuestUserBody,
    ),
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
            status = 400,
            description = "Guest User not uninvited.",
            body = HttpJsonResponse,
        ),
        (
            status = 204,
            description = "Guest User uninvited.",
        ),
    ),
)]
#[delete("/accounts/{account_id}/roles/{role_id}")]
pub async fn uninvite_guest_url(
    tenant: TenantData,
    path: web::Path<(Uuid, Uuid)>,
    query: web::Query<GuestUserBody>,
    profile: MyceliumProfileData,
    app_module: web::Data<SqlAppModule>,
    eviction: web::Data<ProfileCacheEviction>,
) -> impl Responder {
    let (account_id, role_id) = path.to_owned();

    let affected = AffectedProfiles::of_email(query.email.to_owned());

    match revoke_user_guest_to_subscription_account(
        profile.to_profile(),
        tenant.tenant_id().to_owned(),
        account_id,
        role_id,
        query.email.to_owned(),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(res) => {
            affected.evict(&eviction).await;
            affected
                .queue_federated_revocation(app_module.get_ref())
                .await;
            delete_response_kind(res)
        }
        Err(err) => handle_mapped_error(err),
    }
}

/// List guest accounts related to a subscription account
///
/// This action fetches all non-subscription accounts related to the
/// informed subscription account.
#[utoipa::path(
    get,
    operation_id = "list_guest_on_subscription_account",
    params(
        (
            "x-mycelium-tenant-id" = Uuid,
            Header,
            description = "The tenant unique id."
        ),
        ("account_id" = Uuid, Path, description = "The account primary key."),
    ),
    responses(
        (
            status = 500,
            description = "Unknown internal server error.",
            body = HttpJsonResponse,
        ),
        (
            status = 204,
            description = "Not found.",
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
            description = "Fetching success.",
            body = PaginatedRecord<GuestUser>,
        ),
    ),
)]
#[get("/accounts/{account_id}")]
pub async fn list_guest_on_subscription_account_url(
    tenant: TenantData,
    path: web::Path<Uuid>,
    page: web::Query<PaginationParams>,
    profile: MyceliumProfileData,
    app_module: web::Data<SqlAppModule>,
) -> impl Responder {
    match list_guest_on_subscription_account(
        profile.to_profile(),
        tenant.tenant_id().to_owned(),
        path.to_owned(),
        page.page_size.to_owned(),
        page.skip.to_owned(),
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(res) => fetch_many_response_kind(res),
        Err(err) => handle_mapped_error(err),
    }
}
