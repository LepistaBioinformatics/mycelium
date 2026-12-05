use super::{
    assertion_claims::AssertionKindOnly, read_jws_segments::decode_claims,
    verify_dual_typed_jws::verify_dual_typed_jws, AssertionClaims,
    ExpectedAssertion, PeerRequestRejection, ASSERTION_TYP,
};

use myc_core::domain::dtos::federation::PeerKey;
use serde::de::DeserializeOwned;

/// Verify a peer's assertion against its stored keys (FED-14)
///
/// `jws` is pinned to EdDSA, `typ` to `ASSERTION_TYP`; the issuer, the
/// audience, the subject and the lifetime must be the expected ones. When
/// the stored keys include an ML-DSA-65 key, `post_quantum_jws` (the
/// answer's `assertionPq`) is required over the same claims; otherwise it is
/// not read. The
/// envelope knows nothing of the payload (FED-38): the expected kind is read
/// first, and another kind is `UnknownKind`, for the caller to ignore
/// (FED-41).
///
pub fn verify_assertion<P: DeserializeOwned>(
    jws: &str,
    post_quantum_jws: Option<&str>,
    keys: &[PeerKey],
    expected: &ExpectedAssertion,
) -> Result<AssertionClaims<P>, PeerRequestRejection> {
    let (_, payload) =
        verify_dual_typed_jws(jws, post_quantum_jws, keys, ASSERTION_TYP)?;
    let found: AssertionKindOnly = decode_claims(payload)?;
    if found.kind != expected.kind {
        return Err(PeerRequestRejection::UnknownKind(found.kind));
    }
    let claims: AssertionClaims<P> = decode_claims(payload)?;

    check_binding(&claims, expected)?;
    check_lifetime(&claims, expected)?;

    Ok(claims)
}

fn check_binding<P>(
    claims: &AssertionClaims<P>,
    expected: &ExpectedAssertion,
) -> Result<(), PeerRequestRejection> {
    if claims.aud != expected.audience {
        return Err(PeerRequestRejection::WrongAudience);
    }
    if claims.iss != expected.issuer || claims.sub != expected.subject {
        return Err(PeerRequestRejection::WrongSubject);
    }

    Ok(())
}

fn check_lifetime<P>(
    claims: &AssertionClaims<P>,
    expected: &ExpectedAssertion,
) -> Result<(), PeerRequestRejection> {
    if claims.exp <= claims.iat {
        return Err(PeerRequestRejection::Malformed);
    }
    if expected.now >= claims.exp {
        return Err(PeerRequestRejection::Expired);
    }
    if claims.iat > expected.now.saturating_add(expected.tolerance_secs) {
        return Err(PeerRequestRejection::IssuedInFuture);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::federation::peer_signing_test_keys::{
        classical_keys, classical_signer, dual_keys, post_quantum_signer,
    };
    use crate::federation::{sign_assertion, sign_link_state, LinkStateClaims};
    use crate::models::{KeyDerivationPurpose, VersionedEd25519Signer};

    use chrono::Local;
    use myc_core::domain::dtos::{
        federation::ProfileAssertion, profile_signature::SigningKeyVersion,
    };
    use uuid::Uuid;

    const NOW: u64 = 1_800_000_000;

    fn signer(secret: &[u8]) -> VersionedEd25519Signer {
        VersionedEd25519Signer::derive_from_secret(
            SigningKeyVersion::try_from(1).unwrap(),
            secret,
            KeyDerivationPurpose::Federation,
        )
        .unwrap()
    }

    fn issuer() -> Uuid {
        Uuid::from_u128(0x1111_1111_1111_4111_8111_1111_1111_1111)
    }

    fn consumer() -> Uuid {
        Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2222)
    }

    fn keys_of(signer: &VersionedEd25519Signer) -> Vec<PeerKey> {
        vec![PeerKey {
            peer_id: Uuid::nil(),
            kid: signer.version().to_string(),
            alg: "EdDSA".to_string(),
            public_key: signer.public_jwk().x(),
            fetched_at: Local::now(),
            expires_at: None,
        }]
    }

    fn claims() -> AssertionClaims {
        AssertionClaims {
            iss: issuer(),
            aud: consumer(),
            sub: "subject-ref-01".to_string(),
            iat: NOW,
            exp: NOW + 60,
            jti: Uuid::from_u128(7),
            kind: "profile.v1".to_string(),
            payload: ProfileAssertion::default(),
        }
    }

    fn expected(now: u64) -> ExpectedAssertion {
        ExpectedAssertion {
            issuer: issuer(),
            audience: consumer(),
            subject: "subject-ref-01".to_string(),
            kind: "profile.v1".to_string(),
            now,
            tolerance_secs: 30,
        }
    }

    fn refusal(claims: &AssertionClaims, now: u64) -> PeerRequestRejection {
        let signer = signer(b"test-only-secret");
        let jws = sign_assertion(&signer, claims).unwrap();
        verify_assertion::<ProfileAssertion>(
            &jws,
            None,
            &keys_of(&signer),
            &expected(now),
        )
        .unwrap_err()
    }

    #[test]
    fn a_signed_assertion_round_trips() {
        let signer = signer(b"test-only-secret");
        let jws = sign_assertion(&signer, &claims()).unwrap();

        let verified: AssertionClaims =
            verify_assertion(&jws, None, &keys_of(&signer), &expected(NOW))
                .unwrap();

        assert_eq!(verified, claims());
    }

    #[test]
    fn a_foreign_audience_issuer_or_subject_is_refused() {
        let mut elsewhere = claims();
        elsewhere.aud = issuer();
        let mut other_issuer = claims();
        other_issuer.iss = consumer();
        let mut other_subject = claims();
        other_subject.sub = "subject-ref-02".to_string();

        assert_eq!(
            refusal(&elsewhere, NOW),
            PeerRequestRejection::WrongAudience
        );
        assert_eq!(
            refusal(&other_issuer, NOW),
            PeerRequestRejection::WrongSubject
        );
        assert_eq!(
            refusal(&other_subject, NOW),
            PeerRequestRejection::WrongSubject
        );
    }

    #[test]
    fn an_expired_or_future_assertion_is_refused() {
        assert_eq!(refusal(&claims(), NOW + 60), PeerRequestRejection::Expired);
        assert_eq!(
            refusal(&claims(), NOW - 31),
            PeerRequestRejection::IssuedInFuture
        );
    }

    #[test]
    fn a_link_state_or_a_foreign_key_is_refused() {
        let signer = signer(b"test-only-secret");
        let state = LinkStateClaims {
            iss: issuer(),
            aud: consumer(),
            iat: NOW,
            exp: NOW + 60,
            jti: Uuid::from_u128(7),
            email: "user-01@example.com".to_string(),
            return_url: "https://myc-02.example.com/done".to_string(),
        };
        let state_jws = sign_link_state(&signer, &state).unwrap();
        let jws = sign_assertion(&signer, &claims()).unwrap();
        let stranger = keys_of(&self::signer(b"another-secret"));

        assert_eq!(
            verify_assertion::<ProfileAssertion>(
                &state_jws,
                None,
                &keys_of(&signer),
                &expected(NOW)
            ),
            Err(PeerRequestRejection::WrongType)
        );
        assert_eq!(
            verify_assertion::<ProfileAssertion>(
                &jws,
                None,
                &stranger,
                &expected(NOW)
            ),
            Err(PeerRequestRejection::BadSignature)
        );
    }

    #[test]
    fn another_kind_is_recognized_as_such_not_as_malformed() {
        let signer = signer(b"test-only-secret");
        let other = AssertionClaims {
            kind: "tenant-directory.v1".to_string(),
            payload: serde_json::json!({ "tenants": [] }),
            iss: issuer(),
            aud: consumer(),
            sub: "subject-ref-01".to_string(),
            iat: NOW,
            exp: NOW + 60,
            jti: Uuid::from_u128(8),
        };
        let jws = sign_assertion(&signer, &other).unwrap();

        assert_eq!(
            verify_assertion::<ProfileAssertion>(
                &jws,
                None,
                &keys_of(&signer),
                &expected(NOW)
            ),
            Err(PeerRequestRejection::UnknownKind(
                "tenant-directory.v1".to_string()
            ))
        );
    }

    // ? -----------------------------------------------------------------------
    // ? Dual-signed assertions
    // ? -----------------------------------------------------------------------

    fn dual_signed(claims: &AssertionClaims) -> (String, String) {
        (
            sign_assertion(&classical_signer(), claims).unwrap(),
            sign_assertion(&post_quantum_signer(), claims).unwrap(),
        )
    }

    fn verify_dual(
        jws: &str,
        post_quantum_jws: Option<&str>,
        keys: &[PeerKey],
    ) -> Result<AssertionClaims, PeerRequestRejection> {
        verify_assertion(jws, post_quantum_jws, keys, &expected(NOW))
    }

    #[test]
    fn a_dual_signed_assertion_verifies_for_an_issuer_with_ml_dsa_keys() {
        let (jws, post_quantum_jws) = dual_signed(&claims());

        assert_eq!(
            verify_dual(&jws, Some(&post_quantum_jws), &dual_keys()),
            Ok(claims())
        );
    }

    #[test]
    fn an_issuer_with_ml_dsa_keys_must_send_the_second_signature() {
        let (jws, _) = dual_signed(&claims());

        assert_eq!(
            verify_dual(&jws, None, &dual_keys()),
            Err(PeerRequestRejection::MissingPostQuantumSignature)
        );
        assert_eq!(
            verify_dual(&jws, Some(&jws), &dual_keys()),
            Err(PeerRequestRejection::InvalidPostQuantumSignature)
        );
    }

    #[test]
    fn a_second_signature_over_another_payload_is_refused() {
        let (jws, _) = dual_signed(&claims());
        let mut other = claims();
        other.jti = Uuid::from_u128(8);
        let (_, other_post_quantum_jws) = dual_signed(&other);

        assert_eq!(
            verify_dual(&jws, Some(&other_post_quantum_jws), &dual_keys()),
            Err(PeerRequestRejection::PostQuantumClaimsMismatch)
        );
    }

    #[test]
    fn the_old_shape_verifies_for_an_issuer_with_ed25519_keys_only() {
        let (jws, post_quantum_jws) = dual_signed(&claims());

        assert_eq!(verify_dual(&jws, None, &classical_keys()), Ok(claims()));
        assert_eq!(
            verify_dual(&jws, Some(&post_quantum_jws), &classical_keys()),
            Ok(claims())
        );
    }
}
