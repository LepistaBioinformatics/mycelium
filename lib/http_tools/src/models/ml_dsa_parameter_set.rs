use aws_lc_rs::signature::{
    PqdsaVerificationAlgorithm, ML_DSA_44, ML_DSA_65, ML_DSA_87,
};

/// One ML-DSA parameter set (FIPS 204)
///
/// Named as in JOSE (RFC 9964). The raw public key length is fixed per set,
/// so a key of another length is never handed to the verifier.
///
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MlDsaParameterSet {
    MlDsa44,
    MlDsa65,
    MlDsa87,
}

impl MlDsaParameterSet {
    /// Length of a raw public key of this set, in bytes
    pub fn public_key_len(self) -> usize {
        match self {
            Self::MlDsa44 => 1312,
            Self::MlDsa65 => 1952,
            Self::MlDsa87 => 2592,
        }
    }

    pub(crate) fn verification_algorithm(
        self,
    ) -> &'static PqdsaVerificationAlgorithm {
        match self {
            Self::MlDsa44 => &ML_DSA_44,
            Self::MlDsa65 => &ML_DSA_65,
            Self::MlDsa87 => &ML_DSA_87,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_key_lengths_follow_fips_204() {
        assert_eq!(MlDsaParameterSet::MlDsa44.public_key_len(), 1312);
        assert_eq!(MlDsaParameterSet::MlDsa65.public_key_len(), 1952);
        assert_eq!(MlDsaParameterSet::MlDsa87.public_key_len(), 2592);
    }
}
