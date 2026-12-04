use myc_core::domain::dtos::federation::{
    PeerRequestSignatures, ResolutionAnswer,
};
use myc_http_tools::{
    federation::{
        sign_assertion, sign_peer_request, AssertionClaims, LinkSecretKey,
        PeerRequest,
    },
    models::{
        Ed25519PublicJwk, MlDsaPublicJwk, VersionedEd25519Signer,
        VersionedMlDsaSigner,
    },
};
use mycelium_base::utils::errors::MappedErrors;
use serde::Serialize;
use std::sync::Arc;

/// The ML-DSA-65 federation keys of an instance signing in `dual` mode
#[derive(Clone, Debug)]
pub(crate) struct FederationPostQuantumSigning {
    pub(crate) primary: Arc<VersionedMlDsaSigner>,
    pub(crate) public_keys: Vec<MlDsaPublicJwk>,
}

impl FederationPostQuantumSigning {
    pub(crate) fn new(
        primary: VersionedMlDsaSigner,
        public_keys: Vec<MlDsaPublicJwk>,
    ) -> Self {
        Self {
            primary: Arc::new(primary),
            public_keys,
        }
    }
}

/// The federation signing keys: the primary signer and every public key
///
/// `post_quantum` is present only with `postQuantumSignatures = "dual"`:
/// then every peer request and assertion is signed twice, over the same
/// claims. `link_secrets` derives the secrets of link consents.
///
#[derive(Clone, Debug)]
pub(crate) struct FederationSigning {
    pub(crate) primary: Arc<VersionedEd25519Signer>,
    pub(crate) public_keys: Vec<Ed25519PublicJwk>,
    pub(crate) post_quantum: Option<FederationPostQuantumSigning>,
    pub(crate) link_secrets: LinkSecretKey,
}

impl FederationSigning {
    /// Sign one peer request with every key this instance signs with
    pub(crate) fn sign_peer_request(
        &self,
        request: &PeerRequest,
    ) -> Result<PeerRequestSignatures, MappedErrors> {
        let post_quantum = self
            .post_quantum
            .as_ref()
            .map(|keys| sign_peer_request(&*keys.primary, request))
            .transpose()?;

        Ok(PeerRequestSignatures {
            classical: sign_peer_request(&*self.primary, request)?,
            post_quantum,
        })
    }

    /// Sign one assertion with every key this instance signs with, as the
    /// answer a peer receives
    pub(crate) fn sign_assertion<P: Serialize>(
        &self,
        claims: &AssertionClaims<P>,
    ) -> Result<ResolutionAnswer, MappedErrors> {
        let assertion_pq = self
            .post_quantum
            .as_ref()
            .map(|keys| sign_assertion(&*keys.primary, claims))
            .transpose()?;

        Ok(ResolutionAnswer::Assertion {
            jws: sign_assertion(&*self.primary, claims)?,
            assertion_pq,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::federation::federation_signing_for_tests;
    use myc_core::domain::dtos::profile_signature::PostQuantumSignatureMode;
    use myc_http_tools::functions::{decode_segment, split_jws};
    use serde_json::Value;
    use uuid::Uuid;

    fn request() -> PeerRequest<'static> {
        PeerRequest {
            iss: Uuid::from_u128(1),
            aud: Uuid::from_u128(2),
            method: "POST",
            path: "/federation/resolve",
            body: b"{}",
            jti: "00000000-0000-4000-8000-000000000001",
            issued_at: 1_800_000_000,
            lifetime_secs: 60,
        }
    }

    fn claims() -> AssertionClaims<Value> {
        AssertionClaims {
            iss: Uuid::from_u128(1),
            aud: Uuid::from_u128(2),
            sub: "subject-ref-01".to_string(),
            iat: 1_800_000_000,
            exp: 1_800_000_060,
            jti: Uuid::from_u128(7),
            kind: "profile.v1".to_string(),
            payload: serde_json::json!({}),
        }
    }

    fn segment(jws: &str, header: bool) -> Value {
        let segments = split_jws(jws).unwrap();
        let chosen = match header {
            true => segments.header,
            false => segments.payload,
        };

        decode_segment(chosen).unwrap()
    }

    #[test]
    fn off_signs_with_ed25519_alone() {
        let signing = federation_signing_for_tests(
            b"test-only-secret",
            PostQuantumSignatureMode::Off,
        );

        let signatures = signing.sign_peer_request(&request()).unwrap();
        let answer = signing.sign_assertion(&claims()).unwrap();

        assert_eq!(signatures.post_quantum, None);
        assert!(matches!(
            answer,
            ResolutionAnswer::Assertion {
                assertion_pq: None,
                ..
            }
        ));
    }

    #[test]
    fn dual_signs_the_same_request_claims_twice_under_the_same_kid() {
        let signing = federation_signing_for_tests(
            b"test-only-secret",
            PostQuantumSignatureMode::Dual,
        );

        let signatures = signing.sign_peer_request(&request()).unwrap();
        let second = signatures.post_quantum.unwrap();

        assert_eq!(
            segment(&signatures.classical, false),
            segment(&second, false)
        );
        assert_eq!(segment(&signatures.classical, true)["alg"], "EdDSA");
        assert_eq!(segment(&second, true)["alg"], "ML-DSA-65");
        assert_eq!(
            segment(&signatures.classical, true)["kid"],
            segment(&second, true)["kid"]
        );
        assert_eq!(
            segment(&signatures.classical, true)["typ"],
            segment(&second, true)["typ"]
        );
    }

    #[test]
    fn dual_signs_the_same_assertion_claims_twice() {
        let signing = federation_signing_for_tests(
            b"test-only-secret",
            PostQuantumSignatureMode::Dual,
        );

        let ResolutionAnswer::Assertion { jws, assertion_pq } =
            signing.sign_assertion(&claims()).unwrap()
        else {
            panic!("an assertion was signed");
        };
        let second = assertion_pq.unwrap();

        assert_eq!(segment(&jws, false), segment(&second, false));
        assert_eq!(segment(&second, true)["alg"], "ML-DSA-65");
        assert_eq!(segment(&jws, true)["typ"], segment(&second, true)["typ"]);
    }
}
