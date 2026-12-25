use super::{
    monotonic_micros::MonotonicMicros,
    per_entry_expiry::{PerEntryExpiry, TimedValue},
    subject_lock_stripes::{subject_tag_of, SubjectLockStripes},
};

use async_trait::async_trait;
use moka::sync::Cache;
use myc_core::domain::{
    dtos::rate_limit::{
        consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
        tat_write::TatWrite,
    },
    entities::RateLimitStore,
};
use myc_core::use_cases::gateway::rate_limit::{
    evaluate_consume_request::evaluate_consume_request,
    plan_tat_writes::plan_tat_writes,
};
use mycelium_base::utils::errors::MappedErrors;
use std::time::Duration;

/// Upper bound on distinct rate limit keys held in memory.
pub const MEMORY_STATE_CAPACITY: u64 = 1_000_000;

/// In-process rate limit store. Primary in standalone mode and emergency
/// limiter in the other modes. Counts reset when the process restarts.
pub struct MemoryRateLimitStore {
    states: Cache<String, TimedValue<u64>>,
    stripes: SubjectLockStripes,
    clock: MonotonicMicros,
}

impl MemoryRateLimitStore {
    pub fn new() -> Self {
        Self {
            states: Cache::builder()
                .max_capacity(MEMORY_STATE_CAPACITY)
                .expire_after(PerEntryExpiry)
                .build(),
            stripes: SubjectLockStripes::new(),
            clock: MonotonicMicros::start(),
        }
    }

    fn consume_locked(&self, request: &ConsumeRequest) -> ConsumeOutcome {
        let now_us = self.clock.now_us();
        let stored: Vec<Option<u64>> = request
            .locks()
            .iter()
            .map(|lock| self.states.get(lock.key.value()).map(|e| e.value))
            .collect();
        let outcome = evaluate_consume_request(request, &stored, now_us);

        self.write_all(plan_tat_writes(request, &outcome));
        outcome
    }

    fn write_all(&self, writes: Vec<TatWrite>) {
        for write in writes {
            self.states.insert(
                write.key.value().to_string(),
                TimedValue {
                    value: write.new_tat_us,
                    ttl: Duration::from_micros(write.reset_us),
                },
            );
        }
    }
}

impl Default for MemoryRateLimitStore {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl RateLimitStore for MemoryRateLimitStore {
    #[tracing::instrument(name = "memory_rate_limit_consume", skip_all)]
    async fn consume(
        &self,
        request: &ConsumeRequest,
    ) -> Result<ConsumeOutcome, MappedErrors> {
        let Some(first) = request.locks().first() else {
            return Ok(ConsumeOutcome::new(vec![], true));
        };
        let _stripe = self.stripes.lock_for(subject_tag_of(first.key.value()));

        Ok(self.consume_locked(request))
    }

    fn backend_name(&self) -> &'static str {
        "memory"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myc_core::domain::dtos::rate_limit::request_weight::RequestWeight;
    use myc_core::domain::dtos::rate_limit::{
        applicable_limit::ApplicableLimit,
        applicable_limits::ApplicableLimits,
        limit_scope::LimitScope,
        rate_limit_key_context::RateLimitKeyContext,
        rate_limit_key_prefix::RateLimitKeyPrefix,
        rate_limit_mode::RateLimitMode,
        rate_limit_policy::{RateLimitPolicy, RateLimitPolicyConfig},
        rate_limit_subject::RateLimitSubject,
        subject_hashing_key::SubjectHashingKey,
        subject_tag::SubjectTag,
    };
    use myc_core::use_cases::gateway::rate_limit::build_consume_request::build_consume_request;
    use std::sync::Arc;
    use uuid::Uuid;

    fn policy(requests: u32, burst: u32, shadow: bool) -> RateLimitPolicy {
        RateLimitPolicy::try_from(RateLimitPolicyConfig {
            requests,
            period_secs: 60,
            burst: Some(burst),
            shadow,
        })
        .unwrap()
    }

    fn context(account: Uuid) -> RateLimitKeyContext {
        let key = SubjectHashingKey::new(1, [7; 32]);

        RateLimitKeyContext {
            prefix: RateLimitKeyPrefix::default(),
            subject_tag: SubjectTag::compute(
                &key,
                &RateLimitSubject::Account(account),
            )
            .unwrap(),
            key_version: 1,
            service_name: "svc".into(),
            route: None,
        }
    }

    fn request(
        account: Uuid,
        limits: Vec<(LimitScope, RateLimitPolicy)>,
    ) -> ConsumeRequest {
        let applicable = ApplicableLimits::new(
            limits
                .into_iter()
                .map(|(scope, policy)| ApplicableLimit { scope, policy })
                .collect(),
        );

        build_consume_request(
            &applicable,
            &context(account),
            RateLimitMode::Enforce,
            RequestWeight::ONE,
        )
    }

    #[tokio::test]
    async fn burst_passes_then_refuses() {
        let store = MemoryRateLimitStore::new();
        let account = Uuid::new_v4();
        let req =
            request(account, vec![(LimitScope::Service, policy(60, 2, false))]);

        let first = store.consume(&req).await.unwrap();
        let second = store.consume(&req).await.unwrap();
        let third = store.consume(&req).await.unwrap();

        assert!(first.committed() && second.committed());
        assert!(!third.committed());
        assert!(!third.locks()[0].step.allowed);
    }

    #[tokio::test]
    async fn a_refusal_by_one_lock_spends_nothing_on_the_other() {
        let store = MemoryRateLimitStore::new();
        let account = Uuid::new_v4();
        let req = request(
            account,
            vec![
                (LimitScope::Route, policy(60, 1, false)),
                (LimitScope::Service, policy(300, 300, false)),
            ],
        );
        store.consume(&req).await.unwrap();
        let service_key = req.locks()[1].key.value().to_string();
        let before = store.states.get(&service_key).map(|e| e.value);

        let refused = store.consume(&req).await.unwrap();
        let after = store.states.get(&service_key).map(|e| e.value);

        assert!(!refused.committed());
        assert_eq!(before, after);
    }

    #[tokio::test]
    async fn shadow_lock_never_blocks_and_is_not_written_when_refusing() {
        let store = MemoryRateLimitStore::new();
        let account = Uuid::new_v4();
        let req = request(
            account,
            vec![
                (LimitScope::Service, policy(300, 300, false)),
                (LimitScope::Route, policy(1, 1, true)),
            ],
        );
        store.consume(&req).await.unwrap();

        let second = store.consume(&req).await.unwrap();

        assert!(second.committed());
        assert!(!second.locks()[1].step.allowed);
    }

    #[tokio::test]
    async fn concurrent_callers_get_exactly_the_burst() {
        let store = Arc::new(MemoryRateLimitStore::new());
        let req = Arc::new(request(
            Uuid::new_v4(),
            vec![(LimitScope::Service, policy(6000, 50, false))],
        ));
        let mut tasks = Vec::new();
        for _ in 0..64 {
            let store = Arc::clone(&store);
            let req = Arc::clone(&req);
            tasks.push(tokio::spawn(async move {
                store.consume(&req).await.unwrap().committed()
            }));
        }
        let mut allowed = 0;
        for task in tasks {
            if task.await.unwrap() {
                allowed += 1;
            }
        }

        assert_eq!(allowed, 50);
    }
}
