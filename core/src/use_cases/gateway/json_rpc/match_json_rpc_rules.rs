use crate::domain::dtos::{
    json_rpc::{
        json_rpc_envelope::JsonRpcEnvelope, json_rpc_policy::JsonRpcPolicy,
        matched_json_rpc_rule::MatchedJsonRpcRule,
    },
    security_group::SecurityGroup,
};

/// The rule of each call, in request order. `None` is a method with no rule.
pub fn match_json_rpc_rules<'a>(
    envelope: &JsonRpcEnvelope,
    policy: &'a JsonRpcPolicy,
    route_group: &'a SecurityGroup,
) -> Vec<Option<MatchedJsonRpcRule<'a>>> {
    envelope
        .calls()
        .iter()
        .map(|call| {
            policy.methods.rule_for(&call.method).map(|rule| {
                MatchedJsonRpcRule {
                    pattern: &rule.pattern,
                    group: rule.group.as_ref().unwrap_or(route_group),
                }
            })
        })
        .collect()
}
