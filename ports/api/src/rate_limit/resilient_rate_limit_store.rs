use super::{
    circuit_breaker::{Admission, CircuitBreaker},
    deny_cache_verdicts::{denied_by_cache, remember_refusals},
    rate_limit_metrics::RateLimitMetrics,
};

use myc_core::domain::{
    dtos::{
        native_error_codes::NativeErrorCodes,
        rate_limit::{
            consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
            rate_limit_decision_source::RateLimitDecisionSource,
            rate_limit_mode::RateLimitFailureMode,
            rate_limit_resilience::RateLimitResilience,
        },
    },
    entities::RateLimitStore,
};
use myc_mem_db::rate_limit::{
    LocalDenyCache, MemoryRateLimitStore, MonotonicMicros,
};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// A decision and where it came from.
pub(crate) struct StoreDecision {
    pub(crate) outcome: ConsumeOutcome,
    pub(crate) source: RateLimitDecisionSource,
}

/// The primary store wrapped in its failure handling: short deny cache,
/// circuit breaker, timeout and the configured fallback.
///
/// Order: deny cache, breaker, timeout on the primary, then the fallback.
pub(crate) struct ResilientRateLimitStore {
    primary: Arc<dyn RateLimitStore>,
    fallback: MemoryRateLimitStore,
    deny_cache: LocalDenyCache,
    breaker: CircuitBreaker,
    clock: MonotonicMicros,
    timeout: Duration,
    failure_mode: RateLimitFailureMode,
    metrics: RateLimitMetrics,
}

impl ResilientRateLimitStore {
    pub(crate) fn new(
        primary: Arc<dyn RateLimitStore>,
        resilience: &RateLimitResilience,
    ) -> Self {
        Self {
            primary,
            fallback: MemoryRateLimitStore::new(),
            deny_cache: LocalDenyCache::new(),
            breaker: CircuitBreaker::new(),
            clock: MonotonicMicros::start(),
            timeout: Duration::from_millis(resilience.backend_timeout.millis()),
            failure_mode: resilience.failure_mode,
            metrics: RateLimitMetrics::new(),
        }
    }

    pub(crate) fn backend_name(&self) -> &'static str {
        self.primary.backend_name()
    }

    /// The decision together with where it came from, for the metrics.
    #[tracing::instrument(name = "resilient_rate_limit_consume", skip_all)]
    pub(crate) async fn consume_with_source(
        &self,
        request: &ConsumeRequest,
    ) -> Result<StoreDecision, MappedErrors> {
        if let Some(outcome) =
            denied_by_cache(&self.deny_cache, &self.clock, request)
        {
            return Ok(StoreDecision {
                outcome,
                source: RateLimitDecisionSource::DenyCache,
            });
        }

        match self.breaker.admit(Instant::now()) {
            Admission::Allowed => self.consume_on_primary(request).await,
            Admission::Rejected => self.consume_on_fallback(request).await,
        }
    }

    async fn consume_on_primary(
        &self,
        request: &ConsumeRequest,
    ) -> Result<StoreDecision, MappedErrors> {
        let started = Instant::now();
        let result =
            tokio::time::timeout(self.timeout, self.primary.consume(request))
                .await;
        let (label, answer) = match result {
            Ok(Ok(outcome)) => ("ok", Some(outcome)),
            Ok(Err(err)) => {
                tracing::warn!("Rate limit backend error: {err}");
                ("error", None)
            }
            Err(_) => ("timeout", None),
        };
        self.metrics.record_backend(
            self.backend_name(),
            label,
            started.elapsed().as_secs_f64(),
        );

        match answer {
            Some(outcome) => {
                self.note_success();
                remember_refusals(
                    &self.deny_cache,
                    &self.clock,
                    request,
                    &outcome,
                );
                Ok(StoreDecision {
                    outcome,
                    source: RateLimitDecisionSource::Backend,
                })
            }
            None => {
                self.note_failure();
                self.consume_on_fallback(request).await
            }
        }
    }

    async fn consume_on_fallback(
        &self,
        request: &ConsumeRequest,
    ) -> Result<StoreDecision, MappedErrors> {
        match self.failure_mode {
            RateLimitFailureMode::Open => {
                let outcome = self.fallback.consume(request).await?;

                Ok(StoreDecision {
                    outcome,
                    source: RateLimitDecisionSource::Fallback,
                })
            }
            RateLimitFailureMode::Closed => {
                Err(fetching_err("Rate limit backend unavailable")
                    .with_code(NativeErrorCodes::MYC00047))
            }
        }
    }

    fn note_success(&self) {
        if let Some(to) = self.breaker.record_success() {
            self.metrics
                .record_breaker_transition(self.backend_name(), to);
        }
    }

    fn note_failure(&self) {
        if let Some(to) = self.breaker.record_failure(Instant::now()) {
            tracing::warn!("Rate limit circuit breaker opened");
            self.metrics
                .record_breaker_transition(self.backend_name(), to);
        }
    }
}

/// The port: the use cases see only the outcome, never the resilience layers.
#[async_trait::async_trait]
impl RateLimitStore for ResilientRateLimitStore {
    async fn consume(
        &self,
        request: &ConsumeRequest,
    ) -> Result<ConsumeOutcome, MappedErrors> {
        self.consume_with_source(request)
            .await
            .map(|decision| decision.outcome)
    }

    fn backend_name(&self) -> &'static str {
        ResilientRateLimitStore::backend_name(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rate_limit::{
        circuit_breaker::FAILURES_TO_OPEN,
        rate_limit_fixtures::one_service_lock,
    };
    use myc_core::domain::dtos::rate_limit::backend_timeout::BackendTimeout;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Fails every call and counts them.
    struct FailingBackend(AtomicUsize);

    #[async_trait::async_trait]
    impl RateLimitStore for FailingBackend {
        async fn consume(
            &self,
            _request: &ConsumeRequest,
        ) -> Result<ConsumeOutcome, MappedErrors> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(fetching_err("backend down"))
        }

        fn backend_name(&self) -> &'static str {
            "test"
        }
    }

    fn resilience(mode: RateLimitFailureMode) -> RateLimitResilience {
        RateLimitResilience {
            failure_mode: mode,
            backend_timeout: BackendTimeout::default(),
        }
    }

    #[tokio::test]
    async fn open_mode_falls_back_to_the_local_limiter() {
        let store = ResilientRateLimitStore::new(
            Arc::new(FailingBackend(AtomicUsize::new(0))),
            &resilience(RateLimitFailureMode::Open),
        );

        let decision = store
            .consume_with_source(&one_service_lock())
            .await
            .unwrap();

        assert_eq!(decision.source, RateLimitDecisionSource::Fallback);
        assert!(decision.outcome.committed());
    }

    #[tokio::test]
    async fn closed_mode_answers_unavailable_with_the_native_code() {
        let store = ResilientRateLimitStore::new(
            Arc::new(FailingBackend(AtomicUsize::new(0))),
            &resilience(RateLimitFailureMode::Closed),
        );

        let err = store
            .consume_with_source(&one_service_lock())
            .await
            .err()
            .unwrap();

        assert!(err.has_str_code("MYC00047"));
    }

    #[tokio::test]
    async fn breaker_stops_calling_a_failing_backend() {
        let backend = Arc::new(FailingBackend(AtomicUsize::new(0)));
        let store = ResilientRateLimitStore::new(
            backend.clone(),
            &resilience(RateLimitFailureMode::Open),
        );

        for _ in 0..(FAILURES_TO_OPEN + 3) {
            store
                .consume_with_source(&one_service_lock())
                .await
                .unwrap();
        }

        assert_eq!(backend.0.load(Ordering::SeqCst), FAILURES_TO_OPEN as usize);
    }

    #[tokio::test]
    async fn a_refusal_is_remembered_and_served_without_the_backend() {
        let store = ResilientRateLimitStore::new(
            Arc::new(myc_mem_db::rate_limit::MemoryRateLimitStore::new()),
            &resilience(RateLimitFailureMode::Open),
        );
        let request = one_service_lock();
        // The first call spends the only token; the second is the first real
        // refusal, which the backend answers and the store remembers.
        store.consume_with_source(&request).await.unwrap();
        let refused = store.consume_with_source(&request).await.unwrap();
        assert_eq!(refused.source, RateLimitDecisionSource::Backend);

        let third = store.consume_with_source(&request).await.unwrap();

        assert_eq!(third.source, RateLimitDecisionSource::DenyCache);
        assert!(!third.outcome.committed());
    }

    fn one_lock_weighing(weight: u64) -> ConsumeRequest {
        let mut lock = one_service_lock().locks()[0].clone();
        lock.gcra.tolerance_us = lock.gcra.interval_us * 10;
        lock.gcra.cost_us = lock.gcra.interval_us * weight;

        ConsumeRequest::new(vec![lock])
    }

    /// A refused batch must not refuse a lighter request that still fits.
    #[tokio::test]
    async fn a_refused_weight_is_remembered_only_for_that_weight() {
        let store = ResilientRateLimitStore::new(
            Arc::new(myc_mem_db::rate_limit::MemoryRateLimitStore::new()),
            &resilience(RateLimitFailureMode::Open),
        );
        store
            .consume_with_source(&one_lock_weighing(5))
            .await
            .unwrap();
        store
            .consume_with_source(&one_lock_weighing(8))
            .await
            .unwrap();

        let again = store
            .consume_with_source(&one_lock_weighing(8))
            .await
            .unwrap();
        let single = store
            .consume_with_source(&one_lock_weighing(1))
            .await
            .unwrap();

        assert_eq!(again.source, RateLimitDecisionSource::DenyCache);
        assert_eq!(single.source, RateLimitDecisionSource::Backend);
        assert!(single.outcome.committed());
    }

    /// Answers only after `delay`, longer than the backend timeout.
    struct SlowBackend(std::time::Duration);

    #[async_trait::async_trait]
    impl RateLimitStore for SlowBackend {
        async fn consume(
            &self,
            _request: &ConsumeRequest,
        ) -> Result<ConsumeOutcome, MappedErrors> {
            tokio::time::sleep(self.0).await;
            Ok(ConsumeOutcome::new(vec![], true))
        }

        fn backend_name(&self) -> &'static str {
            "slow"
        }
    }

    fn millis(ms: u64) -> RateLimitResilience {
        RateLimitResilience {
            failure_mode: RateLimitFailureMode::Open,
            backend_timeout: BackendTimeout::try_from(ms).unwrap(),
        }
    }

    #[tokio::test]
    async fn a_backend_slower_than_the_timeout_falls_back() {
        let store = ResilientRateLimitStore::new(
            Arc::new(SlowBackend(std::time::Duration::from_secs(2))),
            &millis(20),
        );

        let decision = store
            .consume_with_source(&one_service_lock())
            .await
            .unwrap();

        assert_eq!(decision.source, RateLimitDecisionSource::Fallback);
    }

    #[tokio::test]
    async fn a_slow_backend_in_closed_mode_answers_unavailable() {
        let store = ResilientRateLimitStore::new(
            Arc::new(SlowBackend(std::time::Duration::from_secs(2))),
            &RateLimitResilience {
                failure_mode: RateLimitFailureMode::Closed,
                backend_timeout: BackendTimeout::try_from(20).unwrap(),
            },
        );

        let err = store
            .consume_with_source(&one_service_lock())
            .await
            .err()
            .unwrap();

        assert!(err.has_str_code("MYC00047"));
    }
}
