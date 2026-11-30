use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Hex SHA-256 of a plaintext TOTP secret.
///
/// Lets a caller recognise a secret it provisioned without storing the
/// secret itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TotpSecretDigest(String);

impl TotpSecretDigest {
    pub fn of_secret(secret_base32: &str) -> Self {
        Self(hex::encode(Sha256::digest(secret_base32.as_bytes())))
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
    fn totp_secret_digest_is_stable_and_hides_the_secret() {
        let first = TotpSecretDigest::of_secret("JBSWY3DPEHPK3PXP");
        let second = TotpSecretDigest::of_secret("JBSWY3DPEHPK3PXP");

        assert_eq!(first, second);
        assert_eq!(first.as_str().len(), 64);
        assert!(!first.as_str().contains("JBSWY3DPEHPK3PXP"));
        assert_ne!(first, TotpSecretDigest::of_secret("OTHER"));
    }
}
