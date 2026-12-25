use crate::domain::dtos::security_group::SecurityGroup;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The `jsonRpc` block of a route, as written in the configuration.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JsonRpcPolicyConfig {
    /// Calls per batch, 1 to 1000 (default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_batch_size: Option<u32>,

    /// Body size in bytes, 1 to 4194304 (default 524288).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_body_bytes: Option<u32>,

    pub methods: Vec<JsonRpcMethodRuleConfig>,
}

/// One entry of `jsonRpc.methods`.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JsonRpcMethodRuleConfig {
    /// An exact name, a prefix such as `user.*`, or `*`.
    pub method: String,

    /// Without it the group of the route applies.
    #[serde(
        default,
        alias = "securityGroup",
        skip_serializing_if = "Option::is_none"
    )]
    pub group: Option<SecurityGroup>,
}
