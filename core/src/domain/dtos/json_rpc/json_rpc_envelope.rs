use super::json_rpc_call::JsonRpcCall;
use crate::domain::dtos::rate_limit::request_weight::RequestWeight;

use std::num::NonZeroU32;

/// The calls of one request body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonRpcEnvelope {
    Single(JsonRpcCall),

    /// Never empty.
    Batch(Vec<JsonRpcCall>),
}

impl JsonRpcEnvelope {
    pub fn calls(&self) -> &[JsonRpcCall] {
        match self {
            Self::Single(call) => std::slice::from_ref(call),
            Self::Batch(calls) => calls,
        }
    }

    /// What the request costs on the rate limiter: one per call.
    pub fn weight(&self) -> RequestWeight {
        u32::try_from(self.calls().len())
            .ok()
            .and_then(NonZeroU32::new)
            .map_or(RequestWeight::ONE, RequestWeight::new)
    }
}
