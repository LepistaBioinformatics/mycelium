use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Global rate limit mode. `Shadow` measures every limit but never rejects.
#[derive(
    Debug, Clone, Copy, Default, Serialize, Deserialize, ToSchema, PartialEq, Eq,
)]
#[serde(rename_all = "lowercase")]
pub enum RateLimitMode {
    #[default]
    Enforce,
    Shadow,
}

/// What happens when the rate limit backend cannot answer in time.
#[derive(
    Debug, Clone, Copy, Default, Serialize, Deserialize, ToSchema, PartialEq, Eq,
)]
#[serde(rename_all = "lowercase")]
pub enum RateLimitFailureMode {
    /// Fall back to the local in-memory limiter and let the request through.
    #[default]
    Open,
    /// Answer 503 (`MYC00047`) instead of guessing.
    Closed,
}

/// Whether the `RateLimit-Policy` and `RateLimit` headers are emitted.
#[derive(
    Debug, Clone, Copy, Default, Serialize, Deserialize, ToSchema, PartialEq, Eq,
)]
#[serde(rename_all = "lowercase")]
pub enum RateLimitHeadersMode {
    #[default]
    Draft,
    None,
}
