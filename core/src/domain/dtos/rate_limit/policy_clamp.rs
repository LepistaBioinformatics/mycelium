use super::{burst_size::BurstSize, rate_limit_policy::RateLimitPolicy};

impl RateLimitPolicy {
    /// Applies a ceiling: the slower rate wins and the smaller burst wins.
    ///
    /// Returns the clamped policy and whether anything was lowered.
    pub fn clamped_to(&self, ceiling: &RateLimitPolicy) -> (Self, bool) {
        let rate_lowered = self.rate_micros() < ceiling.rate_micros();
        let (requests, period_secs) = match rate_lowered {
            true => (ceiling.requests, ceiling.period_secs),
            false => (self.requests, self.period_secs),
        };
        let burst_value = self.burst.value().min(ceiling.burst.value());
        let burst_lowered = burst_value < self.burst.value();
        let policy = Self {
            requests,
            period_secs,
            burst: BurstSize::saturating_new(burst_value, requests.value()),
            shadow: self.shadow,
        };

        (policy, rate_lowered || burst_lowered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::rate_limit::rate_limit_policy::RateLimitPolicyConfig;

    fn policy(requests: u32, period_secs: u32, burst: u32) -> RateLimitPolicy {
        RateLimitPolicy::try_from(RateLimitPolicyConfig {
            requests,
            period_secs,
            burst: Some(burst),
            shadow: false,
        })
        .unwrap()
    }

    #[test]
    fn a_faster_rate_is_lowered_to_the_ceiling() {
        let ceiling = policy(1000, 60, 1000);
        let (clamped, lowered) = policy(100, 1, 100).clamped_to(&ceiling);

        assert_eq!(
            (clamped.requests.value(), clamped.period_secs.value()),
            (1000, 60)
        );
        assert!(lowered);
    }

    #[test]
    fn a_policy_under_the_ceiling_is_kept() {
        let ceiling = policy(1000, 60, 1000);
        let (kept, lowered) = policy(100, 60, 50).clamped_to(&ceiling);

        assert_eq!(kept, policy(100, 60, 50));
        assert!(!lowered);
    }

    #[test]
    fn rate_and_burst_are_lowered_separately() {
        let ceiling = policy(1000, 60, 5);
        let (clamped, lowered) = policy(100, 60, 50).clamped_to(&ceiling);

        assert_eq!(clamped.requests.value(), 100);
        assert_eq!(clamped.burst.value(), 5);
        assert!(lowered);
    }
}
