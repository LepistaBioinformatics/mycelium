//! Step 7 of a `jsonRpc` route.

use super::{
    build_json_rpc_refusal::refuse_calls,
    call_outcome::CallOutcome,
    json_rpc_error_code::JsonRpcErrorCode,
    record_json_rpc_decision::record_decision,
    resolve_json_rpc_identity::{resolve_json_rpc_identity, ResolvedIdentity},
};
use crate::{
    middleware::{inject_profile_to_forward, profile_signing_state_from},
    router::inject_security_group_header::inject_security_group_header,
};

use actix_web::HttpRequest;
use awc::ClientRequest;
use myc_core::{
    domain::dtos::{
        callback::UserInfo,
        json_rpc::{
            json_rpc_call_decision::JsonRpcCallDecision,
            json_rpc_envelope::JsonRpcEnvelope,
        },
        route::Route,
        security_group::SecurityGroup,
    },
    use_cases::gateway::json_rpc::{
        decide_json_rpc_calls, match_json_rpc_rules, resolve_identity_need,
    },
};
use myc_http_tools::{
    responses::GatewayError, settings::DEFAULT_CONNECTION_STRING_KEY,
};
use mycelium_base::dtos::Parent;

/// Find the rule of each call, resolve the identity once and decide every
/// call. Returns what `check_security_group` returns for other routes.
#[tracing::instrument(
    name = "enforce_json_rpc_policy",
    skip_all,
    fields(
        rpc.system.name = "jsonrpc",
        jsonrpc.protocol.version = "2.0",
        rpc.method = tracing::field::Empty,
        rpc.method_original = tracing::field::Empty,
        jsonrpc.request.id = tracing::field::Empty,
        rpc.status_code = tracing::field::Empty,
        error.type = tracing::field::Empty,
        myc.json_rpc.calls = tracing::field::Empty,
        myc.json_rpc.rule = tracing::field::Empty,
        myc.json_rpc.outcome = tracing::field::Empty,
        myc.router.profile_id = tracing::field::Empty,
        myc.router.is_staff = tracing::field::Empty,
        myc.router.is_manager = tracing::field::Empty,
        myc.router.is_subscription = tracing::field::Empty,
        myc.router.has_tenant_ownership = tracing::field::Empty,
        myc.router.has_licensed_resources = tracing::field::Empty,
    )
)]
pub(in crate::router) async fn check_json_rpc_access(
    req: HttpRequest,
    downstream_request: ClientRequest,
    route: &Route,
    envelope: &JsonRpcEnvelope,
) -> Result<(ClientRequest, SecurityGroup, Option<UserInfo>), GatewayError> {
    let (Parent::Record(service), Some(policy)) =
        (&route.service, &route.json_rpc)
    else {
        return Err(GatewayError::InternalServerError(
            "JSON-RPC route without service or policy".to_string(),
        ));
    };
    let signing = profile_signing_state_from(&req)?;
    let matched = match_json_rpc_rules(envelope, policy, &route.security_group);
    let has_connection_string =
        req.headers().get(DEFAULT_CONNECTION_STRING_KEY).is_some();
    let need = resolve_identity_need(
        &matched,
        policy,
        &route.security_group,
        has_connection_string,
    );

    let (downstream_request, identity) = resolve_json_rpc_identity(
        &req,
        downstream_request,
        &need,
        &service.name,
    )
    .await
    .inspect_err(|error| {
        let outcome = CallOutcome::of_identity_failure(error);
        let outcomes = vec![outcome; matched.len()];
        record_decision(route, envelope, &matched, &outcomes);
    })?;

    let decisions = decide_json_rpc_calls(&matched, identity.caller());
    let outcomes = CallOutcome::of_decisions(&decisions);
    record_decision(route, envelope, &matched, &outcomes);
    refuse_if_any_denied(envelope, &decisions)?;

    let group = need.security_group();
    let downstream_request =
        inject_security_group_header(downstream_request, &group)?;
    let downstream_request = match identity.profile() {
        Some(profile) => inject_profile_to_forward(
            downstream_request,
            profile,
            &service.name,
            &signing,
        )?,
        None => downstream_request,
    };

    Ok((
        downstream_request,
        group,
        ResolvedIdentity::user_info(identity),
    ))
}

/// All or nothing: the status is that of the first denied call.
fn refuse_if_any_denied(
    envelope: &JsonRpcEnvelope,
    decisions: &[JsonRpcCallDecision],
) -> Result<(), GatewayError> {
    let Some(status) = decisions
        .iter()
        .find_map(|decision| error_of(*decision))
        .map(JsonRpcErrorCode::status)
    else {
        return Ok(());
    };

    Err(refuse_calls(envelope, status, Vec::new(), |index| {
        error_of(decisions[index])
            .unwrap_or(JsonRpcErrorCode::RejectedWithBatch)
    }))
}

fn error_of(decision: JsonRpcCallDecision) -> Option<JsonRpcErrorCode> {
    match decision {
        JsonRpcCallDecision::Allowed => None,
        JsonRpcCallDecision::MethodNotFound => {
            Some(JsonRpcErrorCode::MethodNotFound)
        }
        JsonRpcCallDecision::AuthenticationRequired => {
            Some(JsonRpcErrorCode::AuthenticationRequired)
        }
        JsonRpcCallDecision::PermissionDenied => {
            Some(JsonRpcErrorCode::PermissionDenied)
        }
    }
}
