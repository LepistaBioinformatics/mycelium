/// What happens to one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonRpcCallDecision {
    Allowed,
    MethodNotFound,
    AuthenticationRequired,
    PermissionDenied,
}
