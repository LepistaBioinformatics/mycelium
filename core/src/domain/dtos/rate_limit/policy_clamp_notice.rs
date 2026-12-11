use super::limit_scope::LimitScope;

/// Boot warning: a declared policy was lowered by `api.rateLimit.max`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyClampNotice {
    pub scope: LimitScope,
    pub service: Option<String>,
    pub route_path: Option<String>,
}
