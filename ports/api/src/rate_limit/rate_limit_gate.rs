use super::rate_limiter::RateLimiter;

use std::sync::Arc;

/// The rate limiter as app data. Without limits it is empty, and every check
/// is a single `None` test.
#[derive(Clone, Default)]
pub(crate) struct RateLimitGate(Option<Arc<RateLimiter>>);

impl RateLimitGate {
    pub(crate) fn disabled() -> Self {
        Self(None)
    }

    pub(crate) fn enabled(limiter: RateLimiter) -> Self {
        Self(Some(Arc::new(limiter)))
    }

    pub(crate) fn limiter(&self) -> Option<&RateLimiter> {
        self.0.as_deref()
    }
}
