use myc_core::domain::dtos::rate_limit::{
    applicable_limit::ApplicableLimit, applicable_limits::ApplicableLimits,
    consume_outcome::ConsumeOutcome, limit_scope::LimitScope,
    rate_limit_mode::RateLimitHeadersMode,
};
use myc_http_tools::settings::{RATE_LIMIT_KEY, RATE_LIMIT_POLICY_KEY};

use actix_web::http::header::{HeaderName, HeaderValue};

/// The only place that knows the `draft-ietf-httpapi-ratelimit-headers` syntax.
///
/// One item per enforced limit. Shadow limits never show, so the client
/// cannot tell a shadow run apart.
pub(crate) fn format_rate_limit_headers(
    limits: &ApplicableLimits,
    outcome: &ConsumeOutcome,
    mode: RateLimitHeadersMode,
) -> Vec<(HeaderName, HeaderValue)> {
    if mode == RateLimitHeadersMode::None {
        return vec![];
    }

    let applied: Vec<(&ApplicableLimit, u32, u64)> = limits
        .iter()
        .zip(outcome.locks())
        .filter(|(_, lock)| lock.enforced)
        .map(|(limit, lock)| (limit, lock.step.remaining, lock.step.reset_us))
        .collect();

    if applied.is_empty() {
        return vec![];
    }

    let policy = join_items(applied.iter().map(|(limit, _, _)| {
        format!(
            "{name};q={requests};w={period}",
            name = quoted_name(limit.scope),
            requests = limit.policy.requests.value(),
            period = limit.policy.period_secs.value(),
        )
    }));
    let remaining = join_items(applied.iter().map(|(limit, remaining, _)| {
        format!("{name};a={remaining}", name = quoted_name(limit.scope))
    }));

    [
        header(RATE_LIMIT_POLICY_KEY, &policy),
        header(RATE_LIMIT_KEY, &remaining),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn quoted_name(scope: LimitScope) -> String {
    format!("\"myc-{}\"", scope.label().replace('_', "-"))
}

fn join_items(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<String>>().join(", ")
}

fn header(
    name: &'static str,
    value: &str,
) -> Option<(HeaderName, HeaderValue)> {
    Some((
        HeaderName::from_static(name),
        HeaderValue::from_str(value).ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use myc_core::domain::dtos::rate_limit::{
        consume_outcome::ConsumeOutcome,
        gcra_step::GcraStep,
        lock_outcome::LockOutcome,
        rate_limit_policy::{RateLimitPolicy, RateLimitPolicyConfig},
    };

    fn policy(requests: u32, shadow: bool) -> RateLimitPolicy {
        RateLimitPolicy::try_from(RateLimitPolicyConfig {
            requests,
            period_secs: 60,
            burst: None,
            shadow,
        })
        .unwrap()
    }

    fn lock(enforced: bool, remaining: u32) -> LockOutcome {
        LockOutcome {
            scope: LimitScope::Route,
            step: GcraStep {
                allowed: true,
                new_tat_us: 0,
                retry_after_us: 0,
                remaining,
                reset_us: 1,
            },
            enforced,
        }
    }

    fn limits(items: Vec<(LimitScope, RateLimitPolicy)>) -> ApplicableLimits {
        ApplicableLimits::new(
            items
                .into_iter()
                .map(|(scope, policy)| ApplicableLimit { scope, policy })
                .collect(),
        )
    }

    fn values(headers: &[(HeaderName, HeaderValue)]) -> Vec<String> {
        headers
            .iter()
            .map(|(_, value)| value.to_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn one_item_per_enforced_limit_with_policy_and_remaining() {
        let headers = format_rate_limit_headers(
            &limits(vec![
                (LimitScope::Route, policy(100, false)),
                (LimitScope::Service, policy(300, false)),
            ]),
            &ConsumeOutcome::new(vec![lock(true, 37), lock(true, 212)], true),
            RateLimitHeadersMode::Draft,
        );

        assert_eq!(
            values(&headers),
            vec![
                "\"myc-route\";q=100;w=60, \"myc-service\";q=300;w=60"
                    .to_string(),
                "\"myc-route\";a=37, \"myc-service\";a=212".to_string(),
            ]
        );
    }

    #[test]
    fn shadow_limits_are_not_shown() {
        let headers = format_rate_limit_headers(
            &limits(vec![
                (LimitScope::Route, policy(100, false)),
                (LimitScope::Service, policy(300, true)),
            ]),
            &ConsumeOutcome::new(vec![lock(true, 5), lock(false, 9)], true),
            RateLimitHeadersMode::Draft,
        );

        assert_eq!(values(&headers)[1], "\"myc-route\";a=5");
    }

    #[test]
    fn nothing_is_emitted_without_enforced_limits() {
        let headers = format_rate_limit_headers(
            &limits(vec![(LimitScope::Service, policy(300, true))]),
            &ConsumeOutcome::new(vec![lock(false, 9)], true),
            RateLimitHeadersMode::Draft,
        );

        assert!(headers.is_empty());
    }

    #[test]
    fn none_mode_emits_nothing() {
        let headers = format_rate_limit_headers(
            &limits(vec![(LimitScope::Route, policy(100, false))]),
            &ConsumeOutcome::new(vec![lock(true, 3)], true),
            RateLimitHeadersMode::None,
        );

        assert!(headers.is_empty());
    }
}
