//! Shared builders for the rate limit unit tests.

use myc_core::domain::dtos::rate_limit::request_weight::RequestWeight;
use myc_core::domain::dtos::rate_limit::{
    applicable_limit::ApplicableLimit,
    applicable_limits::ApplicableLimits,
    consume_request::ConsumeRequest,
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
use uuid::Uuid;

/// `requests` per 60 seconds with a burst of `burst`.
pub(crate) fn policy(requests: u32, burst: u32) -> RateLimitPolicy {
    RateLimitPolicy::try_from(RateLimitPolicyConfig {
        requests,
        period_secs: 60,
        burst: Some(burst),
        shadow: false,
    })
    .unwrap()
}

/// One enforced service lock for a fixed account: the simplest decision.
pub(crate) fn one_service_lock() -> ConsumeRequest {
    let key = SubjectHashingKey::new(1, [3; 32]);
    let context = RateLimitKeyContext {
        prefix: RateLimitKeyPrefix::default(),
        subject_tag: SubjectTag::compute(
            &key,
            &RateLimitSubject::Account(Uuid::nil()),
        )
        .unwrap(),
        key_version: 1,
        service_name: "svc".into(),
        route: None,
    };
    let limits = ApplicableLimits::new(vec![ApplicableLimit {
        scope: LimitScope::Service,
        policy: policy(60, 1),
    }]);

    build_consume_request(
        &limits,
        &context,
        RateLimitMode::Enforce,
        RequestWeight::ONE,
    )
}
