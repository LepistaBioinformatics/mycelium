use crate::rate_limit::{allowed_headers, AppliedRateLimit};

use actix_web::{http::StatusCode, HttpResponseBuilder};

/// Step 12: the `RateLimit*` headers of a response that was not refused.
///
/// `append_header` keeps any `RateLimit*` the downstream already sent. 3xx
/// responses carry none, as the draft advises against them on redirects.
pub(super) fn attach_rate_limit_headers(
    builder: &mut HttpResponseBuilder,
    status: StatusCode,
    applied: Option<&AppliedRateLimit>,
) {
    if status.is_redirection() {
        return;
    }
    let Some(applied) = applied else {
        return;
    };

    for (name, value) in allowed_headers(applied) {
        builder.append_header((name, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rate_limit::{rate_limit_fixtures::policy, AppliedRateLimit};
    use actix_web::HttpResponse;
    use myc_core::domain::dtos::rate_limit::{
        applicable_limit::ApplicableLimit,
        applicable_limits::ApplicableLimits,
        consume_outcome::ConsumeOutcome,
        gcra_step::GcraStep,
        limit_scope::LimitScope,
        lock_outcome::LockOutcome,
        rate_limit_decision_source::RateLimitDecisionSource,
        rate_limit_mode::RateLimitHeadersMode,
        rate_limit_verdict::{RateLimitVerdict, RateLimitVerdictKind},
    };

    fn applied(headers: RateLimitHeadersMode) -> AppliedRateLimit {
        AppliedRateLimit {
            limits: ApplicableLimits::new(vec![ApplicableLimit {
                scope: LimitScope::Route,
                policy: policy(10, 10),
            }]),
            verdict: RateLimitVerdict {
                kind: RateLimitVerdictKind::Allowed,
                locks: ConsumeOutcome::new(
                    vec![LockOutcome {
                        scope: LimitScope::Route,
                        step: GcraStep {
                            allowed: true,
                            new_tat_us: 0,
                            retry_after_us: 0,
                            remaining: 7,
                            reset_us: 1,
                        },
                        enforced: true,
                    }],
                    true,
                ),
                source: RateLimitDecisionSource::Backend,
            },
            headers,
        }
    }

    fn header_names(
        status: StatusCode,
        applied: Option<&AppliedRateLimit>,
    ) -> Vec<String> {
        let mut builder = HttpResponse::build(status);
        attach_rate_limit_headers(&mut builder, status, applied);
        let response = builder.finish();

        response
            .headers()
            .keys()
            .map(|name| name.as_str().to_string())
            .filter(|name| name.starts_with("ratelimit"))
            .collect()
    }

    #[test]
    fn a_successful_response_carries_both_draft_headers() {
        let names = header_names(
            StatusCode::OK,
            Some(&applied(RateLimitHeadersMode::Draft)),
        );

        assert_eq!(names.len(), 2);
    }

    #[test]
    fn redirects_carry_none() {
        let names = header_names(
            StatusCode::FOUND,
            Some(&applied(RateLimitHeadersMode::Draft)),
        );

        assert!(names.is_empty());
    }

    #[test]
    fn headers_none_mode_carries_none() {
        let names = header_names(
            StatusCode::OK,
            Some(&applied(RateLimitHeadersMode::None)),
        );

        assert!(names.is_empty());
    }
}
