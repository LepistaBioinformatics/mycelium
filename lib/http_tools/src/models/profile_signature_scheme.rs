use super::MlDsaPublicJwk;
use crate::settings::{
    MAX_PROFILE_SIGNATURE_BYTES, MAX_PROFILE_SIGNATURE_PQ_BYTES,
};

use myc_core::domain::dtos::profile_signature::ProfileSignatureRejection;

/// One of the two signatures a profile can carry, and its fixed rules
///
/// Each header accepts exactly one algorithm: an Ed25519 token in the
/// post-quantum header (or the reverse) is an unsupported algorithm, so a
/// signature can never stand in for the other.
///
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileSignatureScheme {
    Classical,
    PostQuantum,
}

impl ProfileSignatureScheme {
    /// The only `alg` this header accepts
    pub fn algorithm(&self) -> &'static str {
        match self {
            Self::Classical => "EdDSA",
            Self::PostQuantum => MlDsaPublicJwk::algorithm(),
        }
    }

    /// Largest accepted header value, in bytes
    pub fn max_bytes(&self) -> usize {
        match self {
            Self::Classical => MAX_PROFILE_SIGNATURE_BYTES,
            Self::PostQuantum => MAX_PROFILE_SIGNATURE_PQ_BYTES,
        }
    }

    /// The reason reported when the header is absent or empty
    pub fn missing(&self) -> ProfileSignatureRejection {
        match self {
            Self::Classical => ProfileSignatureRejection::MissingSignature,
            Self::PostQuantum => {
                ProfileSignatureRejection::MissingPostQuantumSignature
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_scheme_has_its_own_algorithm_and_bound() {
        let classical = ProfileSignatureScheme::Classical;
        let post_quantum = ProfileSignatureScheme::PostQuantum;

        assert_eq!(classical.algorithm(), "EdDSA");
        assert_eq!(post_quantum.algorithm(), "ML-DSA-65");
        assert_eq!(classical.max_bytes(), 4096);
        assert_eq!(post_quantum.max_bytes(), 8192);
        assert_eq!(classical.missing().as_str(), "missing_signature");
        assert_eq!(
            post_quantum.missing().as_str(),
            "missing_post_quantum_signature"
        );
    }
}
