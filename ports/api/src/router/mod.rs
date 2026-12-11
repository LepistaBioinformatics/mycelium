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
mod buffer_request_body;
mod build_the_gateway_response;
mod check_method_permission;
mod check_security_group;
mod check_source_reliability;
#[cfg(feature = "rate-limit")]
mod enforce_client_ip_rate_limit;
#[cfg(feature = "rate-limit")]
mod enforce_rate_limit;
#[cfg(test)]
mod http_test_support;
mod initialize_downstream_request;
mod inject_downstream_secret;
mod match_downstream_route_from_request;
#[cfg(test)]
mod no_limit_regression_tests;
mod prepare_body_idp_context;
#[cfg(all(test, feature = "rate-limit"))]
mod rate_limit_http_tests;
mod send_to_downstream_with_retry;
mod stream_request_to_downstream;
mod strip_inbound_mycelium_headers;

#[cfg(feature = "rate-limit")]
use attach_rate_limit_headers::*;
use buffer_request_body::*;
use build_the_gateway_response::*;
use check_method_permission::*;
use check_security_group::*;
use check_source_reliability::*;
#[cfg(feature = "rate-limit")]
use enforce_client_ip_rate_limit::*;
#[cfg(feature = "rate-limit")]
use enforce_rate_limit::*;
use initialize_downstream_request::*;
use inject_downstream_secret::*;
use match_downstream_route_from_request::*;
use prepare_body_idp_context::*;
use stream_request_to_downstream::*;
use strip_inbound_mycelium_headers::*;

use crate::{
    models::api_config::ApiConfig,
    rate_limit::{McpLoopbackProof, RateLimitGate},
};

use actix_web::{web, HttpRequest, HttpResponse};
use awc::Client;
use myc_core::domain::dtos::http::HttpMethod;
use myc_http_tools::{
    responses::GatewayError, settings::DEFAULT_REQUEST_ID_KEY,
};
use myc_mem_db::repositories::MemDbAppModule;
use std::str::FromStr;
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
    // ? Buffer payload and build body IdP context
    // ? -----------------------------------------------------------------------

    let (body_idp_ctx, pre_buffered_body, payload) =
        prepare_body_idp_context(&route, payload)
            .instrument(span.to_owned())
            .await?;

    // ? -----------------------------------------------------------------------
    // ? Check authentication and get permissions
    //
    // Inject the email, profile, and role scoped connection string into the
    // request if the route has a security group.
    //
    // ? -----------------------------------------------------------------------

    let (downstream_request, security_group, user_info) = check_security_group(
        upstream_request.clone(),
        downstream_request,
        route.clone(),
        body_idp_ctx,
    )
    .instrument(span.to_owned())
    .await?;

    // ? -----------------------------------------------------------------------
    // ? Check the route and service rate limits
    //
    // Once the caller is known. Refusals raise 429 with `Retry-After`.
    //
    // ? -----------------------------------------------------------------------

    #[cfg(feature = "rate-limit")]
    #[allow(unused_variables)]
    let applied_rate_limit = enforce_rate_limit(
        &upstream_request,
        &rate_limit_gate,
        &api_config,
        &mcp_proof,
        &route,
        user_info.as_ref(),
    )
    .instrument(span.to_owned())
    .await?;

    #[cfg(not(feature = "rate-limit"))]
    #[allow(unused_variables)]
    let applied_rate_limit: Option<crate::rate_limit::AppliedRateLimit> = {
        let _ = (&rate_limit_gate, &mcp_proof, &user_info);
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
        pre_buffered_body,
        payload,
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
        &upstream_request,
        payload,
        pre_buffered_body,
        route.retry.as_ref(),
        route.callbacks.to_owned(),
        &app_module,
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
