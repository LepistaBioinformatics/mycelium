use crate::domain::dtos::rate_limit::{
    consume_outcome::ConsumeOutcome,
    rate_limit_decision_source::RateLimitDecisionSource,
    rate_limit_verdict::{RateLimitVerdict, RateLimitVerdictKind},
};

/// Maps the consume outcome to the verdict the router acts on.
///
/// An enforced refusal wins, and the reported wait is the longest one among
/// the enforced refusals. Shadow refusals only show as `ShadowLimited`.
pub fn decide_rate_limit_verdict(
    outcome: ConsumeOutcome,
    source: RateLimitDecisionSource,
) -> RateLimitVerdict {
    let kind = verdict_kind(&outcome);

    RateLimitVerdict {
        kind,
        locks: outcome,
        source,
    }
}

fn verdict_kind(outcome: &ConsumeOutcome) -> RateLimitVerdictKind {
    match longest_refusal(outcome, true) {
        Some(retry_after_us) => {
            RateLimitVerdictKind::Limited { retry_after_us }
        }
        None => shadow_or_allowed(outcome),
    }
}

fn shadow_or_allowed(outcome: &ConsumeOutcome) -> RateLimitVerdictKind {
    match longest_refusal(outcome, false) {
        Some(_) => RateLimitVerdictKind::ShadowLimited,
        None => RateLimitVerdictKind::Allowed,
    }
}

/// Longest `retry_after_us` among refused locks; `enforced_only` restricts
/// the search to enforced locks.
fn longest_refusal(
    outcome: &ConsumeOutcome,
    enforced_only: bool,
) -> Option<u64> {
    outcome
        .locks()
        .iter()
        .filter(|lock| !lock.step.allowed)
        .filter(|lock| lock.enforced || !enforced_only)
        .map(|lock| lock.step.retry_after_us)
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::rate_limit::{
        consume_outcome::ConsumeOutcome, gcra_step::GcraStep,
        limit_scope::LimitScope, lock_outcome::LockOutcome,
    };

    fn lock(allowed: bool, enforced: bool, retry_after_us: u64) -> LockOutcome {
        LockOutcome {
            scope: LimitScope::Route,
            step: GcraStep {
                allowed,
                new_tat_us: 0,
                retry_after_us,
                remaining: 0,
                reset_us: 0,
            },
            enforced,
        }
    }

    #[test]
    fn the_longest_enforced_wait_is_reported() {
        let outcome = ConsumeOutcome::new(
            vec![lock(false, true, 300), lock(false, true, 900)],
            false,
        );

        let verdict = decide_rate_limit_verdict(
            outcome,
            RateLimitDecisionSource::Backend,
        );

        assert_eq!(
            verdict.kind,
            RateLimitVerdictKind::Limited {
                retry_after_us: 900
            }
        );
    }

    #[test]
    fn a_shadow_refusal_alone_is_shadow_limited() {
        let outcome = ConsumeOutcome::new(
            vec![lock(true, true, 0), lock(false, false, 50)],
            true,
        );

        let verdict = decide_rate_limit_verdict(
            outcome,
            RateLimitDecisionSource::Backend,
        );

        assert_eq!(verdict.kind, RateLimitVerdictKind::ShadowLimited);
    }

    #[test]
    fn no_refusal_is_allowed() {
        let outcome = ConsumeOutcome::new(vec![lock(true, true, 0)], true);

        let verdict = decide_rate_limit_verdict(
            outcome,
            RateLimitDecisionSource::Backend,
        );

        assert_eq!(verdict.kind, RateLimitVerdictKind::Allowed);
    }
}
