use super::{
    fetch_profile_to_forward, inject_profile_to_forward,
    profile_signing_state_from, require_license_for_roles,
};

use actix_web::HttpRequest;
use awc::ClientRequest;
use myc_core::domain::dtos::security_group::PermissionedRole;
use myc_http_tools::{responses::GatewayError, Profile};
use tracing::Instrument;
use uuid::Uuid;

/// Fetch profile from email and inject on client request
///
/// Try to extract profile from email (these extracted from the bearer token)
/// and, then find the profile from the email and inject profile into the
/// forward request.
///
/// These use-case is usual over middleware or routers parts of the application.
#[tracing::instrument(
    name = "fetch_and_inject_profile_from_token_to_forward", 
    skip_all,
    fields(
        //
        // User information
        //
        myc.router.profile_id = tracing::field::Empty,
        myc.router.is_staff = tracing::field::Empty,
        myc.router.is_manager = tracing::field::Empty,
        myc.router.is_subscription = tracing::field::Empty,
        myc.router.has_tenant_ownership = tracing::field::Empty,
        myc.router.has_licensed_resources = tracing::field::Empty,
    )
)]
pub async fn fetch_and_inject_profile_from_token_to_forward(
    req: HttpRequest,
    forwarded_req: ClientRequest,
    tenant: Option<Uuid>,
    roles: Option<Vec<PermissionedRole>>,
    service_name: String,
) -> Result<(ClientRequest, Profile), GatewayError> {
    let span = tracing::Span::current();

    tracing::debug!(
        stage = "router.profile_injection",
        "Starting profile injection to downstream"
    );

    //
    // Read the signing state before `req` is moved into identity resolution
    //
    let signing = profile_signing_state_from(&req)?;
    let by_roles = roles.is_some();

    let profile = fetch_profile_to_forward(req, tenant, roles)
        .instrument(span.to_owned())
        .await?;

    if by_roles {
        require_license_for_roles(&profile)?;
    }

    let forwarded_req = inject_profile_to_forward(
        forwarded_req,
        &profile,
        &service_name,
        &signing,
    )?;

    Ok((forwarded_req, profile))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::middleware::connection_string_test_fixtures::*;

    async fn forward_with(connection_string: &str) -> Option<GatewayError> {
        let life_cycle = life_cycle();
        let req =
            request_with_connection_string(connection_string, &life_cycle);
        let forwarded_req = awc::Client::default().get("http://localhost/");

        fetch_and_inject_profile_from_token_to_forward(
            req,
            forwarded_req,
            None,
            None,
            "service-01".to_string(),
        )
        .await
        .err()
    }

    #[actix_web::test]
    async fn routed_request_rejects_notification_string() {
        let connection_string =
            notification_connection_string(&life_cycle()).await;

        assert!(matches!(
            forward_with(&connection_string).await,
            Some(GatewayError::Unauthorized(msg)) if msg.contains("MYC00033")
        ));
    }

    #[actix_web::test]
    async fn routed_request_takes_general_string_to_the_database_lookup() {
        let connection_string = general_connection_string(&life_cycle()).await;

        assert!(matches!(
            forward_with(&connection_string).await,
            Some(GatewayError::InternalServerError(_))
        ));
    }
}
