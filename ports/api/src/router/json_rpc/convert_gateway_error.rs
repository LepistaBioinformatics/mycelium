//! The only place that turns a gateway error into a JSON-RPC one.

use super::{
    build_json_rpc_refusal::refuse_calls, json_rpc_error_code::JsonRpcErrorCode,
};

use actix_web::http::header::{HeaderName, HeaderValue};
use myc_core::domain::dtos::json_rpc::json_rpc_envelope::JsonRpcEnvelope;
use myc_http_tools::{models::RateLimitRejection, responses::GatewayError};

/// Every error after the envelope was read applies equally to every call.
pub(in crate::router) fn convert_gateway_error(
    envelope: Option<&JsonRpcEnvelope>,
    error: GatewayError,
) -> GatewayError {
    let Some(envelope) = envelope else {
        return error;
    };
    let (code, headers) = match &error {
        GatewayError::JsonRpc(_) => return error,
        GatewayError::Unauthorized(_) => {
            (JsonRpcErrorCode::AuthenticationRequired, Vec::new())
        }
        GatewayError::Forbidden(_) => {
            (JsonRpcErrorCode::PermissionDenied, Vec::new())
        }
        GatewayError::TooManyRequests(rejection) => {
            (JsonRpcErrorCode::RateLimited, quota_headers(rejection))
        }
        GatewayError::ServiceUnavailable(_) => {
            (JsonRpcErrorCode::RateLimitUnavailable, Vec::new())
        }
        GatewayError::BadGateway(message) => {
            tracing::error!("JSON-RPC route: bad gateway: {message}");
            (JsonRpcErrorCode::ServiceUnreachable, Vec::new())
        }
        GatewayError::InternalServerError(message)
        | GatewayError::BadRequest(message)
        | GatewayError::MethodNotAllowed(message) => {
            tracing::error!("JSON-RPC route: gateway failure: {message}");
            (JsonRpcErrorCode::Internal, Vec::new())
        }
    };

    refuse_calls(envelope, code.status(), headers, |_| code)
}

/// `Retry-After` and the `RateLimit*` headers a 429 has on every route.
fn quota_headers(
    rejection: &RateLimitRejection,
) -> Vec<(HeaderName, HeaderValue)> {
    let retry_after = (
        HeaderName::from_static("retry-after"),
        HeaderValue::from(rejection.retry_after_secs()),
    );

    std::iter::once(retry_after)
        .chain(rejection.headers().iter().cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use actix_web::{body::to_bytes, ResponseError};
    use myc_core::{
        domain::dtos::json_rpc::max_batch_size::MaxBatchSize,
        use_cases::gateway::json_rpc::parse_json_rpc_envelope,
    };
    use serde_json::{json, Value};

    const INTERNAL: &str = "postgres://internal detail";

    async fn converted(error: GatewayError) -> (u16, Value) {
        let envelope = parse_json_rpc_envelope(
            br#"{"jsonrpc":"2.0","id":7,"method":"a"}"#,
            MaxBatchSize::default(),
        )
        .unwrap();
        let response =
            convert_gateway_error(Some(&envelope), error).error_response();
        let status = response.status().as_u16();
        let body = to_bytes(response.into_body()).await.unwrap();

        (status, serde_json::from_slice(&body).unwrap())
    }

    #[actix_web::test]
    async fn each_error_has_its_row_and_hides_the_internal_text() {
        let text = || INTERNAL.to_string();
        let unavailable = (503, -32030, "Rate limit unavailable", "MYC00047");
        let internal = (500, -32603, "Internal error", "MYC00068");
        let cases = [
            (
                GatewayError::Unauthorized(text()),
                (401, -32001, "Authentication required", "MYC00065"),
            ),
            (
                GatewayError::Forbidden(text()),
                (403, -32003, "Permission denied", "MYC00066"),
            ),
            (GatewayError::ServiceUnavailable(text()), unavailable),
            (
                GatewayError::BadGateway(text()),
                (502, -32603, "Internal error", "MYC00068"),
            ),
            (GatewayError::InternalServerError(text()), internal),
            (GatewayError::BadRequest(text()), internal),
            (GatewayError::MethodNotAllowed(text()), internal),
        ];

        for (error, (status, code, message, native)) in cases {
            let expected = json!({
                "jsonrpc": "2.0",
                "id": 7,
                "error": {
                    "code": code,
                    "message": message,
                    "data": { "code": native },
                },
            });

            assert_eq!(converted(error).await, (status, expected));
        }
    }

    #[test]
    fn a_route_without_the_block_keeps_its_errors() {
        let error =
            convert_gateway_error(None, GatewayError::Forbidden("a".into()));

        assert!(matches!(error, GatewayError::Forbidden(_)));
    }
}
