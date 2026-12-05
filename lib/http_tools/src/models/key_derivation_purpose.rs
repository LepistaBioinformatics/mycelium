/// What a key derived from a shared secret is for
///
/// Each purpose and algorithm pair has its own HKDF domain separation
/// label. The label is part of the key: changing it changes every derived
/// key. It keeps each derived key cryptographically independent from the
/// others and from the HMAC use of the same secret.
///
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyDerivationPurpose {
    /// Signs the downstream profile (`x-mycelium-profile-signature`)
    ProfileSigning,

    /// Signs instance federation assertions and peer requests
    Federation,
}

impl KeyDerivationPurpose {
    pub(crate) fn ed25519_label(self) -> &'static [u8] {
        match self {
            Self::ProfileSigning => b"mycelium/profile-signing/ed25519/v1",
            Self::Federation => b"mycelium/federation/ed25519/v1",
        }
    }

    pub(crate) fn ml_dsa_65_label(self) -> &'static [u8] {
        match self {
            Self::ProfileSigning => b"mycelium/profile-signing/ml-dsa-65/v1",
            Self::Federation => b"mycelium/federation/ml-dsa-65/v1",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_purpose_and_algorithm_has_its_own_label() {
        let labels: BTreeSet<&[u8]> = [
            KeyDerivationPurpose::ProfileSigning.ed25519_label(),
            KeyDerivationPurpose::Federation.ed25519_label(),
            KeyDerivationPurpose::ProfileSigning.ml_dsa_65_label(),
            KeyDerivationPurpose::Federation.ml_dsa_65_label(),
        ]
        .into_iter()
        .collect();

        assert_eq!(labels.len(), 4);
    }
}
