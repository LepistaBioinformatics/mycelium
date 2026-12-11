use serde::Serialize;
use utoipa::ToSchema;

const MIN: u32 = 1;
const MAX: u32 = 86_400;

/// Length of the rate limit window in seconds (`rateLimit.periodSecs`).
#[derive(Debug, Clone, Copy, Serialize, ToSchema, PartialEq, Eq)]
#[serde(transparent)]
pub struct PeriodSecs(u32);

impl PeriodSecs {
    pub fn value(&self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for PeriodSecs {
    type Error = String;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match (MIN..=MAX).contains(&value) {
            true => Ok(Self(value)),
            false => Err(format!(
                "rateLimit.periodSecs must be between {MIN} and {MAX}"
            )),
        }
    }
}
