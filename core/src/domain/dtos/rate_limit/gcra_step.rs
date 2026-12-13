/// Result of one GCRA evaluation for a single limit.
///
/// `new_tat_us` is only meaningful when `allowed` is true; a refused step
/// never moves the stored theoretical arrival time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GcraStep {
    pub allowed: bool,
    pub new_tat_us: u64,
    pub retry_after_us: u64,
    pub remaining: u32,
    pub reset_us: u64,
}
