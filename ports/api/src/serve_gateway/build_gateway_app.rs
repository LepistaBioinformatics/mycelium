#[cfg(feature = "federation")]
use super::mount_federation_surface::mount_federation_surface;
use super::{
    build_cors_policy::build_cors_policy,
    configure_admin_scope::configure_admin_scope,
    configure_internal_authentication::configure_internal_authentication,
    configure_public_endpoints::configure_public_endpoints,
    inject_boot_state::inject_boot_state, GatewayAppState,
};
use crate::{
    mcp, middleware::log_served_request,
    rest::telegram::configure as configure_telegram_endpoints,
    router::route_request, webapp::configure_webapp,
};

use actix_web::{
    body::MessageBody,
    dev::{Service, ServiceFactory, ServiceRequest, ServiceResponse},
    middleware::{from_fn, NormalizePath, TrailingSlash},
    web, App, Error,
};
use awc::{error::HeaderValue, Client};
use myc_http_tools::settings::DEFAULT_REQUEST_ID_KEY;
use oauth2::http::HeaderName;
use opentelemetry_instrumentation_actix_web::RequestTracing;
use std::str::FromStr;
use tracing_actix_web::TracingLogger;
use uuid::Uuid;

/// Assemble the app one server worker serves
///
/// Middleware, then app data, then routes in registration order: federation
/// (when built), public endpoints, admin scope, MCP, Telegram, the webapp and
/// finally the gateway router as the default service.
///
pub(super) fn build_gateway_app(
    state: GatewayAppState,
) -> App<
    impl ServiceFactory<
        ServiceRequest,
        Config = (),
        Response = ServiceResponse<impl MessageBody>,
        Error = Error,
        InitError = (),
    >,
> {
    let app = App::new()
        //
        // Configure CORS policies
        //
        .wrap(build_cors_policy(state.config.api.allowed_origins.clone()))
        //
        // Normalize path
        //
        .wrap(NormalizePath::new(TrailingSlash::MergeOnly))
        //
        // Configure tracing and logging
        //
        // One `info` line per served request with the requester identity.
        // Registered before the tracing middlewares so it runs inside the
        // request span (actix runs the last registered wrap first).
        //
        .wrap(from_fn(log_served_request))
        .wrap(RequestTracing::default())
        .wrap(TracingLogger::default())
        .configure(|config| inject_boot_state(config, &state));

    #[cfg(feature = "federation")]
    let app = mount_federation_surface(
        app,
        &state.federation,
        &state.modules.sql_module,
    );

    let GatewayAppState {
        config,
        boot,
        content,
        ..
    } = state;

    app.configure(|cfg| {
        configure_public_endpoints(
            cfg,
            boot.profile_signing.published_keys.clone(),
            content.redoc_config,
        )
    })
    .configure(|cfg| {
        configure_internal_authentication(cfg, &config.auth.internal)
    })
    //
    // Configure admin routes
    //
    .configure(configure_admin_scope)
    //
    // Configure MCP server
    //
    // MCP (Model Context Protocol) exposes downstream service
    // APIs as AI-agent-invocable tools via JSON-RPC 2.0.
    // tools/call uses HTTP loopback through the gateway router
    // so auth, RBAC, and secret injection are fully reused.
    //
    .service(web::scope("/mcp").configure(mcp::endpoints::configure))
    //
    // Telegram auth endpoints (public — no Mycelium profile required)
    //
    .service(
        web::scope("/auth/telegram").configure(configure_telegram_endpoints),
    )
    //
    // Configure gateway routes
    //
    .app_data(web::Data::new(Client::new()))
    .app_data(web::Data::new(config.api))
    .app_data(web::Data::new(boot.profile_signing.state))
    .wrap_fn(|mut req, srv| {
        req.headers_mut().insert(
            HeaderName::from_str(DEFAULT_REQUEST_ID_KEY).unwrap(),
            HeaderValue::from_str(Uuid::new_v4().to_string().as_str()).unwrap(),
        );

        srv.call(req)
    })
    //
    // The webapp build under /_app, when served
    //
    .configure(|cfg| configure_webapp(cfg, content.served_webapp))
    .default_service(web::to(route_request))
}
