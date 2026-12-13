use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// Consecutive backend failures that open the breaker.
pub(crate) const FAILURES_TO_OPEN: u32 = 5;

/// How long the breaker stays open before letting one probe through.
pub(crate) const OPEN_DURATION: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BreakerState {
    Closed {
        failures: u32,
    },
    Open {
        until: Instant,
    },
    /// One probe is admitted; another is admitted once `retry_at` passes, so
    /// a probe that never reports cannot keep the breaker shut forever.
    HalfOpen {
        retry_at: Instant,
    },
}

/// Whether the backend may be called for this request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admission {
    Allowed,
    Rejected,
}

/// Stops calling a failing backend for a while, then probes it again.
#[derive(Debug)]
pub(crate) struct CircuitBreaker {
    state: Mutex<BreakerState>,
}

impl CircuitBreaker {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(BreakerState::Closed { failures: 0 }),
        }
    }

    pub(crate) fn admit(&self, now: Instant) -> Admission {
        let mut state = self.lock();

        match *state {
            BreakerState::Closed { .. } => Admission::Allowed,
            BreakerState::Open { until } => admit_after(&mut state, until, now),
            BreakerState::HalfOpen { retry_at } => {
                admit_after(&mut state, retry_at, now)
            }
        }
    }

    /// Returns the new state's label when the breaker changed state.
    pub(crate) fn record_success(&self) -> Option<&'static str> {
        let mut state = self.lock();

        match *state {
            BreakerState::Closed { failures: 0 } => None,
            BreakerState::Open { .. } => None,
            _ => {
                *state = BreakerState::Closed { failures: 0 };
                Some("closed")
            }
        }
    }

    /// Returns the new state's label when the breaker opened.
    pub(crate) fn record_failure(&self, now: Instant) -> Option<&'static str> {
        let mut state = self.lock();

        match *state {
            BreakerState::Closed { failures }
                if failures + 1 < FAILURES_TO_OPEN =>
            {
                *state = BreakerState::Closed {
                    failures: failures + 1,
                };
                None
            }
            BreakerState::Closed { .. } | BreakerState::HalfOpen { .. } => {
                *state = BreakerState::Open {
                    until: now + OPEN_DURATION,
                };
                Some("open")
            }
            BreakerState::Open { .. } => None,
        }
    }

    fn lock(&self) -> MutexGuard<'_, BreakerState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Before `ready_at` nothing passes; afterwards this call is the probe.
fn admit_after(
    state: &mut BreakerState,
    ready_at: Instant,
    now: Instant,
) -> Admission {
    match now < ready_at {
        true => Admission::Rejected,
        false => {
            *state = BreakerState::HalfOpen {
                retry_at: now + OPEN_DURATION,
            };
            Admission::Allowed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fail_n_times(breaker: &CircuitBreaker, now: Instant, times: u32) {
        for _ in 0..times {
            breaker.record_failure(now);
        }
    }

    #[test]
    fn opens_after_consecutive_failures() {
        let breaker = CircuitBreaker::new();
        let now = Instant::now();

        fail_n_times(&breaker, now, FAILURES_TO_OPEN - 1);
        assert_eq!(breaker.admit(now), Admission::Allowed);

        assert_eq!(breaker.record_failure(now), Some("open"));
        assert_eq!(breaker.admit(now), Admission::Rejected);
    }

    #[test]
    fn a_success_resets_the_failure_count() {
        let breaker = CircuitBreaker::new();
        let now = Instant::now();
        fail_n_times(&breaker, now, FAILURES_TO_OPEN - 1);
        breaker.record_success();

        fail_n_times(&breaker, now, FAILURES_TO_OPEN - 1);

        assert_eq!(breaker.admit(now), Admission::Allowed);
    }

    #[test]
    fn one_probe_after_the_open_window_then_success_closes() {
        let breaker = CircuitBreaker::new();
        let now = Instant::now();
        fail_n_times(&breaker, now, FAILURES_TO_OPEN);
        let later = now + OPEN_DURATION;

        assert_eq!(breaker.admit(later), Admission::Allowed);
        assert_eq!(breaker.admit(later), Admission::Rejected);
        assert_eq!(breaker.record_success(), Some("closed"));
        assert_eq!(breaker.admit(later), Admission::Allowed);
    }

    #[test]
    fn a_failed_probe_reopens_the_breaker() {
        let breaker = CircuitBreaker::new();
        let now = Instant::now();
        fail_n_times(&breaker, now, FAILURES_TO_OPEN);
        let later = now + OPEN_DURATION;
        breaker.admit(later);

        assert_eq!(breaker.record_failure(later), Some("open"));
        assert_eq!(breaker.admit(later), Admission::Rejected);
    }
}
