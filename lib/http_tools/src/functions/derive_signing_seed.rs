use aws_lc_rs::hkdf::{Salt, HKDF_SHA256};

/// Length of the seed both Ed25519 and ML-DSA key generation take
pub(crate) const SIGNING_SEED_BYTES: usize = 32;

/// HKDF-SHA256 of the secret, expanded to one signing seed per label
///
/// Deterministic: every replica holding the same secret derives the same
/// seed for the same label, and different labels yield independent seeds.
///
pub(crate) fn derive_signing_seed(
    secret: &[u8],
    label: &[u8],
) -> Option<[u8; SIGNING_SEED_BYTES]> {
    let mut seed = [0u8; SIGNING_SEED_BYTES];

    Salt::new(HKDF_SHA256, &[])
        .extract(secret)
        .expand(&[label], HKDF_SHA256)
        .ok()?
        .fill(&mut seed)
        .ok()?;

    Some(seed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::KeyDerivationPurpose;
    use std::collections::BTreeSet;

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";

    fn labels() -> [&'static [u8]; 4] {
        [
            KeyDerivationPurpose::ProfileSigning.ed25519_label(),
            KeyDerivationPurpose::Federation.ed25519_label(),
            KeyDerivationPurpose::ProfileSigning.ml_dsa_65_label(),
            KeyDerivationPurpose::Federation.ml_dsa_65_label(),
        ]
    }

    #[test]
    fn four_labels_yield_four_independent_seeds() {
        let seeds: BTreeSet<[u8; SIGNING_SEED_BYTES]> = labels()
            .into_iter()
            .map(|label| derive_signing_seed(SECRET, label).unwrap())
            .collect();

        assert_eq!(seeds.len(), 4);
    }

    #[test]
    fn the_seed_depends_only_on_secret_and_label() {
        let label = KeyDerivationPurpose::ProfileSigning.ml_dsa_65_label();

        assert_eq!(
            derive_signing_seed(SECRET, label),
            derive_signing_seed(SECRET, label)
        );
        assert_ne!(
            derive_signing_seed(SECRET, label),
            derive_signing_seed(b"another secret", label)
        );
    }
}
