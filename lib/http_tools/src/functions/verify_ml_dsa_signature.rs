use crate::models::MlDsaParameterSet;

use aws_lc_rs::signature::UnparsedPublicKey;

/// Whether `signature` is a valid ML-DSA signature of `message`
///
/// Pure ML-DSA with the empty context string, as JOSE requires (RFC 9964).
/// `public_key` is the raw key: any other length is refused before the
/// verifier runs, so an encoded (SPKI) key is never accepted in its place.
///
pub fn verify_ml_dsa_signature(
    parameter_set: MlDsaParameterSet,
    public_key: &[u8],
    message: &[u8],
    signature: &[u8],
) -> bool {
    if public_key.len() != parameter_set.public_key_len() {
        return false;
    }

    UnparsedPublicKey::new(parameter_set.verification_algorithm(), public_key)
        .verify(message, signature)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{
        KeyPair, PqdsaKeyPair, ML_DSA_44_SIGNING, ML_DSA_65_SIGNING,
    };

    const MESSAGE: &[u8] = b"header.payload";

    fn key_pair() -> PqdsaKeyPair {
        PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, &[7u8; 32]).unwrap()
    }

    fn sign(pair: &PqdsaKeyPair) -> Vec<u8> {
        let mut signature = vec![0u8; pair.algorithm().signature_len()];
        let written = pair.sign(MESSAGE, &mut signature).unwrap();
        signature.truncate(written);
        signature
    }

    fn verify(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
        verify_ml_dsa_signature(
            MlDsaParameterSet::MlDsa65,
            public_key,
            message,
            signature,
        )
    }

    #[test]
    fn accepts_the_signature_of_a_seed_derived_key() {
        let pair = key_pair();
        let signature = sign(&pair);

        assert_eq!(signature.len(), 3309);
        assert!(verify(pair.public_key().as_ref(), MESSAGE, &signature));
    }

    #[test]
    fn the_same_seed_yields_the_same_public_key() {
        assert_eq!(
            key_pair().public_key().as_ref(),
            key_pair().public_key().as_ref()
        );
    }

    #[test]
    fn rejects_a_tampered_message() {
        let pair = key_pair();
        let signature = sign(&pair);

        assert!(!verify(
            pair.public_key().as_ref(),
            b"header.other",
            &signature
        ));
    }

    #[test]
    fn rejects_a_tampered_signature() {
        let pair = key_pair();
        let mut signature = sign(&pair);
        signature[0] ^= 1;

        assert!(!verify(pair.public_key().as_ref(), MESSAGE, &signature));
    }

    #[test]
    fn rejects_a_key_of_another_length() {
        let pair = key_pair();
        let signature = sign(&pair);
        let public_key = pair.public_key().as_ref();

        assert!(!verify(&public_key[1..], MESSAGE, &signature));
        assert!(!verify(&[], MESSAGE, &signature));
    }

    #[test]
    fn rejects_a_key_of_another_parameter_set() {
        let other =
            PqdsaKeyPair::from_seed(&ML_DSA_44_SIGNING, &[7u8; 32]).unwrap();
        let signature = sign(&key_pair());

        assert!(!verify_ml_dsa_signature(
            MlDsaParameterSet::MlDsa44,
            other.public_key().as_ref(),
            MESSAGE,
            &signature,
        ));
    }
}
