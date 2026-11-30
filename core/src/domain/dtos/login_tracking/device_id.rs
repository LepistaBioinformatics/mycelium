use super::DeviceIdDigest;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::Rng;
use std::fmt;

const DEVICE_ID_BYTES: usize = 32;

/// Opaque device identifier carried by the device cookie
///
/// 32 random bytes, base64url without padding. It is a bearer value: only
/// its `DeviceIdDigest` is stored, and it is neither serialized nor printed.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceId(String);

impl DeviceId {
    pub fn generate() -> Self {
        let bytes: [u8; DEVICE_ID_BYTES] = rand::thread_rng().gen();
        Self(URL_SAFE_NO_PAD.encode(bytes))
    }

    /// Accept a cookie value only when it is a canonical device id
    pub fn from_cookie_value(value: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(value).ok()?;

        if bytes.len() != DEVICE_ID_BYTES {
            return None;
        }

        Some(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn digest(&self) -> DeviceIdDigest {
        DeviceIdDigest::of_device_id(self)
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeviceId(<redacted>)")
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_ids_are_unique_and_round_trip_as_cookie_values() {
        let first = DeviceId::generate();
        let second = DeviceId::generate();

        assert_ne!(first, second);
        assert_eq!(first.as_str().len(), 43);
        assert_eq!(DeviceId::from_cookie_value(first.as_str()), Some(first));
    }

    #[test]
    fn malformed_cookie_values_are_rejected() {
        let short = URL_SAFE_NO_PAD.encode([7u8; 16]);
        let padded = format!("{}=", DeviceId::generate().as_str());

        assert_eq!(DeviceId::from_cookie_value(""), None);
        assert_eq!(DeviceId::from_cookie_value("not base64 !"), None);
        assert_eq!(DeviceId::from_cookie_value(&short), None);
        assert_eq!(DeviceId::from_cookie_value(&padded), None);
    }

    #[test]
    fn debug_output_hides_the_value() {
        let device_id = DeviceId::generate();

        assert!(!format!("{device_id:?}").contains(device_id.as_str()));
    }
}
