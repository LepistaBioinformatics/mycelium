use serde::Serialize;
use utoipa::ToSchema;

const MIN: u32 = 1;
const MAX: u32 = 1_000_000;

/// Number of requests allowed per period (`rateLimit.requests`).
#[derive(Debug, Clone, Copy, Serialize, ToSchema, PartialEq, Eq)]
#[serde(transparent)]
pub struct RequestCount(u32);

impl RequestCount {
    pub fn value(&self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for RequestCount {
    type Error = String;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match (MIN..=MAX).contains(&value) {
            true => Ok(Self(value)),
            false => Err(format!(
                "rateLimit.requests must be between {MIN} and {MAX}"
            )),
        }
    }
}
