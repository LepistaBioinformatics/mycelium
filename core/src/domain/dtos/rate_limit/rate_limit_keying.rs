use super::{
    ipv6_prefix_length::Ipv6PrefixLength,
    rate_limit_key_prefix::RateLimitKeyPrefix,
};

use serde::Serialize;
use utoipa::ToSchema;

/// How rate limit keys are named and how client IPs are grouped.
#[derive(Debug, Clone, Default, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitKeying {
    pub key_prefix: RateLimitKeyPrefix,
    pub ipv6_prefix_length: Ipv6PrefixLength,
}
