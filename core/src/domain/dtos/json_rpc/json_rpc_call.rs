use super::{
    json_rpc_method_name::JsonRpcMethodName,
    json_rpc_request_id::JsonRpcRequestId,
};

/// What the gateway keeps of one call. `params` is checked and dropped: the
/// received bytes are forwarded, never rebuilt from this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonRpcCall {
    pub method: JsonRpcMethodName,

    /// `None` is a notification: the client wants no answer.
    pub id: Option<JsonRpcRequestId>,
}
