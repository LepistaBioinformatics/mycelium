use super::inject_signed_profile;

use awc::ClientRequest;
use myc_http_tools::{
    models::ProfileSigningState, responses::GatewayError, Profile,
};
use opentelemetry::{global, KeyValue};

/// Count the request and put the signed profile on the forwarded request.
pub(crate) fn inject_profile_to_forward(
    forwarded_req: ClientRequest,
    profile: &Profile,
    service_name: &str,
    signing: &ProfileSigningState,
) -> Result<ClientRequest, GatewayError> {
    // Get a meter
    let meter = global::meter("router_counter");

    // Create a metric
    let counter = meter.u64_counter("router.requests_count").build();

    counter.add(
        1,
        &[
            KeyValue::new(
                "identifier",
                format!(
                    "profileId:{}",
                    profile.acc_id.to_string().replace("-", "")
                ),
            ),
            KeyValue::new("down_service_name", service_name.to_owned()),
        ],
    );

    let forwarded_req = inject_signed_profile(
        forwarded_req,
        profile.clone(),
        service_name,
        signing,
    )?;

    tracing::debug!(
        stage = "router.profile_injection",
        outcome = "ok",
        "Profile injected into downstream request"
    );

    Ok(forwarded_req)
}
