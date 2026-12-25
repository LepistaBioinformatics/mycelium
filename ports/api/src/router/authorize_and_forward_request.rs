//! Everything that happens once the body is prepared: access, rate limit,
//! service secret, forwarding and the response.

#[cfg(feature = "rate-limit")]
use super::{attach_rate_limit_headers::*, enforce_rate_limit::*};
use super::{
    buffer_request_body::*, build_the_gateway_response::*,
    check_security_group::*, forwarding_context::ForwardingContext,
    inject_downstream_secret::*, json_rpc::check_json_rpc_access,
    prepare_request_body::PreparedRequestBody, stream_request_to_downstream::*,
};
#[cfg(feature = "rate-limit")]
use myc_core::domain::dtos::rate_limit::request_weight::RequestWeight;

use actix_web::HttpResponse;
use awc::ClientRequest;
use myc_core::domain::dtos::{
    http::HttpMethod, json_rpc::json_rpc_envelope::JsonRpcEnvelope,
};
use myc_http_tools::responses::GatewayError;
use std::str::FromStr;
use tracing::Instrument;

/// Steps 7 to 12 of the router pipeline.
///
/// `json_rpc` is the envelope of a `jsonRpc` route, already read.
pub(super) async fn authorize_and_forward_request(
    context: ForwardingContext<'_>,
    downstream_request: ClientRequest,
    body: PreparedRequestBody,
    json_rpc: Option<&JsonRpcEnvelope>,
) -> Result<HttpResponse, GatewayError> {
    let ForwardingContext {
        upstream_request,
        route,
        request_id,
        api_config,
        app_module,
        rate_limit_gate,
        mcp_proof,
    } = context;
    let span = tracing::Span::current();

    // ? -----------------------------------------------------------------------
    // ? Check authentication and get permissions
    //
    // Inject the email, profile, and role scoped connection string into the
    // request if the route has a security group.
    //
    // ? -----------------------------------------------------------------------

    let (downstream_request, security_group, user_info) = match json_rpc {
        None => {
            check_security_group(
                upstream_request.clone(),
                downstream_request,
                route.clone(),
                body.body_idp,
            )
            .instrument(span.to_owned())
            .await?
        }
        Some(envelope) => {
            check_json_rpc_access(
                upstream_request.clone(),
                downstream_request,
                &route,
                envelope,
            )
            .instrument(span.to_owned())
            .await?
        }
    };

    // ? -----------------------------------------------------------------------
    // ? Check the route and service rate limits
    //
    // Once the caller is known. Refusals raise 429 with `Retry-After`.
    //
    // ? -----------------------------------------------------------------------

    #[cfg(feature = "rate-limit")]
    #[allow(unused_variables)]
    let applied_rate_limit = enforce_rate_limit(
        upstream_request,
        rate_limit_gate,
        &api_config,
        mcp_proof,
        &route,
        user_info.as_ref(),
        json_rpc.map_or(RequestWeight::ONE, JsonRpcEnvelope::weight),
    )
    .instrument(span.to_owned())
    .await?;

    #[cfg(not(feature = "rate-limit"))]
    #[allow(unused_variables)]
    let applied_rate_limit: Option<crate::rate_limit::AppliedRateLimit> = {
        let _ = (rate_limit_gate, mcp_proof, &user_info);
        None
    };

    // ? -----------------------------------------------------------------------
    // ? Inject the downstream secret into the request
    //
    // Inject the downstream secret into the request if the service requested
    // by the route has a secret.
    //
    // ? -----------------------------------------------------------------------

    let (downstream_request, route_key) = inject_downstream_secret(
        downstream_request,
        route.clone(),
        None,
        api_config.clone(),
    )
    .instrument(span.to_owned())
    .await?;

    // ? -----------------------------------------------------------------------
    // ? Buffer the body for retries
    //
    // Routes with a retry policy that applies to the request method replay the
    // body on each attempt, so it must be held in memory.
    //
    // ? -----------------------------------------------------------------------

    let upstream_method =
        HttpMethod::from_str(upstream_request.method().as_str())
            .unwrap_or_else(|unknown_method| unknown_method);

    let (pre_buffered_body, payload) = buffer_request_body_for_retry(
        route.retry.as_ref(),
        &upstream_method,
        body.buffered,
        body.streaming,
    )
    .instrument(span.to_owned())
    .await?;

    // ? -----------------------------------------------------------------------
    // ? Submit downstream request
    //
    // Submit the request and stream the response to the downstream service.
    // Also, extract callback names from the route configuration. These names
    // will be used to filter and execute the appropriate engines.
    //
    // ? -----------------------------------------------------------------------

    let downstream_response = stream_request_to_downstream(
        downstream_request,
        upstream_request,
        payload,
        pre_buffered_body,
        route.retry.as_ref(),
        route.callbacks.to_owned(),
        app_module,
        user_info,
        security_group,
    )
    .instrument(span.to_owned())
    .await?;

    // ? -----------------------------------------------------------------------
    // ? Build the gateway response
    //
    // Build the gateway response with the downstream response.
    //
    // ? -----------------------------------------------------------------------

    let mut gateway_response = build_the_gateway_response(
        request_id,
        route_key,
        downstream_response.status(),
        downstream_response.headers(),
    )
    .instrument(span.to_owned())
    .await?;

    #[cfg(feature = "rate-limit")]
    attach_rate_limit_headers(
        &mut gateway_response,
        downstream_response.status(),
        applied_rate_limit.as_ref(),
    );

    // ? -----------------------------------------------------------------------
    // ? Stream the response to the client
    //
    // Final response should be streamed to the client to avoid memory
    // exhaustion.
    //
    // ? -----------------------------------------------------------------------

    tracing::trace!("Streaming response to the client");

    Ok(gateway_response.streaming(downstream_response))
}
