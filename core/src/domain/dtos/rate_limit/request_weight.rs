use std::num::NonZeroU32;

/// How many requests one call to the limiter counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestWeight(NonZeroU32);

impl RequestWeight {
    pub const ONE: Self = Self(NonZeroU32::MIN);

    pub fn new(value: NonZeroU32) -> Self {
        Self(value)
    }

    pub fn value(&self) -> u32 {
        self.0.get()
    }
}
