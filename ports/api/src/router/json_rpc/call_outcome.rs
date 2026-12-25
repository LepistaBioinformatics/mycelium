use super::json_rpc_error_code::JsonRpcErrorCode;

use myc_core::domain::dtos::json_rpc::json_rpc_call_decision::JsonRpcCallDecision;
use myc_http_tools::responses::GatewayError;

/// What a call got: its own error, or nothing when it passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct CallOutcome(Option<JsonRpcErrorCode>);

impl CallOutcome {
    /// In a refused batch, the calls that would pass are refused with it.
    pub(super) fn of_decisions(decisions: &[JsonRpcCallDecision]) -> Vec<Self> {
        let refused = decisions
            .iter()
            .any(|decision| *decision != JsonRpcCallDecision::Allowed);

        decisions
            .iter()
            .map(|decision| match decision {
                JsonRpcCallDecision::Allowed => {
                    Self(refused.then_some(JsonRpcErrorCode::RejectedWithBatch))
                }
                JsonRpcCallDecision::MethodNotFound => {
                    Self(Some(JsonRpcErrorCode::MethodNotFound))
                }
                JsonRpcCallDecision::AuthenticationRequired => {
                    Self(Some(JsonRpcErrorCode::AuthenticationRequired))
                }
                JsonRpcCallDecision::PermissionDenied => {
                    Self(Some(JsonRpcErrorCode::PermissionDenied))
                }
            })
            .collect()
    }

    pub(super) fn of_identity_failure(error: &GatewayError) -> Self {
        Self(Some(match error {
            GatewayError::Unauthorized(_) => {
                JsonRpcErrorCode::AuthenticationRequired
            }
            GatewayError::Forbidden(_) => JsonRpcErrorCode::PermissionDenied,
            _ => JsonRpcErrorCode::Internal,
        }))
    }

    pub(super) fn error(self) -> Option<JsonRpcErrorCode> {
        self.0
    }

    /// Refused for itself, not only together with its batch.
    pub(super) fn is_refusal(self) -> bool {
        !matches!(self.0, None | Some(JsonRpcErrorCode::RejectedWithBatch))
    }

    pub(super) fn reason(self) -> &'static str {
        match self.0 {
            None => "ok",
            Some(JsonRpcErrorCode::MethodNotFound) => "method_not_found",
            Some(JsonRpcErrorCode::AuthenticationRequired) => {
                "authentication_required"
            }
            Some(JsonRpcErrorCode::PermissionDenied) => "permission_denied",
            Some(JsonRpcErrorCode::RejectedWithBatch) => "rejected_with_batch",
            Some(JsonRpcErrorCode::Internal) => "internal_error",
            Some(_) => "invalid_request",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self.0 {
            None => "allowed",
            Some(_) => "denied",
        }
    }
}
