use super::{ProviderKey, ProviderKeyMaterial};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{crypto::verify, Algorithm, DecodingKey};
use myc_http_tools::{
    functions::verify_ml_dsa_signature, models::TokenSignatureAlgorithm,
};

/// Whether `signature` (Base64URL, as in the token) is a valid signature of
/// `signing_input` under `key` and `algorithm`
///
/// The algorithm must already be resolved against the key; a pair the key
/// does not admit is refused here again, without running any verifier.
///
pub(crate) fn verify_token_signature(
    algorithm: TokenSignatureAlgorithm,
    key: &ProviderKey,
    signing_input: &str,
    signature: &str,
) -> bool {
    if !key.admits(algorithm) {
        return false;
    }

    match key.material() {
        ProviderKeyMaterial::MlDsa {
            parameter_set,
            public_key,
        } => URL_SAFE_NO_PAD
            .decode(signature)
            .map(|signature| {
                verify_ml_dsa_signature(
                    *parameter_set,
                    public_key,
                    signing_input.as_bytes(),
                    &signature,
                )
            })
            .unwrap_or(false),
        ProviderKeyMaterial::Rsa { modulus, exponent } => verify_classical(
            DecodingKey::from_rsa_components(modulus, exponent).ok(),
            algorithm,
            signing_input,
            signature,
        ),
        ProviderKeyMaterial::EllipticCurve { x, y, .. } => verify_classical(
            DecodingKey::from_ec_components(x, y).ok(),
            algorithm,
            signing_input,
            signature,
        ),
        ProviderKeyMaterial::Ed25519 { x } => verify_classical(
            DecodingKey::from_ed_components(x).ok(),
            algorithm,
            signing_input,
            signature,
        ),
    }
}

fn verify_classical(
    key: Option<DecodingKey>,
    algorithm: TokenSignatureAlgorithm,
    signing_input: &str,
    signature: &str,
) -> bool {
    let (Some(key), Some(algorithm)) = (key, classical_algorithm(algorithm))
    else {
        return false;
    };

    verify(signature, signing_input.as_bytes(), &key, algorithm)
        .unwrap_or(false)
}

/// The `jsonwebtoken` primitive of a classical algorithm; none for ML-DSA
fn classical_algorithm(
    algorithm: TokenSignatureAlgorithm,
) -> Option<Algorithm> {
    match algorithm {
        TokenSignatureAlgorithm::Rs256 => Some(Algorithm::RS256),
        TokenSignatureAlgorithm::Rs384 => Some(Algorithm::RS384),
        TokenSignatureAlgorithm::Rs512 => Some(Algorithm::RS512),
        TokenSignatureAlgorithm::Ps256 => Some(Algorithm::PS256),
        TokenSignatureAlgorithm::Ps384 => Some(Algorithm::PS384),
        TokenSignatureAlgorithm::Ps512 => Some(Algorithm::PS512),
        TokenSignatureAlgorithm::Es256 => Some(Algorithm::ES256),
        TokenSignatureAlgorithm::Es384 => Some(Algorithm::ES384),
        TokenSignatureAlgorithm::EdDsa => Some(Algorithm::EdDSA),
        TokenSignatureAlgorithm::MlDsa44
        | TokenSignatureAlgorithm::MlDsa65
        | TokenSignatureAlgorithm::MlDsa87 => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_provider_keys::provider_token_test_doubles::TestProviderKey;
    use serde_json::json;

    fn every_family() -> [TestProviderKey; 4] {
        [
            TestProviderKey::rsa("r"),
            TestProviderKey::ec_p256("e"),
            TestProviderKey::ed25519("o"),
            TestProviderKey::ml_dsa_65("a"),
        ]
    }

    /// (algorithm, key, signing input, signature) of a token the key signed
    fn signed(
        key: &TestProviderKey,
    ) -> (TokenSignatureAlgorithm, ProviderKey, String, String) {
        let token = key.token(&json!({"sub": "user"}));
        let (input, signature) = token.rsplit_once('.').unwrap();

        (
            key.algorithm().parse().unwrap(),
            ProviderKey::from_jwk(&key.jwk).unwrap(),
            input.to_string(),
            signature.to_string(),
        )
    }

    #[test]
    fn accepts_the_signature_of_every_family() {
        for key in every_family() {
            let (algorithm, public, input, signature) = signed(&key);

            assert!(
                verify_token_signature(algorithm, &public, &input, &signature),
                "{algorithm}"
            );
        }
    }

    #[test]
    fn rejects_a_tampered_payload_or_signature() {
        for key in every_family() {
            let (algorithm, public, input, signature) = signed(&key);
            let other_input = format!("{input}x");
            let mut bytes = URL_SAFE_NO_PAD.decode(&signature).unwrap();
            bytes[0] ^= 1;
            let other_signature = URL_SAFE_NO_PAD.encode(bytes);

            assert!(!verify_token_signature(
                algorithm,
                &public,
                &other_input,
                &signature
            ));
            assert!(!verify_token_signature(
                algorithm,
                &public,
                &input,
                &other_signature
            ));
            assert!(!verify_token_signature(algorithm, &public, &input, "***"));
        }
    }

    #[test]
    fn rejects_the_signature_of_another_key_of_the_same_family() {
        for (key, other) in every_family().iter().zip(every_family()) {
            let (algorithm, _, input, signature) = signed(key);
            let other = ProviderKey::from_jwk(&other.jwk).unwrap();

            assert!(!verify_token_signature(
                algorithm, &other, &input, &signature
            ));
        }
    }

    #[test]
    fn never_runs_an_algorithm_the_key_does_not_admit() {
        let (_, rsa, input, signature) = signed(&TestProviderKey::rsa("r"));

        for algorithm in TokenSignatureAlgorithm::ALL {
            let admitted = rsa.admits(algorithm);
            let verified =
                verify_token_signature(algorithm, &rsa, &input, &signature);

            assert!(admitted || !verified, "{algorithm}");
        }
    }
}
