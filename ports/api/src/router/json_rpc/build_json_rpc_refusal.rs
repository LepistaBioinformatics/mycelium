//! The JSON-RPC error bodies of the gateway.

use super::json_rpc_error_code::JsonRpcErrorCode;

use actix_web::{
    http::{
        header::{HeaderName, HeaderValue},
        StatusCode,
    },
    web::Bytes,
};
use myc_core::domain::dtos::json_rpc::{
    json_rpc_envelope::JsonRpcEnvelope, json_rpc_request_id::JsonRpcRequestId,
};
use myc_http_tools::{models::JsonRpcRejection, responses::GatewayError};
use serde::Serialize;

#[derive(Serialize)]
struct ErrorAnswer<'a> {
    jsonrpc: &'static str,
    id: &'a JsonRpcRequestId,
    error: ErrorObject,
}

#[derive(Serialize)]
struct ErrorObject {
    code: i32,
    message: &'static str,
    data: ErrorData,
}

#[derive(Serialize)]
struct ErrorData {
    code: &'static str,
}

fn answer(id: &JsonRpcRequestId, error: JsonRpcErrorCode) -> ErrorAnswer<'_> {
    ErrorAnswer {
        jsonrpc: "2.0",
        id,
        error: ErrorObject {
            code: error.code(),
            message: error.message(),
            data: ErrorData {
                code: error.native_code(),
            },
        },
    }
}

fn encoded<T: Serialize>(value: &T) -> Option<Bytes> {
    serde_json::to_vec(value)
        .inspect_err(|err| tracing::error!("JSON-RPC refusal: {err}"))
        .ok()
        .map(Bytes::from)
}

/// A failure before the envelope exists: one object with `id: null`.
pub(super) fn refuse_unread(error: JsonRpcErrorCode) -> GatewayError {
    GatewayError::JsonRpc(JsonRpcRejection::new(
        error.status(),
        Vec::new(),
        encoded(&answer(&JsonRpcRequestId::Null, error)),
    ))
}

/// One answer per call that has an `id`, in request order.
pub(super) fn refuse_calls(
    envelope: &JsonRpcEnvelope,
    status: StatusCode,
    headers: Vec<(HeaderName, HeaderValue)>,
    error_of: impl Fn(usize) -> JsonRpcErrorCode,
) -> GatewayError {
    let answers: Vec<ErrorAnswer> = envelope
        .calls()
        .iter()
        .enumerate()
        .filter_map(|(index, call)| {
            call.id.as_ref().map(|id| answer(id, error_of(index)))
        })
        .collect();
    let body = match envelope {
        _ if answers.is_empty() => None,
        JsonRpcEnvelope::Single(_) => encoded(&answers[0]),
        JsonRpcEnvelope::Batch(_) => encoded(&answers),
    };

    GatewayError::JsonRpc(JsonRpcRejection::new(status, headers, body))
}
