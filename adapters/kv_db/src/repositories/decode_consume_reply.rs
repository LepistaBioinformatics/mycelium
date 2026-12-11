use myc_core::domain::dtos::rate_limit::{
    consume_outcome::ConsumeOutcome, consume_request::ConsumeRequest,
    gcra_step::GcraStep, lock_outcome::LockOutcome,
};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};

const VALUES_PER_LOCK: usize = 5;

/// Decodes the flat reply of `gcra_consume.lua` into a `ConsumeOutcome`.
pub fn decode_consume_reply(
    request: &ConsumeRequest,
    reply: &[i64],
) -> Result<ConsumeOutcome, MappedErrors> {
    let expected = 1 + VALUES_PER_LOCK * request.locks().len();
    if reply.len() != expected {
        return fetching_err(format!(
            "Rate limit script replied {} values, expected {expected}",
            reply.len()
        ))
        .as_error();
    }

    let (committed, values) = reply.split_at(1);
    let locks = request
        .locks()
        .iter()
        .zip(values.chunks_exact(VALUES_PER_LOCK))
        .map(|(lock, chunk)| LockOutcome {
            scope: lock.scope,
            step: step_from(chunk),
            enforced: lock.enforced,
        })
        .collect();

    Ok(ConsumeOutcome::new(locks, committed[0] == 1))
}

fn step_from(chunk: &[i64]) -> GcraStep {
    GcraStep {
        allowed: chunk[0] == 1,
        new_tat_us: to_u64(chunk[1]),
        retry_after_us: to_u64(chunk[2]),
        remaining: u32::try_from(chunk[3].max(0)).unwrap_or(u32::MAX),
        reset_us: to_u64(chunk[4]),
    }
}

fn to_u64(value: i64) -> u64 {
    u64::try_from(value.max(0)).unwrap_or(0)
}
