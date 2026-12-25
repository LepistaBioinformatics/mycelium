use super::{
    json_rpc_method_pattern::JsonRpcMethodPattern,
    json_rpc_method_rule::JsonRpcMethodRule,
    json_rpc_method_rules::JsonRpcMethodRules,
    json_rpc_policy_config::{JsonRpcMethodRuleConfig, JsonRpcPolicyConfig},
    max_batch_size::MaxBatchSize,
    max_body_bytes::MaxBodyBytes,
};

use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The validated per-method policy of a JSON-RPC route.
///
/// The compiled rules are shared: routes are cloned on every request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "JsonRpcPolicyConfig", into = "JsonRpcPolicyConfig")]
pub struct JsonRpcPolicy {
    pub max_body_bytes: MaxBodyBytes,
    pub max_batch_size: MaxBatchSize,
    pub methods: Arc<JsonRpcMethodRules>,
}

impl TryFrom<JsonRpcPolicyConfig> for JsonRpcPolicy {
    type Error = String;

    fn try_from(config: JsonRpcPolicyConfig) -> Result<Self, Self::Error> {
        let rules = config
            .methods
            .into_iter()
            .map(rule_of)
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            max_body_bytes: config
                .max_body_bytes
                .map(MaxBodyBytes::try_from)
                .transpose()?
                .unwrap_or_default(),
            max_batch_size: config
                .max_batch_size
                .map(MaxBatchSize::try_from)
                .transpose()?
                .unwrap_or_default(),
            methods: Arc::new(JsonRpcMethodRules::try_from(rules)?),
        })
    }
}

fn rule_of(
    config: JsonRpcMethodRuleConfig,
) -> Result<JsonRpcMethodRule, String> {
    Ok(JsonRpcMethodRule {
        pattern: JsonRpcMethodPattern::try_from(config.method)?,
        group: config.group,
    })
}

impl From<JsonRpcPolicy> for JsonRpcPolicyConfig {
    fn from(policy: JsonRpcPolicy) -> Self {
        Self {
            max_batch_size: Some(policy.max_batch_size.value()),
            max_body_bytes: u32::try_from(policy.max_body_bytes.value()).ok(),
            methods: policy
                .methods
                .as_slice()
                .iter()
                .map(|rule| JsonRpcMethodRuleConfig {
                    method: rule.pattern.to_string(),
                    group: rule.group.clone(),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INLINE: &str = r#"
jsonRpc = { maxBatchSize = 20, maxBodyBytes = 1024, methods = [
  { method = "system.ping", group = "public" },
  { method = "user.get" },                       # inherits the route's
  { method = "user.*", group = { protectedByRoles = [{ slug = "user-manager", permission = "write" }] } },
  { method = "tools/*", securityGroup = "authenticated" },
] }
"#;

    #[derive(Debug, Deserialize, Serialize, PartialEq)]
    #[serde(rename_all = "camelCase")]
    struct Holder {
        json_rpc: JsonRpcPolicy,
    }

    #[test]
    fn reads_the_inline_form_and_round_trips() {
        let read: Holder = toml::from_str(INLINE).unwrap();

        assert_eq!(read.json_rpc.max_batch_size.value(), 20);
        assert_eq!(read.json_rpc.methods.as_slice().len(), 4);
        let written = toml::to_string(&read).unwrap();
        assert_eq!(toml::from_str::<Holder>(&written).unwrap(), read);
    }

    #[test]
    fn omitted_sizes_take_the_defaults() {
        let read: Holder =
            toml::from_str(r#"jsonRpc = { methods = [{ method = "*" }] }"#)
                .unwrap();

        assert_eq!(read.json_rpc.max_batch_size.value(), 50);
        assert_eq!(read.json_rpc.max_body_bytes.value(), 524_288);
    }

    #[test]
    fn mistakes_stop_the_parse() {
        for wrong in [
            r#"jsonRpc = {}"#,
            r#"jsonRpc = { methods = [], maxBatch = 1 }"#,
            r#"jsonRpc = { methods = [{ method = "a", grupo = "public" }] }"#,
            r#"jsonRpc = { methods = [{ method = "a*" }] }"#,
            r#"jsonRpc = { methods = [{ method = "a" }, { method = "a" }] }"#,
            r#"jsonRpc = { maxBatchSize = 0, methods = [] }"#,
            r#"jsonRpc = { maxBodyBytes = 4194305, methods = [] }"#,
        ] {
            assert!(toml::from_str::<Holder>(wrong).is_err(), "{wrong}");
        }
    }
}
