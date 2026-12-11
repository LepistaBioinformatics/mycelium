/// Where a verdict came from, for metrics and access logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateLimitDecisionSource {
    Backend,
    DenyCache,
    Fallback,
}

impl RateLimitDecisionSource {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Backend => "backend",
            Self::DenyCache => "deny_cache",
            Self::Fallback => "fallback",
        }
    }
}
