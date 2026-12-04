use super::{ClaimsSigner, KeyDerivationPurpose, MlDsaPublicJwk};
use crate::functions::{
    derive_signing_seed, verify_ml_dsa_signature, SIGNING_SEED_BYTES,
};

use aws_lc_rs::signature::{KeyPair, PqdsaKeyPair, ML_DSA_65_SIGNING};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use myc_core::domain::dtos::{
    native_error_codes::NativeErrorCodes, profile_signature::SigningKeyVersion,
};
use mycelium_base::utils::errors::{execution_err, MappedErrors};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt::{Debug, Formatter, Result as FmtResult};

/// An ML-DSA-65 private key prepared for signing, tagged with its version
///
/// The post-quantum counterpart of `VersionedEd25519Signer`: derived from
/// the same shared secret under its own label, published under the same
/// `kid`. Signing emits a compact JWS with `alg: ML-DSA-65` (RFC 9964),
/// built here because no JOSE library in the workspace knows the algorithm.
///
/// ML-DSA signing is randomized: two signatures of the same claims differ,
/// and both verify. Construction signs and verifies a throwaway message, so
/// an unusable key stops the boot instead of failing a request.
///
pub struct VersionedMlDsaSigner {
    version: SigningKeyVersion,
    pair: PqdsaKeyPair,
    public_jwk: MlDsaPublicJwk,
}

#[derive(Serialize)]
struct SelfTestClaims {
    self_test: bool,
}

impl VersionedMlDsaSigner {
    /// Derive the signing key of one version and purpose from a shared secret
    ///
    /// Deterministic: every gateway replica holding the same secret derives
    /// the same key pair. The private key only ever exists in memory.
    ///
    pub fn derive_from_secret(
        version: SigningKeyVersion,
        secret: &[u8],
        purpose: KeyDerivationPurpose,
    ) -> Result<Self, MappedErrors> {
        let seed = derive_signing_seed(secret, purpose.ml_dsa_65_label())
            .ok_or_else(|| invalid_key(version, "derivation"))?;

        Self::from_seed(version, &seed)
    }

    /// Build the signer of one version from its 32-byte ML-DSA seed
    ///
    /// The seed is the whole private key (FIPS 204 key generation input).
    /// The gateway only ever derives it; the contract tests pass fixed ones.
    ///
    pub fn from_seed(
        version: SigningKeyVersion,
        seed: &[u8; SIGNING_SEED_BYTES],
    ) -> Result<Self, MappedErrors> {
        let pair = PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, seed)
            .map_err(|_| invalid_key(version, "key_generation"))?;
        let public_jwk =
            MlDsaPublicJwk::new(version, pair.public_key().as_ref())
                .ok_or_else(|| invalid_key(version, "public_key_derivation"))?;

        let signer = Self {
            version,
            pair,
            public_jwk,
        };
        signer.self_test()?;

        Ok(signer)
    }

    pub fn version(&self) -> SigningKeyVersion {
        self.version
    }

    /// The public half of this key, as published in a JWKS
    pub fn public_jwk(&self) -> &MlDsaPublicJwk {
        &self.public_jwk
    }

    /// Sign arbitrary claims as a compact ML-DSA-65 JWS carrying this `kid`
    pub fn sign_claims<T: Serialize>(
        &self,
        claims: &T,
    ) -> Result<String, MappedErrors> {
        self.sign_typed_claims(None, claims)
    }

    /// Like `sign_claims`, with an explicit `typ` in the protected header
    pub fn sign_typed_claims<T: Serialize>(
        &self,
        typ: Option<&str>,
        claims: &T,
    ) -> Result<String, MappedErrors> {
        let payload =
            serde_json::to_vec(claims).map_err(|_| encoding_failed())?;
        let signing_input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(self.protected_header(typ).to_string()),
            URL_SAFE_NO_PAD.encode(payload)
        );
        let signature = self.sign(signing_input.as_bytes())?;

        Ok(format!(
            "{signing_input}.{}",
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    fn protected_header(&self, typ: Option<&str>) -> Value {
        let mut header = json!({
            "alg": MlDsaPublicJwk::algorithm(),
            "kid": self.version.to_string(),
        });
        if let Some(typ) = typ {
            header["typ"] = json!(typ);
        }

        header
    }

    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, MappedErrors> {
        let mut signature = vec![0u8; self.pair.algorithm().signature_len()];
        let written = self
            .pair
            .sign(message, &mut signature)
            .map_err(|_| encoding_failed())?;
        signature.truncate(written);

        Ok(signature)
    }

    /// Sign a throwaway message and verify it with the published key
    fn self_test(&self) -> Result<(), MappedErrors> {
        let failed = || invalid_key(self.version, "self_test_signature");
        let token = self
            .sign_claims(&SelfTestClaims { self_test: true })
            .map_err(|_| failed())?;
        let (message, signature) = token.rsplit_once('.').ok_or_else(failed)?;
        let signature =
            URL_SAFE_NO_PAD.decode(signature).map_err(|_| failed())?;

        verify_ml_dsa_signature(
            MlDsaPublicJwk::PARAMETER_SET,
            self.public_jwk.public_key(),
            message.as_bytes(),
            &signature,
        )
        .then_some(())
        .ok_or_else(failed)
    }
}

impl ClaimsSigner for VersionedMlDsaSigner {
    fn sign_typed_claims<T: Serialize>(
        &self,
        typ: Option<&str>,
        claims: &T,
    ) -> Result<String, MappedErrors> {
        VersionedMlDsaSigner::sign_typed_claims(self, typ, claims)
    }
}

fn encoding_failed() -> MappedErrors {
    execution_err("profile_signature_encoding_failed")
        .with_code(NativeErrorCodes::MYC00042)
}

/// Sanitized error: names the version and failing step, never the key
fn invalid_key(version: SigningKeyVersion, step: &str) -> MappedErrors {
    execution_err(format!(
        "post_quantum_signing_key_invalid: version {version}, step {step}"
    ))
    .with_code(NativeErrorCodes::MYC00041)
}

impl Debug for VersionedMlDsaSigner {
    fn fmt(&self, formatter: &mut Formatter) -> FmtResult {
        formatter
            .debug_struct("VersionedMlDsaSigner")
            .field("version", &self.version)
            .field("key", &"<redacted>")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::functions::{decode_segment, split_jws};

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";

    fn version(value: u32) -> SigningKeyVersion {
        SigningKeyVersion::try_from(value).unwrap()
    }

    fn derive(
        secret: &[u8],
        purpose: KeyDerivationPurpose,
    ) -> VersionedMlDsaSigner {
        VersionedMlDsaSigner::derive_from_secret(version(7), secret, purpose)
            .unwrap()
    }

    fn profile_signer() -> VersionedMlDsaSigner {
        derive(SECRET, KeyDerivationPurpose::ProfileSigning)
    }

    fn verifies(token: &str, key: &MlDsaPublicJwk) -> bool {
        let (message, signature) = token.rsplit_once('.').unwrap();

        verify_ml_dsa_signature(
            MlDsaPublicJwk::PARAMETER_SET,
            key.public_key(),
            message.as_bytes(),
            &URL_SAFE_NO_PAD.decode(signature).unwrap(),
        )
    }

    #[test]
    fn signs_a_compact_jws_with_ml_dsa_65_and_kid() {
        let token = profile_signer()
            .sign_claims(&SelfTestClaims { self_test: true })
            .unwrap();
        let segments = split_jws(&token).unwrap();
        let header = decode_segment(segments.header).unwrap();
        let payload = decode_segment(segments.payload).unwrap();

        assert_eq!(header["alg"], "ML-DSA-65");
        assert_eq!(header["kid"], "7");
        assert!(header.get("typ").is_none());
        assert_eq!(payload["self_test"], true);
        assert_eq!(
            URL_SAFE_NO_PAD.decode(segments.signature).unwrap().len(),
            3309
        );
    }

    #[test]
    fn a_typ_is_written_only_when_asked_for() {
        let token = profile_signer()
            .sign_typed_claims(
                Some("mycelium-peer-request+jwt"),
                &SelfTestClaims { self_test: true },
            )
            .unwrap();
        let header = decode_segment(split_jws(&token).unwrap().header).unwrap();

        assert_eq!(header["typ"], "mycelium-peer-request+jwt");
    }

    /// Signatures are randomized, so replicas are compared by what they
    /// verify, never by the bytes they produce
    #[test]
    fn replicas_with_the_same_secret_verify_each_other() {
        let first = profile_signer();
        let second = profile_signer();
        let claims = SelfTestClaims { self_test: true };

        assert_eq!(first.public_jwk(), second.public_jwk());
        assert!(verifies(
            &first.sign_claims(&claims).unwrap(),
            second.public_jwk()
        ));
        assert!(verifies(
            &second.sign_claims(&claims).unwrap(),
            first.public_jwk()
        ));
    }

    #[test]
    fn each_secret_and_purpose_derives_an_independent_key() {
        let profile = profile_signer();
        let federation = derive(SECRET, KeyDerivationPurpose::Federation);
        let other =
            derive(b"another secret", KeyDerivationPurpose::ProfileSigning);
        let token = profile
            .sign_claims(&SelfTestClaims { self_test: true })
            .unwrap();

        assert!(verifies(&token, profile.public_jwk()));
        assert!(!verifies(&token, federation.public_jwk()));
        assert!(!verifies(&token, other.public_jwk()));
    }

    #[test]
    fn a_tampered_payload_fails_verification() {
        let signer = profile_signer();
        let token = signer
            .sign_claims(&SelfTestClaims { self_test: true })
            .unwrap();
        let forged = signer
            .sign_claims(&SelfTestClaims { self_test: false })
            .unwrap();
        let parts: Vec<&str> = token.split('.').collect();
        let forged_parts: Vec<&str> = forged.split('.').collect();
        let tampered = format!("{}.{}.{}", parts[0], forged_parts[1], parts[2]);

        assert!(!verifies(&tampered, signer.public_jwk()));
    }

    #[test]
    fn debug_never_shows_key_material() {
        let rendered = format!("{:?}", profile_signer());

        assert!(rendered.contains("<redacted>"));
        assert!(rendered.len() < 128, "{rendered}");
    }
}
