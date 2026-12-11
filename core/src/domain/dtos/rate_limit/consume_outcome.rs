use super::lock_outcome::LockOutcome;

/// Result of an atomic consume. `committed` is false when an enforced limit
/// refused, in which case no limit was written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsumeOutcome {
    locks: Vec<LockOutcome>,
    committed: bool,
}

impl ConsumeOutcome {
    pub fn new(locks: Vec<LockOutcome>, committed: bool) -> Self {
        Self { locks, committed }
    }

    pub fn locks(&self) -> &[LockOutcome] {
        &self.locks
    }

    pub fn committed(&self) -> bool {
        self.committed
    }
}
