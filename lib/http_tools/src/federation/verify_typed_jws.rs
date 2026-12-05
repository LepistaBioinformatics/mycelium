use super::PeerRequestRejection;
use crate::{
    functions::{
        decode_segment, header_kid, split_jws, verify_ml_dsa_signature,
        JwsSegments,
    },
    models::MlDsaPublicJwk,
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{crypto::verify, Algorithm, DecodingKey};
use myc_core::domain::dtos::federation::{PeerKey, PeerKeyAlgorithm};
use serde_json::Value;

/// Check a compact JWS signed by a peer: the one `algorithm` its carrier
/// accepts, the expected `typ`, a `kid` among the peer's stored keys of
/// that algorithm and a valid signature
///
/// The verification primitive comes from the stored key's `alg`, never from
/// the token. Returns the `kid` and the still-encoded payload; the claims
/// are the caller's to decode and check.
///
pub(super) fn verify_typed_jws<'a>(
    jws: &'a str,
    keys: &[PeerKey],
    typ: &str,
    algorithm: PeerKeyAlgorithm,
) -> Result<(String, &'a str), PeerRequestRejection> {
    let segments = split_jws(jws)?;
    let header = decode_segment(segments.header)?;
    check_header(&header, typ, algorithm)?;

    let kid = header_kid(&header)?;
    let key = stored_key(keys, &kid, algorithm)?;
    if !signature_is_authentic(&segments, key) {
        return Err(PeerRequestRejection::BadSignature);
    }

    Ok((kid, segments.payload))
}

fn stored_key<'k>(
    keys: &'k [PeerKey],
    kid: &str,
    algorithm: PeerKeyAlgorithm,
) -> Result<&'k PeerKey, PeerRequestRejection> {
    keys.iter()
        .find(|key| key.kid == kid && key.algorithm() == Some(algorithm))
        .ok_or_else(|| PeerRequestRejection::UnknownKid(kid.to_string()))
}

fn signature_is_authentic(segments: &JwsSegments, key: &PeerKey) -> bool {
    let message = segments.signing_input();

    match key.algorithm() {
        Some(PeerKeyAlgorithm::EdDsa) => {
            ed25519_is_authentic(segments.signature, message.as_bytes(), key)
        }
        Some(PeerKeyAlgorithm::MlDsa65) => {
            ml_dsa_65_is_authentic(segments.signature, message.as_bytes(), key)
        }
        None => false,
    }
}

fn ed25519_is_authentic(
    signature: &str,
    message: &[u8],
    key: &PeerKey,
) -> bool {
    DecodingKey::from_ed_components(&key.public_key)
        .and_then(|key| verify(signature, message, &key, Algorithm::EdDSA))
        .unwrap_or(false)
}

fn ml_dsa_65_is_authentic(
    signature: &str,
    message: &[u8],
    key: &PeerKey,
) -> bool {
    let (Ok(signature), Ok(public_key)) = (
        URL_SAFE_NO_PAD.decode(signature),
        URL_SAFE_NO_PAD.decode(&key.public_key),
    ) else {
        return false;
    };

    verify_ml_dsa_signature(
        MlDsaPublicJwk::PARAMETER_SET,
        &public_key,
        message,
        &signature,
    )
}

fn check_header(
    header: &Value,
    typ: &str,
    algorithm: PeerKeyAlgorithm,
) -> Result<(), PeerRequestRejection> {
    let named = header.get("alg").and_then(Value::as_str);
    if named != Some(algorithm.jose_name()) {
        return Err(PeerRequestRejection::UnsupportedAlgorithm);
    }
    if header.get("typ").and_then(Value::as_str) != Some(typ) {
        return Err(PeerRequestRejection::WrongType);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::federation::peer_signing_test_keys::{
        classical_signer, dual_keys, post_quantum_signer,
    };
    use crate::models::ClaimsSigner;
    use serde_json::json;

    const TYP: &str = "mycelium-peer-request+jwt";

    fn sign(signer: &impl ClaimsSigner) -> String {
        signer
            .sign_typed_claims(Some(TYP), &json!({"iss": "instance-01"}))
            .unwrap()
    }

    fn verify_as(
        jws: &str,
        keys: &[PeerKey],
        algorithm: PeerKeyAlgorithm,
    ) -> Result<String, PeerRequestRejection> {
        verify_typed_jws(jws, keys, TYP, algorithm).map(|(kid, _)| kid)
    }

    #[test]
    fn each_algorithm_verifies_with_the_stored_key_of_that_algorithm() {
        let keys = dual_keys();

        assert_eq!(
            verify_as(
                &sign(&classical_signer()),
                &keys,
                PeerKeyAlgorithm::EdDsa
            ),
            Ok("1".to_string())
        );
        assert_eq!(
            verify_as(
                &sign(&post_quantum_signer()),
                &keys,
                PeerKeyAlgorithm::MlDsa65
            ),
            Ok("1".to_string())
        );
    }

    #[test]
    fn a_carrier_refuses_the_other_algorithm() {
        let keys = dual_keys();

        assert_eq!(
            verify_as(
                &sign(&classical_signer()),
                &keys,
                PeerKeyAlgorithm::MlDsa65
            ),
            Err(PeerRequestRejection::UnsupportedAlgorithm)
        );
        assert_eq!(
            verify_as(
                &sign(&post_quantum_signer()),
                &keys,
                PeerKeyAlgorithm::EdDsa
            ),
            Err(PeerRequestRejection::UnsupportedAlgorithm)
        );
    }

    #[test]
    fn a_kid_stored_under_the_other_algorithm_only_is_unknown() {
        let classical_only: Vec<PeerKey> = dual_keys()
            .into_iter()
            .filter(|key| key.alg == "EdDSA")
            .collect();

        assert_eq!(
            verify_as(
                &sign(&post_quantum_signer()),
                &classical_only,
                PeerKeyAlgorithm::MlDsa65
            ),
            Err(PeerRequestRejection::UnknownKid("1".to_string()))
        );
    }

    /// ML-DSA signing is randomized: two signatures of one message differ
    /// and both verify
    #[test]
    fn either_signature_of_the_same_message_verifies() {
        let first = sign(&post_quantum_signer());
        let second = sign(&post_quantum_signer());
        let (message, _) = first.rsplit_once('.').unwrap();
        let (_, other_signature) = second.rsplit_once('.').unwrap();

        assert_ne!(first, second);
        assert!(verify_as(
            &format!("{message}.{other_signature}"),
            &dual_keys(),
            PeerKeyAlgorithm::MlDsa65
        )
        .is_ok());
    }

    #[test]
    fn a_tampered_post_quantum_signature_or_stored_key_is_refused() {
        let jws = sign(&post_quantum_signer());
        let mut tampered = jws.clone();
        tampered.replace_range(tampered.len() - 8.., "AAAAAAAA");
        let mut corrupted = dual_keys();
        corrupted[1].public_key.truncate(100);

        assert_eq!(
            verify_as(&tampered, &dual_keys(), PeerKeyAlgorithm::MlDsa65),
            Err(PeerRequestRejection::BadSignature)
        );
        assert_eq!(
            verify_as(&jws, &corrupted, PeerKeyAlgorithm::MlDsa65),
            Err(PeerRequestRejection::BadSignature)
        );
    }

    #[test]
    fn a_stored_key_of_an_unknown_algorithm_never_verifies() {
        let mut keys = dual_keys();
        keys[0].alg = "ES256".to_string();

        assert_eq!(
            verify_as(
                &sign(&classical_signer()),
                &keys,
                PeerKeyAlgorithm::EdDsa
            ),
            Err(PeerRequestRejection::UnknownKid("1".to_string()))
        );
    }
}
