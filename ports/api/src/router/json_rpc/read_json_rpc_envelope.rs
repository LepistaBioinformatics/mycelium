use super::json_rpc_error_code::JsonRpcErrorCode;

use actix_web::web;
use myc_core::{
    domain::dtos::json_rpc::{
        json_rpc_envelope::JsonRpcEnvelope,
        json_rpc_envelope_error::JsonRpcEnvelopeError,
        max_batch_size::MaxBatchSize,
    },
    use_cases::gateway::json_rpc::parse_json_rpc_envelope,
};

/// Above this a parse leaves the async worker: 4 MiB take some 11 ms.
const INLINE_PARSE_LIMIT: usize = 64 * 1024;

pub(super) async fn read_json_rpc_envelope(
    body: web::Bytes,
    max_batch_size: MaxBatchSize,
) -> Result<JsonRpcEnvelope, JsonRpcErrorCode> {
    let parsed = match body.len() <= INLINE_PARSE_LIMIT {
        true => parse_json_rpc_envelope(&body, max_batch_size),
        false => {
            web::block(move || parse_json_rpc_envelope(&body, max_batch_size))
                .await
                .map_err(|err| {
                    tracing::error!("JSON-RPC parse task failed: {err}");
                    JsonRpcErrorCode::Internal
                })?
        }
    };

    parsed.map_err(|error| match error {
        JsonRpcEnvelopeError::NotJson => JsonRpcErrorCode::ParseError,
        JsonRpcEnvelopeError::InvalidRequest => {
            JsonRpcErrorCode::InvalidRequest
        }
    })
}
