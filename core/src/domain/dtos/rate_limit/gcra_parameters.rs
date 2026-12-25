use super::{
    gcra_step::GcraStep, rate_limit_policy::RateLimitPolicy,
    request_weight::RequestWeight,
};

/// GCRA parameters in microseconds: emission interval, burst tolerance and
/// the cost of the request being decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GcraParameters {
    pub interval_us: u64,
    pub tolerance_us: u64,
    pub cost_us: u64,
}

impl GcraParameters {
    pub fn from_policy(
        policy: &RateLimitPolicy,
        weight: RequestWeight,
    ) -> Self {
        let interval_us = policy.rate_micros();

        Self {
            interval_us,
            tolerance_us: interval_us
                .saturating_mul(u64::from(policy.burst.value())),
            cost_us: interval_us.saturating_mul(u64::from(weight.value())),
        }
    }

    /// How many requests this decision counts for.
    pub fn weight(&self) -> u64 {
        self.cost_us.checked_div(self.interval_us).unwrap_or(1)
    }

    /// Evaluates one request at `now_us` against the stored TAT.
    pub fn evaluate(
        &self,
        now_us: u64,
        stored_tat_us: Option<u64>,
    ) -> GcraStep {
        let tat = stored_tat_us.unwrap_or(0).max(now_us);
        let new_tat = tat.saturating_add(self.cost_us);
        let allow_at = new_tat.saturating_sub(self.tolerance_us);

        match now_us < allow_at {
            true => GcraStep {
                allowed: false,
                new_tat_us: tat,
                retry_after_us: allow_at - now_us,
                remaining: 0,
                reset_us: tat - now_us,
            },
            false => GcraStep {
                allowed: true,
                new_tat_us: new_tat,
                retry_after_us: 0,
                remaining: self.remaining_after(new_tat - now_us),
                reset_us: new_tat - now_us,
            },
        }
    }

    fn remaining_after(&self, used_us: u64) -> u32 {
        let spare = self.tolerance_us.saturating_sub(used_us);

        u32::try_from(spare / self.interval_us).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(interval_us: u64, burst: u64) -> GcraParameters {
        GcraParameters {
            interval_us,
            tolerance_us: interval_us * burst,
            cost_us: interval_us,
        }
    }

    #[test]
    fn burst_passes_instantly_and_the_next_one_is_refused() {
        let gcra = params(100_000, 10);
        let mut tat = None;
        for _ in 0..10 {
            let step = gcra.evaluate(0, tat);
            assert!(step.allowed);
            tat = Some(step.new_tat_us);
        }

        let refused = gcra.evaluate(0, tat);

        assert!(!refused.allowed);
        assert_eq!(refused.retry_after_us, 100_000);
    }

    #[test]
    fn refusal_does_not_move_the_tat() {
        let gcra = params(100_000, 1);
        let first = gcra.evaluate(0, None);

        let refused = gcra.evaluate(50_000, Some(first.new_tat_us));

        assert!(!refused.allowed);
        assert_eq!(refused.new_tat_us, first.new_tat_us);
        assert_eq!(refused.retry_after_us, 50_000);
    }

    #[test]
    fn remaining_counts_down_to_zero() {
        let gcra = params(100_000, 3);
        let first = gcra.evaluate(0, None);
        let second = gcra.evaluate(0, Some(first.new_tat_us));
        let third = gcra.evaluate(0, Some(second.new_tat_us));

        assert_eq!(first.remaining, 2);
        assert_eq!(second.remaining, 1);
        assert_eq!(third.remaining, 0);
    }

    #[test]
    fn no_double_burst_at_the_window_edge() {
        let gcra = params(100_000, 10);
        let mut tat = None;
        for _ in 0..10 {
            let step = gcra.evaluate(999_000, tat);
            tat = Some(step.new_tat_us);
        }

        let at_edge = gcra.evaluate(1_001_000, tat);

        assert!(!at_edge.allowed);
    }

    #[test]
    fn calls_spaced_exactly_one_interval_all_pass_with_burst_one() {
        let gcra = params(100_000, 1);
        let mut tat = None;
        for call in 0..50u64 {
            let step = gcra.evaluate(call * 100_000, tat);
            assert!(step.allowed, "call {call} must pass");
            tat = Some(step.new_tat_us);
        }
    }

    #[test]
    fn a_call_one_microsecond_early_is_refused_with_burst_one() {
        let gcra = params(100_000, 1);
        let first = gcra.evaluate(0, None);

        let early = gcra.evaluate(99_999, Some(first.new_tat_us));

        assert!(!early.allowed);
    }

    #[test]
    fn a_weight_spends_that_many_units_at_once() {
        let gcra = GcraParameters {
            cost_us: 500_000,
            ..params(100_000, 10)
        };

        let first = gcra.evaluate(0, None);
        let second = gcra.evaluate(0, Some(first.new_tat_us));
        let third = gcra.evaluate(0, Some(second.new_tat_us));

        assert_eq!((first.allowed, first.remaining), (true, 5));
        assert_eq!((second.allowed, second.remaining), (true, 0));
        assert!(!third.allowed);
        assert_eq!(gcra.weight(), 5);
    }

    /// Any window of `period` contains at most `requests + burst` passes.
    #[test]
    fn no_window_admits_more_than_requests_plus_burst() {
        let requests = 5u64;
        let burst = 3u64;
        let period_us = 1_000_000u64;
        let gcra = GcraParameters::from_policy(&RateLimitPolicy::try_from(
            crate::domain::dtos::rate_limit::rate_limit_policy::RateLimitPolicyConfig {
                requests: requests as u32,
                period_secs: 1,
                burst: Some(burst as u32),
                shadow: false,
            },
        )
        .unwrap(), RequestWeight::ONE);
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut now = 0u64;
        let mut passes = Vec::new();
        let mut tat = None;
        for _ in 0..2_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            now += seed % 40_000;
            let step = gcra.evaluate(now, tat);
            if step.allowed {
                tat = Some(step.new_tat_us);
                passes.push(now);
            }
        }
        for (index, &start) in passes.iter().enumerate() {
            let in_window = passes[index..]
                .iter()
                .take_while(|&&time| time < start + period_us)
                .count() as u64;
            assert!(
                in_window <= requests + burst,
                "{in_window} passes in one window"
            );
        }
    }
}
