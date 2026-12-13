use actix_web::http::header::{HeaderName, HeaderValue};

/// Data of a `429 Too Many Requests`: the wait and the quota headers.
#[derive(Debug, Clone)]
pub struct RateLimitRejection {
    retry_after_secs: u64,
    headers: Vec<(HeaderName, HeaderValue)>,
}

impl RateLimitRejection {
    /// Rounds the wait up to whole seconds and never reports zero, so a
    /// client that honours `Retry-After` never retries immediately.
    pub fn from_micros(
        retry_after_us: u64,
        headers: Vec<(HeaderName, HeaderValue)>,
    ) -> Self {
        Self {
            retry_after_secs: retry_after_us.div_ceil(1_000_000).max(1),
            headers,
        }
    }

    pub fn retry_after_secs(&self) -> u64 {
        self.retry_after_secs
    }

    pub fn headers(&self) -> &[(HeaderName, HeaderValue)] {
        &self.headers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_is_rounded_up_and_never_zero() {
        assert_eq!(
            RateLimitRejection::from_micros(0, vec![]).retry_after_secs(),
            1
        );
        assert_eq!(
            RateLimitRejection::from_micros(1, vec![]).retry_after_secs(),
            1
        );
        assert_eq!(
            RateLimitRejection::from_micros(1_000_001, vec![])
                .retry_after_secs(),
            2
        );
    }
}
