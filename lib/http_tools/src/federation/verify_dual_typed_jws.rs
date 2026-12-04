use super::{verify_typed_jws::verify_typed_jws, PeerRequestRejection};
use crate::functions::decode_segment;

use myc_core::domain::dtos::federation::{PeerKey, PeerKeyAlgorithm};

/// Check what a peer signed, under every algorithm its stored keys call for
///
/// The EdDSA JWS is always verified. When the keys stored for the peer
/// include an ML-DSA-65 key, the peer signs in `dual` mode and the second
/// JWS is mandatory: it must be present, verify with a stored ML-DSA-65 key
/// and carry the same claims as the first. Dropping it is therefore not a
/// way to fall back to Ed25519 alone. For a peer with Ed25519 keys only,
/// `post_quantum_jws` is not read.
///
/// Returns the `kid` and the still-encoded payload of the EdDSA JWS.
///
pub(super) fn verify_dual_typed_jws<'a>(
    jws: &'a str,
    post_quantum_jws: Option<&str>,
    keys: &[PeerKey],
    typ: &str,
) -> Result<(String, &'a str), PeerRequestRejection> {
    let (kid, payload) =
        verify_typed_jws(jws, keys, typ, PeerKeyAlgorithm::EdDsa)?;
    if !holds_post_quantum_key(keys) {
        return Ok((kid, payload));
    }

    check_post_quantum_counterpart(post_quantum_jws, payload, keys, typ)?;

    Ok((kid, payload))
}

/// The second JWS must be there, verify with a stored ML-DSA-65 key and
/// carry the claims of `payload`
fn check_post_quantum_counterpart(
    post_quantum_jws: Option<&str>,
    payload: &str,
    keys: &[PeerKey],
    typ: &str,
) -> Result<(), PeerRequestRejection> {
    let jws = post_quantum_jws
        .ok_or(PeerRequestRejection::MissingPostQuantumSignature)?;
    let (_, post_quantum_payload) =
        verify_typed_jws(jws, keys, typ, PeerKeyAlgorithm::MlDsa65)
            .map_err(post_quantum_rejection)?;
    if decode_segment(post_quantum_payload)? != decode_segment(payload)? {
        return Err(PeerRequestRejection::PostQuantumClaimsMismatch);
    }

    Ok(())
}

fn holds_post_quantum_key(keys: &[PeerKey]) -> bool {
    keys.iter()
        .any(|key| key.algorithm() == Some(PeerKeyAlgorithm::MlDsa65))
}

/// An unknown `kid` stays what it is, so the caller may refresh the peer's
/// keys once; every other failure of the second JWS is one refusal
fn post_quantum_rejection(
    rejection: PeerRequestRejection,
) -> PeerRequestRejection {
    match rejection {
        PeerRequestRejection::UnknownKid(kid) => {
            PeerRequestRejection::UnknownKid(kid)
        }
        _ => PeerRequestRejection::InvalidPostQuantumSignature,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::federation::peer_signing_test_keys::{
        classical_keys, classical_signer, dual_keys, post_quantum_signer,
    };
    use crate::models::ClaimsSigner;
    use serde_json::{json, Value};

    const TYP: &str = "mycelium-assertion+jwt";

    fn claims() -> Value {
        json!({"iss": "instance-01", "jti": "nonce-01"})
    }

    fn sign(signer: &impl ClaimsSigner, claims: &Value) -> String {
        signer.sign_typed_claims(Some(TYP), claims).unwrap()
    }

    fn verify(
        post_quantum_jws: Option<&str>,
        keys: &[PeerKey],
    ) -> Result<String, PeerRequestRejection> {
        let jws = sign(&classical_signer(), &claims());

        verify_dual_typed_jws(&jws, post_quantum_jws, keys, TYP)
            .map(|(kid, _)| kid)
    }

    #[test]
    fn a_classical_peer_is_verified_as_before_and_the_second_jws_is_not_read() {
        assert_eq!(verify(None, &classical_keys()), Ok("1".to_string()));
        assert_eq!(
            verify(Some("not a jws"), &classical_keys()),
            Ok("1".to_string())
        );
    }

    #[test]
    fn a_dual_peer_verifies_with_both_signatures_over_the_same_claims() {
        let second = sign(&post_quantum_signer(), &claims());

        assert_eq!(verify(Some(&second), &dual_keys()), Ok("1".to_string()));
    }

    #[test]
    fn a_dual_peer_without_the_second_signature_is_refused() {
        assert_eq!(
            verify(None, &dual_keys()),
            Err(PeerRequestRejection::MissingPostQuantumSignature)
        );
    }

    #[test]
    fn a_second_signature_that_does_not_verify_is_refused() {
        let classical_again = sign(&classical_signer(), &claims());
        let untyped = post_quantum_signer()
            .sign_typed_claims(None, &claims())
            .unwrap();

        for second in ["garbage", "a.b.c", &classical_again, &untyped] {
            assert_eq!(
                verify(Some(second), &dual_keys()),
                Err(PeerRequestRejection::InvalidPostQuantumSignature),
                "{second}"
            );
        }
    }

    #[test]
    fn a_second_signature_over_other_claims_is_refused() {
        let other = json!({"iss": "instance-01", "jti": "nonce-02"});
        let second = sign(&post_quantum_signer(), &other);

        assert_eq!(
            verify(Some(&second), &dual_keys()),
            Err(PeerRequestRejection::PostQuantumClaimsMismatch)
        );
    }

    #[test]
    fn a_first_signature_that_fails_is_reported_as_itself() {
        let second = sign(&post_quantum_signer(), &claims());
        let mut keys = dual_keys();
        keys[0].kid = "2".to_string();

        assert_eq!(
            verify(Some(&second), &keys),
            Err(PeerRequestRejection::UnknownKid("1".to_string()))
        );
    }

    #[test]
    fn a_second_signature_of_an_unknown_kid_stays_an_unknown_kid() {
        let second = sign(&post_quantum_signer(), &claims());
        let mut keys = dual_keys();
        keys[1].kid = "2".to_string();

        assert_eq!(
            verify(Some(&second), &keys),
            Err(PeerRequestRejection::UnknownKid("1".to_string()))
        );
    }
}
