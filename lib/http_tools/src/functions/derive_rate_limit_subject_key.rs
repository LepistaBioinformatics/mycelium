use super::derive_signing_seed::derive_signing_seed;

/// HKDF domain label of the rate limit subject HMAC key.
///
/// Kept apart from the signing labels: a rate limit key is never used to sign,
/// and a signing key is never used to tag subjects.
pub(crate) const RATE_LIMIT_SUBJECT_LABEL: &[u8] =
    b"mycelium/rate-limit/subject-hmac/v1";

/// Derives the 32-byte key that HMACs rate limit subjects from the shared
/// secret. Deterministic per secret: every replica derives the same key.
pub fn derive_rate_limit_subject_key(secret: &[u8]) -> Option<[u8; 32]> {
    derive_signing_seed(secret, RATE_LIMIT_SUBJECT_LABEL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::KeyDerivationPurpose;

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";

    #[test]
    fn same_secret_gives_same_key() {
        assert_eq!(
            derive_rate_limit_subject_key(SECRET),
            derive_rate_limit_subject_key(SECRET)
        );
    }

    #[test]
    fn differs_from_every_signing_label() {
        let key = derive_rate_limit_subject_key(SECRET);
        let signing = [
            KeyDerivationPurpose::ProfileSigning.ed25519_label(),
            KeyDerivationPurpose::Federation.ed25519_label(),
            KeyDerivationPurpose::ProfileSigning.ml_dsa_65_label(),
            KeyDerivationPurpose::Federation.ml_dsa_65_label(),
        ];

        for label in signing {
            assert_ne!(key, derive_signing_seed(SECRET, label));
        }
    }
}
