use serde::Serialize;
use utoipa::ToSchema;

const MAX_LEN: usize = 32;

/// Prefix of every rate limit key stored in the backend.
#[derive(Debug, Clone, Serialize, ToSchema, PartialEq, Eq)]
#[serde(transparent)]
pub struct RateLimitKeyPrefix(String);

impl RateLimitKeyPrefix {
    pub fn value(&self) -> &str {
        &self.0
    }
}

impl Default for RateLimitKeyPrefix {
    fn default() -> Self {
        Self("myc:rl".into())
    }
}

impl TryFrom<String> for RateLimitKeyPrefix {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let valid = (1..=MAX_LEN).contains(&value.len())
            && value.chars().all(|c| {
                c.is_ascii_lowercase()
                    || c.is_ascii_digit()
                    || matches!(c, ':' | '_' | '-')
            });

        match valid {
            true => Ok(Self(value)),
            false => {
                Err("api.rateLimit.keyPrefix must match ^[a-z0-9:_-]{1,32}$"
                    .into())
            }
        }
    }
}
