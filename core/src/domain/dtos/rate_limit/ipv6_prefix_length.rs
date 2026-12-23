use serde::Serialize;
use utoipa::ToSchema;

const MIN: u8 = 32;
const MAX: u8 = 128;

/// Prefix kept from IPv6 client addresses before they are counted.
#[derive(Debug, Clone, Copy, Serialize, ToSchema, PartialEq, Eq)]
#[serde(transparent)]
pub struct Ipv6PrefixLength(u8);

impl Ipv6PrefixLength {
    pub fn value(&self) -> u8 {
        self.0
    }
}

impl Default for Ipv6PrefixLength {
    fn default() -> Self {
        Self(64)
    }
}

impl TryFrom<u8> for Ipv6PrefixLength {
    type Error = String;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match (MIN..=MAX).contains(&value) {
            true => Ok(Self(value)),
            false => Err(format!(
                "api.rateLimit.ipv6PrefixLength must be between {MIN} and {MAX}"
            )),
        }
    }
}
