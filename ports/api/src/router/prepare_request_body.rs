use super::{
    json_rpc::{read_json_rpc_request, JsonRpcRequestBody},
    prepare_body_idp_context::prepare_body_idp_context,
};
use crate::middleware::BodyIdpContext;

use actix_web::{web, HttpRequest};
use myc_core::domain::dtos::{
    json_rpc::json_rpc_envelope::JsonRpcEnvelope, route::Route,
};
use myc_http_tools::responses::GatewayError;
use std::time::Duration;

/// The body of the request, as far as the gateway had to look at it.
pub(super) struct PreparedRequestBody {
    pub(super) body_idp: Option<BodyIdpContext>,
    pub(super) json_rpc: Option<JsonRpcEnvelope>,
    pub(super) buffered: Option<web::Bytes>,
    pub(super) streaming: Option<web::Payload>,
}

/// Read the body of the routes that decide on it: `jsonRpc` and body-based
/// IdP routes. Every other body stays a stream.
pub(super) async fn prepare_request_body(
    req: &HttpRequest,
    route: &Route,
    payload: web::Payload,
    timeout: Duration,
) -> Result<PreparedRequestBody, GatewayError> {
    let Some(policy) = &route.json_rpc else {
        let (body_idp, buffered, streaming) =
            prepare_body_idp_context(route, payload).await?;

        return Ok(PreparedRequestBody {
            body_idp,
            json_rpc: None,
            buffered,
            streaming,
        });
    };

    let JsonRpcRequestBody { envelope, bytes } =
        read_json_rpc_request(req, route, policy, payload, timeout).await?;

    Ok(PreparedRequestBody {
        body_idp: None,
        json_rpc: Some(envelope),
        buffered: Some(bytes),
        streaming: None,
    })
}
