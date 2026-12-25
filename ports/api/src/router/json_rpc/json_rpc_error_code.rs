use actix_web::http::StatusCode;

/// Why the gateway refuses a call, with what the client is told about it.
///
/// Messages are constant: patterns, roles and internal errors go to the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum JsonRpcErrorCode {
    ParseError,
    InvalidRequest,
    BodyTooSlow,
    BodyTooLarge,
    UnsupportedContent,
    MethodNotFound,
    AuthenticationRequired,
    PermissionDenied,
    RejectedWithBatch,
    RateLimited,
    RateLimitUnavailable,
    ServiceUnreachable,
    Internal,
}

impl JsonRpcErrorCode {
    /// The HTTP status, when the call is the one that decides it.
    pub(super) fn status(self) -> StatusCode {
        match self {
            Self::ParseError | Self::InvalidRequest => StatusCode::BAD_REQUEST,
            Self::BodyTooSlow => StatusCode::REQUEST_TIMEOUT,
            Self::BodyTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::UnsupportedContent => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::MethodNotFound => StatusCode::NOT_FOUND,
            Self::AuthenticationRequired => StatusCode::UNAUTHORIZED,
            Self::PermissionDenied | Self::RejectedWithBatch => {
                StatusCode::FORBIDDEN
            }
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::RateLimitUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::ServiceUnreachable => StatusCode::BAD_GATEWAY,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub(super) fn code(self) -> i32 {
        match self {
            Self::ParseError => -32700,
            Self::InvalidRequest
            | Self::BodyTooSlow
            | Self::BodyTooLarge
            | Self::UnsupportedContent => -32600,
            Self::MethodNotFound => -32601,
            Self::AuthenticationRequired => -32001,
            Self::PermissionDenied => -32003,
            Self::RejectedWithBatch => -32005,
            Self::RateLimited => -32029,
            Self::RateLimitUnavailable => -32030,
            Self::ServiceUnreachable | Self::Internal => -32603,
        }
    }

    pub(super) fn native_code(self) -> &'static str {
        match self {
            Self::ParseError => "MYC00062",
            Self::InvalidRequest
            | Self::BodyTooSlow
            | Self::BodyTooLarge
            | Self::UnsupportedContent => "MYC00063",
            Self::MethodNotFound => "MYC00064",
            Self::AuthenticationRequired => "MYC00065",
            Self::PermissionDenied => "MYC00066",
            Self::RejectedWithBatch => "MYC00067",
            Self::RateLimited => "MYC00046",
            Self::RateLimitUnavailable => "MYC00047",
            Self::ServiceUnreachable | Self::Internal => "MYC00068",
        }
    }

    pub(super) fn message(self) -> &'static str {
        match self {
            Self::ParseError => "Parse error",
            Self::InvalidRequest => "Invalid Request",
            Self::BodyTooSlow => "Request body took too long",
            Self::BodyTooLarge => "Request body too large",
            Self::UnsupportedContent => "Unsupported content type or encoding",
            Self::MethodNotFound => "Method not found",
            Self::AuthenticationRequired => "Authentication required",
            Self::PermissionDenied => "Permission denied",
            Self::RejectedWithBatch => "Rejected with the batch",
            Self::RateLimited => "Rate limit exceeded",
            Self::RateLimitUnavailable => "Rate limit unavailable",
            Self::ServiceUnreachable | Self::Internal => "Internal error",
        }
    }
}
