use crate::domain::dtos::rate_limit::{
    consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
    lock_outcome::LockOutcome,
};

/// Evaluates every lock at `now_us` against the TATs read from the backend.
///
/// `stored_tats` must be aligned with `request.locks()`. The outcome is
/// committed only when no enforced lock refuses.
pub fn evaluate_consume_request(
    request: &ConsumeRequest,
    stored_tats: &[Option<u64>],
    now_us: u64,
) -> ConsumeOutcome {
    let locks: Vec<LockOutcome> = request
        .locks()
        .iter()
        .zip(stored_tats)
        .map(|(lock, stored)| LockOutcome {
            scope: lock.scope,
            step: lock.gcra.evaluate(now_us, *stored),
            enforced: lock.enforced,
        })
        .collect();
    let committed =
        !locks.iter().any(|lock| lock.enforced && !lock.step.allowed);

    ConsumeOutcome::new(locks, committed)
}
