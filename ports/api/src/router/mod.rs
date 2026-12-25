/// Gateway router
///
/// This module is responsible for routing the request to the appropriate
/// service.
///
/// Steps executed here includes:
///
/// - Check if the source of the request is allowed to access the service.
/// - Check if the method of the request is allowed to access the service.
/// - Build the downstream URL address, dropping any client-supplied
///   `x-mycelium-*` header before the gateway injects its own.
/// - Check security group and inject the email, profile, and role scoped
///   connection string into the request.
/// - Inject the secret into the request if needed.
/// - Buffer the body of routes whose retry policy applies to the method.
/// - Build the downstream url if the address has match.
/// - Cleanup the headers of the response before send it to the client.
/// - Stream the response to the requester.
/// - Inject spans to the request to be used by the tracing system.
///
#[cfg(feature = "rate-limit")]
mod attach_rate_limit_headers;
mod authorize_and_forward_request;
mod buffer_request_body;
mod build_the_gateway_response;
mod check_method_permission;
mod check_security_group;
mod check_source_reliability;
#[cfg(feature = "rate-limit")]
mod enforce_client_ip_rate_limit;
#[cfg(feature = "rate-limit")]
mod enforce_rate_limit;
mod forwarding_context;
#[cfg(test)]
mod http_test_support;
mod initialize_downstream_request;
mod inject_downstream_secret;
mod inject_security_group_header;
mod json_rpc;
#[cfg(test)]
mod json_rpc_http_tests;
#[cfg(test)]
mod json_rpc_integration_tests;
#[cfg(all(test, feature = "rate-limit"))]
mod json_rpc_rate_limit_http_tests;
#[cfg(test)]
mod json_rpc_telemetry_tests;
#[cfg(test)]
mod json_rpc_test_support;
mod match_downstream_route_from_request;
#[cfg(test)]
mod no_limit_regression_tests;
mod prepare_body_idp_context;
mod prepare_request_body;
#[cfg(all(test, feature = "rate-limit"))]
mod rate_limit_http_tests;
mod send_to_downstream_with_retry;
mod stream_request_to_downstream;
mod strip_inbound_mycelium_headers;

use authorize_and_forward_request::*;
use check_method_permission::*;
use check_source_reliability::*;
#[cfg(feature = "rate-limit")]
use enforce_client_ip_rate_limit::*;
use forwarding_context::ForwardingContext;
use initialize_downstream_request::*;
use json_rpc::convert_gateway_error;
use match_downstream_route_from_request::*;
use prepare_request_body::*;
use strip_inbound_mycelium_headers::*;

use crate::{
    models::api_config::ApiConfig,
    rate_limit::{McpLoopbackProof, RateLimitGate},
};

use actix_web::{web, HttpRequest, HttpResponse};
use awc::Client;
use myc_http_tools::{
    responses::GatewayError, settings::DEFAULT_REQUEST_ID_KEY,
};
use myc_mem_db::repositories::MemDbAppModule;
use std::time::Duration;
use tracing::Instrument;

/// Forward request to the client service.
///
/// The client request should be redirected to the client services if the
/// service name exists and the current user has enough permissions to perform
/// the desired action.
///
#[tracing::instrument(
    name = "route_request",
    skip_all,
    fields(
        //
        // Request information
        //
        myc.router.req_id = tracing::field::Empty,
        myc.router.req_method = tracing::field::Empty,
        myc.router.req_protocol = tracing::field::Empty,
        //
        // Response information
        //
        myc.router.res_status = tracing::field::Empty,
        myc.router.res_duration = tracing::field::Empty,
    )
)]
pub(crate) async fn route_request(
    upstream_request: HttpRequest,
    payload: web::Payload,
    client: web::Data<Client>,
    api_config: web::Data<ApiConfig>,
    app_module: web::Data<MemDbAppModule>,
    rate_limit_gate: web::Data<RateLimitGate>,
    mcp_proof: web::Data<McpLoopbackProof>,
) -> Result<HttpResponse, GatewayError> {
    // ? -----------------------------------------------------------------------
    // ? Initialize route span
    // ? -----------------------------------------------------------------------

    let span = tracing::Span::current();

    span.record(
        "myc.router.req_method",
        &Some(upstream_request.method().to_string()),
    )
    .record(
        "myc.router.req_protocol",
        &Some(upstream_request.full_url().scheme()),
    );

    // ? -----------------------------------------------------------------------
    // ? Populate request id if exists
    // ? -----------------------------------------------------------------------

    let request_id = if let Some(request_id) =
        upstream_request.headers().get(DEFAULT_REQUEST_ID_KEY)
    {
        span.record("myc.router.req_id", &Some(request_id.to_str().unwrap()));

        Some(request_id.to_owned())
    } else {
        None
    };

    // ? -----------------------------------------------------------------------
    // ? Check the per-client-IP barrier
    //
    // Counted before routing and login, for every call that reaches the
    // router. Disabled unless `perClientIp` is configured.
    //
    // ? -----------------------------------------------------------------------

    #[cfg(feature = "rate-limit")]
    enforce_client_ip_rate_limit(
        &upstream_request,
        &rate_limit_gate,
        &api_config,
        &mcp_proof,
    )
    .instrument(span.to_owned())
    .await?;

    // ? -----------------------------------------------------------------------
    // ? Try to match the downstream route
    //
    // Try to match the downstream route from the request.
    //
    // ? -----------------------------------------------------------------------

    let route = match_downstream_route_from_request(
        upstream_request.clone(),
        app_module.clone(),
    )
    .instrument(span.to_owned())
    .await?;

    // ? -----------------------------------------------------------------------
    // ? Check if the source is allowed
    //
    // Check if the source of the request is allowed to access the service.
    // Sources are defined in the service configuration and should be defined as
    // a list of strings with or without wildcards.
    //
    // ? -----------------------------------------------------------------------

    check_source_reliability(upstream_request.clone(), &route.service)
        .instrument(span.to_owned())
        .await?;

    // ? -----------------------------------------------------------------------
    // ? Check if the method is allowed
    //
    // Check if the method of the request is allowed to access the service.
    // Methods are defined in the service configuration.
    //
    // ? -----------------------------------------------------------------------

    check_method_permission(upstream_request.clone(), &route)
        .instrument(span.to_owned())
        .await?;

    // ? -----------------------------------------------------------------------
    // ? Build the downstream URL address
    //
    // With the service collected, try to build the downstream URL.
    //
    // ? -----------------------------------------------------------------------

    let downstream_request = initialize_downstream_request(
        upstream_request.clone(),
        &route,
        client.clone(),
        api_config.clone(),
    )
    .instrument(span.to_owned())
    .await?;

    // ? -----------------------------------------------------------------------
    // ? Read the body, when the route decides on it
    //
    // Body-based IdP and `jsonRpc` routes. From here on, every error of a
    // `jsonRpc` route is a JSON-RPC error.
    //
    // ? -----------------------------------------------------------------------

    let mut body = prepare_request_body(
        &upstream_request,
        &route,
        payload,
        Duration::from_secs(api_config.gateway_timeout),
    )
    .instrument(span.to_owned())
    .await?;

    let json_rpc = body.json_rpc.take();

    authorize_and_forward_request(
        ForwardingContext {
            upstream_request: &upstream_request,
            route,
            request_id,
            api_config,
            app_module: &app_module,
            rate_limit_gate: &rate_limit_gate,
            mcp_proof: &mcp_proof,
        },
        downstream_request,
        body,
        json_rpc.as_ref(),
    )
    .instrument(span.to_owned())
    .await
    .map_err(|error| convert_gateway_error(json_rpc.as_ref(), error))
}
