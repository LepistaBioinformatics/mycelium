use super::{
    rate_limit_metrics::RateLimitMetrics,
    resilient_rate_limit_store::ResilientRateLimitStore,
};

use myc_core::domain::dtos::rate_limit::rate_limit_mode::RateLimitHeadersMode;
use myc_core::{
    domain::dtos::rate_limit::{
        applicable_limits::ApplicableLimits, consume_outcome::ConsumeOutcome,
        consume_request::ConsumeRequest,
        rate_limit_decision_source::RateLimitDecisionSource,
        rate_limit_key_context::RateLimitKeyContext,
        rate_limit_keying::RateLimitKeying, rate_limit_mode::RateLimitMode,
        rate_limit_subject::RateLimitSubject,
        rate_limit_verdict::RateLimitVerdict, request_weight::RequestWeight,
        route_fingerprint::RouteFingerprint,
        subject_hashing_key::SubjectHashingKey, subject_tag::SubjectTag,
    },
    use_cases::gateway::rate_limit::{
        build_consume_request::build_consume_request,
        decide_rate_limit_verdict::decide_rate_limit_verdict,
    },
};
use mycelium_base::utils::errors::MappedErrors;
use opentelemetry::KeyValue;

/// Which route or service a decision belongs to, for keys and metrics.
pub(crate) struct RateLimitTarget {
    pub(crate) service_name: String,
    pub(crate) route_path: Option<String>,
    pub(crate) route: Option<RouteFingerprint>,
}

/// Facade the router uses: builds the keys, consumes, decides and records.
pub(crate) struct RateLimiter {
    mode: RateLimitMode,
    keying: RateLimitKeying,
    headers: RateLimitHeadersMode,
    hashing_key: SubjectHashingKey,
    store: ResilientRateLimitStore,
    metrics: RateLimitMetrics,
}

impl RateLimiter {
    pub(crate) fn new(
        mode: RateLimitMode,
        keying: RateLimitKeying,
        headers: RateLimitHeadersMode,
        hashing_key: SubjectHashingKey,
        store: ResilientRateLimitStore,
    ) -> Self {
        Self {
            mode,
            keying,
            headers,
            hashing_key,
            store,
            metrics: RateLimitMetrics::new(),
        }
    }

    pub(crate) fn headers_mode(&self) -> RateLimitHeadersMode {
        self.headers
    }

    /// `None` when no limit applies: nothing is consumed and nothing is sent
    /// to the backend.
    pub(crate) async fn check(
        &self,
        limits: &ApplicableLimits,
        subject: &RateLimitSubject,
        target: &RateLimitTarget,
        weight: RequestWeight,
    ) -> Result<Option<RateLimitVerdict>, MappedErrors> {
        if limits.is_empty() {
            return Ok(None);
        }

        let context = self.context_for(subject, target)?;
        let request: ConsumeRequest =
            build_consume_request(limits, &context, self.mode, weight);
        let decision = self.store.consume_with_source(&request).await?;
        self.record(target, &decision.outcome, decision.source);

        Ok(Some(decide_rate_limit_verdict(
            decision.outcome,
            decision.source,
        )))
    }

    fn context_for(
        &self,
        subject: &RateLimitSubject,
        target: &RateLimitTarget,
    ) -> Result<RateLimitKeyContext, MappedErrors> {
        Ok(RateLimitKeyContext {
            prefix: self.keying.key_prefix.clone(),
            subject_tag: SubjectTag::compute(&self.hashing_key, subject)?,
            key_version: self.hashing_key.version(),
            service_name: target.service_name.clone(),
            route: target.route.clone(),
        })
    }

    fn record(
        &self,
        target: &RateLimitTarget,
        outcome: &ConsumeOutcome,
        source: RateLimitDecisionSource,
    ) {
        for lock in outcome.locks() {
            let verdict = match (lock.step.allowed, lock.enforced) {
                (true, _) => "allowed",
                (false, true) => "limited",
                (false, false) => "shadow_limited",
            };
            self.metrics.record_decision(&[
                KeyValue::new("scope", lock.scope.label()),
                KeyValue::new("outcome", verdict),
                KeyValue::new("source", source.label()),
                KeyValue::new("service", target.service_name.clone()),
                KeyValue::new(
                    "route",
                    target.route_path.clone().unwrap_or_default(),
                ),
                KeyValue::new("backend", self.store.backend_name()),
            ]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rate_limit::{
        applied_rate_limit::AppliedRateLimit, enforce_verdict,
        rate_limit_fixtures::policy,
        resilient_rate_limit_store::ResilientRateLimitStore,
    };
    use actix_web::test::TestRequest;
    use myc_core::domain::dtos::rate_limit::{
        applicable_limit::ApplicableLimit, applicable_limits::ApplicableLimits,
        backend_timeout::BackendTimeout, limit_scope::LimitScope,
        rate_limit_resilience::RateLimitResilience,
        rate_limit_verdict::RateLimitVerdictKind,
    };
    use myc_http_tools::responses::GatewayError;
    use myc_mem_db::rate_limit::MemoryRateLimitStore;
    use std::sync::Arc;
    use uuid::Uuid;

    fn limiter(mode: RateLimitMode) -> RateLimiter {
        let resilience = RateLimitResilience {
            failure_mode: Default::default(),
            backend_timeout: BackendTimeout::default(),
        };
        RateLimiter::new(
            mode,
            RateLimitKeying::default(),
            RateLimitHeadersMode::Draft,
            SubjectHashingKey::new(1, [4; 32]),
            ResilientRateLimitStore::new(
                Arc::new(MemoryRateLimitStore::new()),
                &resilience,
            ),
        )
    }

    fn route_limit(requests: u32, burst: u32) -> ApplicableLimits {
        ApplicableLimits::new(vec![ApplicableLimit {
            scope: LimitScope::Route,
            policy: policy(requests, burst),
        }])
    }

    fn target() -> RateLimitTarget {
        RateLimitTarget {
            service_name: "svc".into(),
            route_path: Some("/export".into()),
            route: None,
        }
    }

    #[tokio::test]
    async fn the_call_over_the_burst_is_refused_with_wait_and_headers() {
        let limiter = limiter(RateLimitMode::Enforce);
        let subject = RateLimitSubject::Account(Uuid::from_u128(1));
        let limits = route_limit(2, 2);

        for _ in 0..2 {
            let verdict = limiter
                .check(&limits, &subject, &target(), RequestWeight::ONE)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(verdict.kind, RateLimitVerdictKind::Allowed);
        }
        let verdict = limiter
            .check(&limits, &subject, &target(), RequestWeight::ONE)
            .await
            .unwrap()
            .unwrap();
        let req = TestRequest::default().to_http_request();

        let refusal = enforce_verdict(
            &req,
            AppliedRateLimit {
                limits,
                verdict,
                headers: limiter.headers_mode(),
            },
        );

        match refusal {
            Err(GatewayError::TooManyRequests(rejection)) => {
                assert!(rejection.retry_after_secs() >= 1);
                assert!(!rejection.headers().is_empty());
            }
            Ok(_) => panic!("expected 429, got an allowed request"),
            Err(other) => panic!("expected 429, got {other}"),
        }
    }

    #[tokio::test]
    async fn shadow_mode_never_refuses() {
        let limiter = limiter(RateLimitMode::Shadow);
        let subject = RateLimitSubject::Account(Uuid::from_u128(2));
        let limits = route_limit(1, 1);

        for _ in 0..5 {
            let verdict = limiter
                .check(&limits, &subject, &target(), RequestWeight::ONE)
                .await
                .unwrap()
                .unwrap();
            assert_ne!(
                verdict.kind,
                RateLimitVerdictKind::Limited { retry_after_us: 0 }
            );
            assert!(!matches!(
                verdict.kind,
                RateLimitVerdictKind::Limited { .. }
            ));
        }
    }

    #[tokio::test]
    async fn no_limits_means_no_check_at_all() {
        let limiter = limiter(RateLimitMode::Enforce);

        let verdict = limiter
            .check(
                &ApplicableLimits::default(),
                &RateLimitSubject::Account(Uuid::nil()),
                &target(),
                RequestWeight::ONE,
            )
            .await
            .unwrap();

        assert!(verdict.is_none());
    }
}
