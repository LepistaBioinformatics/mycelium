use super::json_rpc_method_pattern::JsonRpcMethodPattern;
use crate::domain::dtos::security_group::SecurityGroup;

/// One line of a route's `jsonRpc.methods` list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonRpcMethodRule {
    pub pattern: JsonRpcMethodPattern,

    /// Without it the group of the route applies.
    pub group: Option<SecurityGroup>,
}
