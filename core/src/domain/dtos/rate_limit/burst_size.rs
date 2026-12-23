use serde::Serialize;
use utoipa::ToSchema;

/// Extra requests allowed at once on top of the steady rate (`burst`).
///
/// Always between 1 and the `requests` of the policy it belongs to.
#[derive(Debug, Clone, Copy, Serialize, ToSchema, PartialEq, Eq)]
#[serde(transparent)]
pub struct BurstSize(u32);

impl BurstSize {
    pub fn value(&self) -> u32 {
        self.0
    }

    /// Validates `burst` against the `requests` of the same policy.
    pub fn new(value: u32, requests: u32) -> Result<Self, String> {
        match (1..=requests).contains(&value) {
            true => Ok(Self(value)),
            false => Err(format!(
                "rateLimit.burst must be between 1 and rateLimit.requests \
                 ({requests})"
            )),
        }
    }
}

impl BurstSize {
    /// Clamps `value` into `1..=requests`. Used by ceilings, where the value
    /// is already known to be valid for the smaller policy.
    pub fn saturating_new(value: u32, requests: u32) -> Self {
        Self(value.clamp(1, requests.max(1)))
    }
}
