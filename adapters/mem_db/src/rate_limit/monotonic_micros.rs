use std::time::Instant;

/// Microseconds since the store was created. Immune to wall clock changes.
#[derive(Debug, Clone, Copy)]
pub struct MonotonicMicros {
    origin: Instant,
}

impl MonotonicMicros {
    pub fn start() -> Self {
        Self {
            origin: Instant::now(),
        }
    }

    pub fn now_us(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_micros()).unwrap_or(u64::MAX)
    }
}

impl Default for MonotonicMicros {
    fn default() -> Self {
        Self::start()
    }
}
