use super::{gcra_step::GcraStep, limit_scope::LimitScope};

/// The evaluated step of one limit, with the flag that decided its weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockOutcome {
    pub scope: LimitScope,
    pub step: GcraStep,
    pub enforced: bool,
}
