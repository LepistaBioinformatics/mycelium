use super::json_rpc_error_code::JsonRpcErrorCode;
use crate::router::buffer_request_body::{buffer_payload_up_to, BodyReadError};

use actix_web::{http::header::CONTENT_LENGTH, web, HttpRequest};
use std::time::Duration;

/// The whole body, within `limit` bytes and `timeout`.
///
/// Read before any login, so both bounds apply to everyone.
pub(super) async fn read_json_rpc_body(
    req: &HttpRequest,
    payload: web::Payload,
    limit: usize,
    timeout: Duration,
) -> Result<web::Bytes, JsonRpcErrorCode> {
    if declared_length(req).is_some_and(|length| length > limit as u64) {
        return Err(JsonRpcErrorCode::BodyTooLarge);
    }

    tokio::time::timeout(timeout, buffer_payload_up_to(payload, limit))
        .await
        .map_err(|_| JsonRpcErrorCode::BodyTooSlow)?
        .map_err(|error| match error {
            BodyReadError::TooLarge => JsonRpcErrorCode::BodyTooLarge,
            BodyReadError::Interrupted(err) => {
                tracing::debug!("JSON-RPC body interrupted: {err}");
                JsonRpcErrorCode::ParseError
            }
        })
}

fn declared_length(req: &HttpRequest) -> Option<u64> {
    req.headers()
        .get(CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    use actix_web::{dev::Payload, test::TestRequest, FromRequest};
    use futures::{stream, StreamExt};

    async fn read(
        chunks: Vec<&'static str>,
        stalls: bool,
    ) -> Result<web::Bytes, JsonRpcErrorCode> {
        let sent = stream::iter(chunks)
            .map(|chunk| Ok(web::Bytes::from_static(chunk.as_bytes())));
        let rest = stream::iter(stalls.then_some(()))
            .then(|_| futures::future::pending());
        let mut payload: Payload = Payload::Stream {
            payload: Box::pin(sent.chain(rest)),
        };
        let req = TestRequest::default().to_http_request();
        let payload = web::Payload::from_request(&req, &mut payload)
            .await
            .unwrap();

        let read =
            read_json_rpc_body(&req, payload, 8, Duration::from_millis(50));

        // Without its own limit the read would never end.
        tokio::time::timeout(Duration::from_secs(10), read)
            .await
            .expect("the read has to give up by itself")
    }

    #[actix_web::test]
    async fn pieces_are_joined_up_to_the_limit() {
        let body = read(vec!["1234", "5678"], false).await;

        assert_eq!(body.unwrap(), "12345678");
    }

    #[actix_web::test]
    async fn pieces_above_the_limit_are_refused() {
        let body = read(vec!["1234", "5678", "9"], false).await;

        assert_eq!(body.unwrap_err(), JsonRpcErrorCode::BodyTooLarge);
    }

    #[actix_web::test]
    async fn a_body_that_stops_midway_times_out() {
        let body = read(vec!["1234"], true).await;

        assert_eq!(body.unwrap_err(), JsonRpcErrorCode::BodyTooSlow);
    }
}
