use super::{
    build_json_rpc_refusal::refuse_unread,
    check_json_rpc_headers::check_json_rpc_headers,
    json_rpc_error_code::JsonRpcErrorCode,
    read_json_rpc_body::read_json_rpc_body,
    read_json_rpc_envelope::read_json_rpc_envelope,
    record_json_rpc_decision::record_unread_request,
};

use actix_web::{web, HttpRequest};
use myc_core::domain::dtos::{
    json_rpc::{
        json_rpc_envelope::JsonRpcEnvelope, json_rpc_policy::JsonRpcPolicy,
    },
    route::Route,
};
use myc_http_tools::responses::GatewayError;
use std::time::Duration;

/// The envelope the gateway decides on, and the bytes it forwards untouched.
pub(in crate::router) struct JsonRpcRequestBody {
    pub(in crate::router) envelope: JsonRpcEnvelope,
    pub(in crate::router) bytes: web::Bytes,
}

#[tracing::instrument(name = "read_json_rpc_request", skip_all)]
pub(in crate::router) async fn read_json_rpc_request(
    req: &HttpRequest,
    route: &Route,
    policy: &JsonRpcPolicy,
    payload: web::Payload,
    timeout: Duration,
) -> Result<JsonRpcRequestBody, GatewayError> {
    read(req, policy, payload, timeout).await.map_err(|error| {
        record_unread_request(route, error);
        refuse_unread(error)
    })
}

async fn read(
    req: &HttpRequest,
    policy: &JsonRpcPolicy,
    payload: web::Payload,
    timeout: Duration,
) -> Result<JsonRpcRequestBody, JsonRpcErrorCode> {
    check_json_rpc_headers(req)?;
    let limit = policy.max_body_bytes.value();
    let bytes = read_json_rpc_body(req, payload, limit, timeout).await?;
    let envelope =
        read_json_rpc_envelope(bytes.clone(), policy.max_batch_size).await?;

    Ok(JsonRpcRequestBody { envelope, bytes })
}
