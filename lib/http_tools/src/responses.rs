use crate::models::{JsonRpcRejection, RateLimitRejection};

use actix_web::{
    error,
    http::{header::ContentType, StatusCode},
    HttpResponse, HttpResponseBuilder,
};
use derive_more::Display;
use serde::Serialize;
use std::fmt::Debug;

/// The default JSON response from API errors
///
/// Use it in replacement of the simple html body.
#[derive(Debug, Serialize)]
pub(crate) struct HttpJsonResponse {
    msg: String,
    status: u16,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

/// Internal errors as HTTP responses
///
/// Forwarding errors are fired only by Stomata errors.
#[derive(Debug, Display)]
pub enum GatewayError {
    // ? -----------------------------------------------------------------------
    // ? Client errors (4xx)
    // ? -----------------------------------------------------------------------
    #[display(fmt = "BadRequest")]
    BadRequest(String),

    #[display(fmt = "BadGateway")]
    BadGateway(String),

    #[display(fmt = "Forbidden")]
    Forbidden(String),

    #[display(fmt = "Unauthorized")]
    Unauthorized(String),

    #[display(fmt = "MethodNotAllowed")]
    MethodNotAllowed(String),

    #[display(fmt = "TooManyRequests")]
    TooManyRequests(RateLimitRejection),

    /// Any refusal of a `jsonRpc` route, with its own status and body.
    #[display(fmt = "JsonRpc")]
    JsonRpc(JsonRpcRejection),

    // ? -----------------------------------------------------------------------
    // ? Server errors (5xx)
    // ? -----------------------------------------------------------------------
    #[display(fmt = "InternalServerError")]
    InternalServerError(String),

    #[display(fmt = "ServiceUnavailable")]
    ServiceUnavailable(String),
}

impl GatewayError {
    fn message_of(&self) -> String {
        match self {
            GatewayError::BadRequest(msg)
            | GatewayError::BadGateway(msg)
            | GatewayError::Forbidden(msg)
            | GatewayError::Unauthorized(msg)
            | GatewayError::MethodNotAllowed(msg)
            | GatewayError::InternalServerError(msg)
            | GatewayError::ServiceUnavailable(msg) => msg.to_owned(),
            GatewayError::TooManyRequests(_) => {
                "Rate limit exceeded.".to_owned()
            }
            GatewayError::JsonRpc(_) => "JSON-RPC refusal.".to_owned(),
        }
    }

    /// Native error code (`MYC000xx`) for the errors that have one.
    fn code_of(&self) -> Option<String> {
        match self {
            GatewayError::TooManyRequests(_) => Some("MYC00046".into()),
            GatewayError::ServiceUnavailable(_) => Some("MYC00047".into()),
            _ => None,
        }
    }

    /// `Retry-After` and the `RateLimit*` quota headers of a 429.
    fn add_rate_limit_headers(&self, builder: &mut HttpResponseBuilder) {
        let GatewayError::TooManyRequests(rejection) = self else {
            return;
        };

        builder.insert_header((
            "Retry-After",
            rejection.retry_after_secs().to_string(),
        ));
        for (name, value) in rejection.headers() {
            builder.append_header((name.clone(), value.clone()));
        }
    }
}

impl error::ResponseError for GatewayError {
    fn error_response(&self) -> HttpResponse {
        if let GatewayError::JsonRpc(rejection) = self {
            return rejection.response();
        }

        let mut builder = HttpResponse::build(self.status_code());
        builder.insert_header(ContentType::json());
        self.add_rate_limit_headers(&mut builder);

        builder.json(HttpJsonResponse {
            msg: self.to_string(),
            status: self.status_code().as_u16(),
            message: self.message_of(),
            code: self.code_of(),
        })
    }

    fn status_code(&self) -> StatusCode {
        match self {
            GatewayError::BadRequest { .. } => StatusCode::BAD_REQUEST,
            GatewayError::BadGateway { .. } => StatusCode::BAD_GATEWAY,
            GatewayError::Forbidden { .. } => StatusCode::FORBIDDEN,
            GatewayError::Unauthorized { .. } => StatusCode::UNAUTHORIZED,
            GatewayError::MethodNotAllowed { .. } => {
                StatusCode::METHOD_NOT_ALLOWED
            }
            GatewayError::TooManyRequests { .. } => {
                StatusCode::TOO_MANY_REQUESTS
            }
            GatewayError::InternalServerError { .. } => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
            GatewayError::ServiceUnavailable { .. } => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            GatewayError::JsonRpc(rejection) => rejection.status(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{http::header::HeaderValue, ResponseError};

    fn rejection(retry_after_us: u64) -> RateLimitRejection {
        RateLimitRejection::from_micros(
            retry_after_us,
            vec![(
                "ratelimit".parse().unwrap(),
                HeaderValue::from_static("\"myc-route\";a=0"),
            )],
        )
    }

    #[test]
    fn too_many_requests_carries_retry_after_quota_and_code() {
        let response =
            GatewayError::TooManyRequests(rejection(1)).error_response();

        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers().get("retry-after").unwrap(), "1");
        assert!(response.headers().contains_key("ratelimit"));
    }

    #[test]
    fn backend_outage_is_503_with_code() {
        let error = GatewayError::ServiceUnavailable("down".into());

        assert_eq!(error.status_code(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(error.code_of().as_deref(), Some("MYC00047"));
    }

    #[test]
    fn older_errors_keep_their_body_without_code() {
        assert_eq!(GatewayError::Forbidden("no".into()).code_of(), None);
    }
}
