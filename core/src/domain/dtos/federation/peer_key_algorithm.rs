use std::fmt;

/// The signature algorithms a peer's stored key can verify
///
/// Stored and exchanged under its JOSE name. Anything else a peer publishes
/// is not a key this gateway can use.
///
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PeerKeyAlgorithm {
    /// Ed25519 (RFC 8037)
    EdDsa,

    /// ML-DSA-65 (FIPS 204, RFC 9964)
    MlDsa65,
}

impl PeerKeyAlgorithm {
    pub fn jose_name(self) -> &'static str {
        match self {
            Self::EdDsa => "EdDSA",
            Self::MlDsa65 => "ML-DSA-65",
        }
    }

    /// The algorithm a stored `alg` names, if this gateway knows it
    pub fn from_jose_name(name: &str) -> Option<Self> {
        [Self::EdDsa, Self::MlDsa65]
            .into_iter()
            .find(|algorithm| algorithm.jose_name() == name)
    }

    /// Length in bytes of the raw public key
    pub fn public_key_len(self) -> usize {
        match self {
            Self::EdDsa => 32,
            Self::MlDsa65 => 1952,
        }
    }
}

impl fmt::Display for PeerKeyAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.jose_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_algorithm_round_trips_through_its_jose_name() {
        for algorithm in [PeerKeyAlgorithm::EdDsa, PeerKeyAlgorithm::MlDsa65] {
            assert_eq!(
                PeerKeyAlgorithm::from_jose_name(algorithm.jose_name()),
                Some(algorithm)
            );
            assert_eq!(algorithm.to_string(), algorithm.jose_name());
        }
    }

    #[test]
    fn any_other_name_is_not_an_algorithm() {
        for name in ["", "eddsa", "ML-DSA-44", "ML-DSA-87", "RS256", "none"] {
            assert_eq!(PeerKeyAlgorithm::from_jose_name(name), None, "{name}");
        }
    }
}
