use super::{
    fetch_profile_from_request_connection_string,
    fetch_profile_from_request_token,
};
use crate::dtos::MyceliumProfileData;

use actix_web::HttpRequest;
use myc_core::domain::dtos::security_group::PermissionedRole;
use myc_http_tools::{
    responses::GatewayError, settings::DEFAULT_CONNECTION_STRING_KEY, Profile,
};
use tracing::Instrument;
use uuid::Uuid;

/// Resolve the profile of the caller, from a connection string or a token,
/// without injecting anything yet.
///
/// The span fields it records belong to the caller's span.
pub(crate) async fn fetch_profile_to_forward(
    req: HttpRequest,
    tenant: Option<Uuid>,
    roles: Option<Vec<PermissionedRole>>,
) -> Result<Profile, GatewayError> {
    let span = tracing::Span::current();

    let profile = fetch_profile(req, tenant, roles)
        .instrument(span.to_owned())
        .await?
        .to_profile();
    record_profile(&span, &profile);

    Ok(profile)
}

async fn fetch_profile(
    req: HttpRequest,
    tenant: Option<Uuid>,
    roles: Option<Vec<PermissionedRole>>,
) -> Result<MyceliumProfileData, GatewayError> {
    if req.headers().get(DEFAULT_CONNECTION_STRING_KEY).is_some() {
        return fetch_profile_from_request_connection_string(req, None, roles)
            .await;
    }

    fetch_profile_from_request_token(req, tenant, roles).await
}

/// Record who the request is from on the current span.
pub(crate) fn record_profile(span: &tracing::Span, profile: &Profile) {
    span.record("myc.router.profile_id", &Some(profile.acc_id.to_string()))
        .record("myc.router.is_staff", &Some(profile.is_staff))
        .record("myc.router.is_manager", &Some(profile.is_manager))
        .record("myc.router.is_subscription", &Some(profile.is_subscription))
        .record(
            "myc.router.has_tenant_ownership",
            &Some(profile.tenants_ownership.is_some()),
        )
        .record(
            "myc.router.has_licensed_resources",
            &Some(profile.has_effective_licenses()),
        );
}
