use crate::{
    models::api_config::ApiConfig,
    rate_limit::{McpLoopbackProof, RateLimitGate},
};

use actix_web::{http::header::HeaderValue, web, HttpRequest};
use myc_core::domain::dtos::route::Route;
use myc_mem_db::repositories::MemDbAppModule;

/// What the steps after the body need to know about the request.
pub(super) struct ForwardingContext<'a> {
    pub(super) upstream_request: &'a HttpRequest,
    pub(super) route: Route,
    pub(super) request_id: Option<HeaderValue>,
    pub(super) api_config: web::Data<ApiConfig>,
    pub(super) app_module: &'a MemDbAppModule,
    pub(super) rate_limit_gate: &'a RateLimitGate,
    pub(super) mcp_proof: &'a McpLoopbackProof,
}
