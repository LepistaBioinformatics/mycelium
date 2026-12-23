use crate::{
    dtos::{MyceliumProfileData, TenantData},
    rest::shared::PaginationParams,
};

use crate::models::active_backend_modules::SqlAppModule;
use crate::{
    affected_profiles::AffectedProfiles, profile_cache::ProfileCacheEviction,
};
use actix_web::{
    delete, get, http::header::IF_MATCH, patch, post, web, HttpRequest,
    HttpResponse, Responder,
};
use myc_core::{
    domain::dtos::{
        email::Email,
        guest_flags_change_request::{
            GuestFlagsChangeRequest, RequestedGuestFlags,
        },
        guest_user::GuestUser,
        guest_user_on_account_with_flags_etag::GuestUserOnAccountWithFlagsEtag,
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

    /// The `flagsEtag` read with the guest. The change applies only while
    /// the guest's current lists still have it; otherwise it is refused with
    /// `MYC00049` (412) and nothing is written. Optional, with either form.
    /// Takes precedence over the `If-Match` header.
    if_match: Option<String>,
}

impl UpdateFlagsFromSubscriptionAccountBody {
    /// The replacing and partial lists, as sent, with the `ifMatch`
    /// precondition of the body or, without it, of the `If-Match` header
    fn flags_change_request(
        &self,
        if_match_header: Option<&str>,
    ) -> GuestFlagsChangeRequest {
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
            if_match: self
                .if_match
                .to_owned()
                .or_else(|| if_match_of_header(if_match_header?)),
        }
    }
}

/// The tag of an `If-Match` header value
///
/// Surrounding double quotes are dropped, so `"abc"` and `abc` name the same
/// tag. `*` asks for no tag in particular and sets no precondition. Any other
/// value, a weak `W/"..."` tag or a list included, is compared as sent.
fn if_match_of_header(value: &str) -> Option<String> {
    let value = value.trim();

    if value == "*" {
        return None;
    }

    let unquoted = value
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(value);

    Some(unquoted.to_string())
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

    let affected = AffectedProfiles::of_guest(body.email.to_owned());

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
/// `ifMatch` (body) or the `If-Match` header (used only when the body has no
/// `ifMatch`; quotes are dropped and `*` sets no precondition) carries the
/// `flagsEtag` the caller read. The change applies only while the guest's
/// current lists still have it, compared under the same row lock as the
/// write; otherwise `MYC00049` (412) refuses it and nothing is written.
/// Without either, there is no precondition.
///
/// The response is the guest with its flag lists after the change, also
/// when the change was a no-op, and `flagsEtag`, the tag of those lists.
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
            status = 412,
            description = "MYC00049: ifMatch differs from the current \
                flagsEtag; nothing was written.",
            body = HttpJsonResponse,
        ),
        (
            status = 202,
            description = "The guest with its flag lists after the change, \
                also when the change was a no-op, and flagsEtag.",
            body = GuestUserOnAccountWithFlagsEtag,
        ),
    ),
)]
#[patch("/accounts/{account_id}/roles/{role_id}")]
pub async fn update_flags_from_subscription_account_url(
    req: HttpRequest,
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

    // Read lossily, so a non-ASCII value fails the comparison instead of
    // dropping the precondition
    let if_match_header = req
        .headers()
        .get(IF_MATCH)
        .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
    let flags_change_request =
        body.flags_change_request(if_match_header.as_deref());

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
        Box::new(&*sql_app_module.resolve_ref()),
        Box::new(&*sql_app_module.resolve_ref()),
    )
    .await
    {
        Ok(update) => {
            if update.changed {
                let affected = AffectedProfiles::of_guest_flags(
                    update.guest_email.clone(),
                );
                affected.evict(&eviction).await;
                affected
                    .queue_federated_revocation(sql_app_module.get_ref())
                    .await;
            }
            HttpResponse::Accepted()
                .json(GuestUserOnAccountWithFlagsEtag::from(update.guest))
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

    let affected = AffectedProfiles::of_guest(query.email.to_owned());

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

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn body_of(
        value: serde_json::Value,
    ) -> UpdateFlagsFromSubscriptionAccountBody {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_body_if_match_is_the_precondition() {
        let body = body_of(serde_json::json!({ "ifMatch": "etag-01" }));

        assert_eq!(
            body.flags_change_request(None).if_match,
            Some("etag-01".to_string())
        );
    }

    #[test]
    fn the_body_if_match_wins_over_the_header() {
        let body = body_of(serde_json::json!({ "ifMatch": "etag-01" }));

        assert_eq!(
            body.flags_change_request(Some("\"etag-02\"")).if_match,
            Some("etag-01".to_string())
        );
    }

    #[test]
    fn the_header_is_used_without_the_body_field_and_unquoted() {
        let body = body_of(serde_json::json!({}));

        assert_eq!(
            body.flags_change_request(Some("\"etag-02\"")).if_match,
            Some("etag-02".to_string())
        );
        assert_eq!(
            body.flags_change_request(Some("etag-03")).if_match,
            Some("etag-03".to_string())
        );
    }

    #[test]
    fn a_wildcard_header_sets_no_precondition() {
        let body = body_of(serde_json::json!({}));

        assert!(body.flags_change_request(Some("*")).if_match.is_none());
        assert!(body.flags_change_request(None).if_match.is_none());
    }

    #[test]
    fn a_weak_header_tag_is_compared_as_sent() {
        let body = body_of(serde_json::json!({}));

        assert_eq!(
            body.flags_change_request(Some("W/\"etag-04\"")).if_match,
            Some("W/\"etag-04\"".to_string())
        );
    }
}
