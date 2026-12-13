use serde::Serialize;
use utoipa::ToSchema;

const MIN: u64 = 1;
const MAX: u64 = 5_000;

/// Maximum time a rate limit store may take before the fallback is used.
#[derive(Debug, Clone, Copy, Serialize, ToSchema, PartialEq, Eq)]
#[serde(transparent)]
pub struct BackendTimeout(u64);

impl BackendTimeout {
    pub fn millis(&self) -> u64 {
        self.0
    }
}

impl Default for BackendTimeout {
    fn default() -> Self {
        Self(100)
    }
}

impl TryFrom<u64> for BackendTimeout {
    type Error = String;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        match (MIN..=MAX).contains(&value) {
            true => Ok(Self(value)),
            false => Err(format!(
                "api.rateLimit.backendTimeoutMs must be between {MIN} and {MAX}"
            )),
        }
    }
}
