//! Verdicts served from the local deny cache: remembering a refusal for its
//! wait, and answering a request that is still inside one.

use myc_core::domain::dtos::rate_limit::{
    consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
    gcra_step::GcraStep, lock_outcome::LockOutcome,
};
use myc_mem_db::rate_limit::{LocalDenyCache, MonotonicMicros};
use std::time::Duration;

/// Enforced locks refused by the backend keep refusing for their wait.
pub(super) fn remember_refusals(
    deny_cache: &LocalDenyCache,
    clock: &MonotonicMicros,
    request: &ConsumeRequest,
    outcome: &ConsumeOutcome,
) {
    if outcome.committed() {
        return;
    }
    let now_us = clock.now_us();
    for (lock, refused) in request.locks().iter().zip(outcome.locks()) {
        if refused.enforced && !refused.step.allowed {
            let wait = Duration::from_micros(refused.step.retry_after_us);
            deny_cache.remember(
                lock.key.value(),
                now_us + refused.step.retry_after_us,
                wait,
            );
        }
    }
}

/// The verdict for a request that is still inside a remembered refusal.
pub(super) fn denied_by_cache(
    deny_cache: &LocalDenyCache,
    clock: &MonotonicMicros,
    request: &ConsumeRequest,
) -> Option<ConsumeOutcome> {
    let now_us = clock.now_us();
    let enforced_keys = request
        .locks()
        .iter()
        .filter(|lock| lock.enforced)
        .map(|lock| lock.key.value());
    let until_us = deny_cache.deny_until(enforced_keys, now_us)?;
    let wait_us = until_us - now_us;
    let locks = request
        .locks()
        .iter()
        .map(|lock| LockOutcome {
            scope: lock.scope,
            step: refused_or_passed(lock.enforced, wait_us),
            enforced: lock.enforced,
        })
        .collect();

    Some(ConsumeOutcome::new(locks, false))
}

fn refused_or_passed(enforced: bool, wait_us: u64) -> GcraStep {
    GcraStep {
        allowed: !enforced,
        new_tat_us: 0,
        retry_after_us: match enforced {
            true => wait_us,
            false => 0,
        },
        remaining: 0,
        reset_us: wait_us,
    }
}
