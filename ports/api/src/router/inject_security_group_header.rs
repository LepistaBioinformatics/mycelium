use awc::ClientRequest;
use myc_core::domain::dtos::security_group::SecurityGroup;
use myc_http_tools::{
    responses::GatewayError, settings::MYCELIUM_SECURITY_GROUP,
};

/// Tell the service which security group the identity was resolved under.
pub(super) fn inject_security_group_header(
    downstream_request: ClientRequest,
    security_group: &SecurityGroup,
) -> Result<ClientRequest, GatewayError> {
    let serialized = serde_json::to_string(security_group).map_err(|e| {
        tracing::error!("Failed to serialize security group: {e}");

        GatewayError::BadGateway(
            "Failed to build downstream request. Please try again later."
                .to_string(),
        )
    })?;

    Ok(downstream_request.insert_header((MYCELIUM_SECURITY_GROUP, serialized)))
}
