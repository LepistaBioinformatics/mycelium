use super::DeviceId;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

/// Hex SHA-256 of a `DeviceId`
///
/// The only form of the device id kept at rest: a database leak does not
/// let anyone present itself as a known device.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema,
)]
#[serde(transparent)]
pub struct DeviceIdDigest(String);

impl DeviceIdDigest {
    pub fn of_device_id(device_id: &DeviceId) -> Self {
        Self(hex::encode(Sha256::digest(device_id.as_str().as_bytes())))
    }

    /// Rebuild a digest read back from storage
    pub fn from_stored(digest: String) -> Self {
        Self(digest)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_is_stable_and_hides_the_device_id() {
        let device_id = DeviceId::generate();
        let other = DeviceId::generate();

        let digest = device_id.digest();

        assert_eq!(digest, DeviceIdDigest::of_device_id(&device_id));
        assert_eq!(digest.as_str().len(), 64);
        assert!(!digest.as_str().contains(device_id.as_str()));
        assert_ne!(digest, other.digest());
    }

    #[test]
    fn digest_of_a_known_value_matches_sha256() {
        let device_id = DeviceId::from_cookie_value(
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        )
        .unwrap();

        assert_eq!(
            device_id.digest().as_str(),
            hex::encode(Sha256::digest(
                b"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
            ))
        );
    }
}
