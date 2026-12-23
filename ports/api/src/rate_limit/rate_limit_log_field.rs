/// Outcome of the rate limit check, carried in the request extensions so the
/// access log can show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RateLimitLogField(pub(crate) &'static str);
