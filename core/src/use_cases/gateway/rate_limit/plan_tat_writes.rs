use crate::domain::dtos::rate_limit::{
    consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
    tat_write::TatWrite,
};

/// The TATs a store must persist: only for committed consumes, and only for
/// the locks that allowed the request. A refused lock never moves its TAT.
pub fn plan_tat_writes(
    request: &ConsumeRequest,
    outcome: &ConsumeOutcome,
) -> Vec<TatWrite> {
    match outcome.committed() {
        false => vec![],
        true => request
            .locks()
            .iter()
            .zip(outcome.locks())
            .filter(|(_, lock)| lock.step.allowed)
            .map(|(request_lock, lock)| TatWrite {
                key: request_lock.key.clone(),
                new_tat_us: lock.step.new_tat_us,
                reset_us: lock.step.reset_us,
            })
            .collect(),
    }
}
