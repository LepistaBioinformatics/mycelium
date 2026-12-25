use crate::domain::dtos::rate_limit::{
    applicable_limits::ApplicableLimits, consume_request::ConsumeRequest,
    gcra_parameters::GcraParameters, lock_request::LockRequest,
    rate_limit_key::RateLimitKey, rate_limit_key_context::RateLimitKeyContext,
    rate_limit_mode::RateLimitMode, request_weight::RequestWeight,
};

/// Turns the applicable limits into keyed locks. A lock is enforced only in
/// enforce mode and only when its policy is not shadow.
pub fn build_consume_request(
    limits: &ApplicableLimits,
    context: &RateLimitKeyContext,
    mode: RateLimitMode,
    weight: RequestWeight,
) -> ConsumeRequest {
    let enforce_mode = mode == RateLimitMode::Enforce;

    ConsumeRequest::new(
        limits
            .iter()
            .map(|limit| LockRequest {
                key: RateLimitKey::build(context, limit.scope, &limit.policy),
                gcra: GcraParameters::from_policy(&limit.policy, weight),
                enforced: enforce_mode && !limit.policy.shadow,
                scope: limit.scope,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::rate_limit::{
        applicable_limit::ApplicableLimit,
        limit_scope::LimitScope,
        rate_limit_key_prefix::RateLimitKeyPrefix,
        rate_limit_policy::{RateLimitPolicy, RateLimitPolicyConfig},
        rate_limit_subject::RateLimitSubject,
        subject_hashing_key::SubjectHashingKey,
        subject_tag::SubjectTag,
    };
    use uuid::Uuid;

    fn policy(shadow: bool) -> RateLimitPolicy {
        RateLimitPolicy::try_from(RateLimitPolicyConfig {
            requests: 10,
            period_secs: 60,
            burst: None,
            shadow,
        })
        .unwrap()
    }

    fn context() -> RateLimitKeyContext {
        RateLimitKeyContext {
            prefix: RateLimitKeyPrefix::default(),
            subject_tag: SubjectTag::compute(
                &SubjectHashingKey::new(1, [1; 32]),
                &RateLimitSubject::Account(Uuid::nil()),
            )
            .unwrap(),
            key_version: 1,
            service_name: "svc".into(),
            route: None,
        }
    }

    fn limits(shadow: bool) -> ApplicableLimits {
        ApplicableLimits::new(vec![ApplicableLimit {
            scope: LimitScope::Service,
            policy: policy(shadow),
        }])
    }

    #[test]
    fn enforce_mode_enforces_enforcing_policies() {
        let request = build_consume_request(
            &limits(false),
            &context(),
            RateLimitMode::Enforce,
            RequestWeight::ONE,
        );

        assert!(request.locks()[0].enforced);
    }

    #[test]
    fn global_shadow_mode_enforces_nothing() {
        let request = build_consume_request(
            &limits(false),
            &context(),
            RateLimitMode::Shadow,
            RequestWeight::ONE,
        );

        assert!(!request.locks()[0].enforced);
    }

    #[test]
    fn a_shadow_policy_enforces_nothing_even_in_enforce_mode() {
        let request = build_consume_request(
            &limits(true),
            &context(),
            RateLimitMode::Enforce,
            RequestWeight::ONE,
        );

        assert!(!request.locks()[0].enforced);
    }
}
