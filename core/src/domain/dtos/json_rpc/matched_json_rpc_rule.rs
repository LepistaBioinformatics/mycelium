use super::json_rpc_method_pattern::JsonRpcMethodPattern;
use crate::domain::dtos::security_group::SecurityGroup;

/// The rule that decides one call, with the group in effect for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchedJsonRpcRule<'a> {
    pub pattern: &'a JsonRpcMethodPattern,
    pub group: &'a SecurityGroup,
}
