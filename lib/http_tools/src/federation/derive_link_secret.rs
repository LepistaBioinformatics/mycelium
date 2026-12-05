use super::LinkSecretKey;
use crate::models::VersionedEd25519Signer;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use mycelium_base::utils::errors::{execution_err, MappedErrors};
use serde::Serialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

/// What a secret derived for a link consent is used for
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkSecretPurpose {
    /// The PKCE verifier of the issuer's own hosted login exchange
    Pkce,
    /// The token binding the confirmation form to its consent
    Csrf,
}

impl LinkSecretPurpose {
    /// The purpose as it enters the derivation
    fn label(self) -> &'static [u8] {
        match self {
            Self::Pkce => b"pkce",
            Self::Csrf => b"csrf",
        }
    }
}

#[derive(Serialize)]
struct LinkSecretInput {
    purpose: LinkSecretPurpose,
    consent: Uuid,
}

/// A secret bound to one consent, derived from the link secret key
///
/// HKDF-SHA256 under the label `mycelium/federation/link-secret/v1`, with
/// the purpose and the consent id as info, Base64URL without padding (43
/// characters, a valid PKCE verifier). Every pod holding the same shared
/// secret derives the same value and nothing is stored; without the secret
/// it cannot be computed from the consent id. No signature is involved, so
/// the value does not depend on a signature algorithm being deterministic.
///
pub fn derive_link_secret(
    key: &LinkSecretKey,
    purpose: LinkSecretPurpose,
    consent_id: Uuid,
) -> Result<String, MappedErrors> {
    key.expand(&[b"/", purpose.label(), b"/", consent_id.as_bytes()])
        .map(|secret| URL_SAFE_NO_PAD.encode(secret))
        .ok_or_else(|| execution_err("link_secret_derivation_failed"))
}

/// The secret as releases before the HKDF derivation computed it: SHA-256
/// of the federation key's EdDSA signature over the purpose and the consent
fn derive_previous_link_secret(
    signer: &VersionedEd25519Signer,
    purpose: LinkSecretPurpose,
    consent_id: Uuid,
) -> Result<String, MappedErrors> {
    let signature = signer.sign_claims(&LinkSecretInput {
        purpose,
        consent: consent_id,
    })?;

    Ok(URL_SAFE_NO_PAD.encode(Sha256::digest(signature.as_bytes())))
}

/// Constant-time check of a submitted secret
///
/// Also accepts the previous, signature-based value, so a consent opened by
/// a pod of the previous release during a rolling deploy still completes.
/// This acceptance, with `previous_signer`, is removed in the next major.
///
pub fn link_secret_matches(
    key: &LinkSecretKey,
    previous_signer: &VersionedEd25519Signer,
    purpose: LinkSecretPurpose,
    consent_id: Uuid,
    candidate: &str,
) -> bool {
    let current = derive_link_secret(key, purpose, consent_id);
    let previous =
        derive_previous_link_secret(previous_signer, purpose, consent_id);

    bool::from(
        same_secret(current, candidate) | same_secret(previous, candidate),
    )
}

fn same_secret(
    secret: Result<String, MappedErrors>,
    candidate: &str,
) -> subtle::Choice {
    secret
        .map(|secret| secret.as_bytes().ct_eq(candidate.as_bytes()))
        .unwrap_or(subtle::Choice::from(0))
}

/// The S256 PKCE challenge of a verifier (RFC 7636 §4.2)
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::KeyDerivationPurpose;
    use myc_core::domain::dtos::profile_signature::SigningKeyVersion;

    const SECRET: &[u8] = b"test-only-secret";

    fn key(secret: &[u8]) -> LinkSecretKey {
        LinkSecretKey::derive_from_secret(secret).unwrap()
    }

    fn signer(secret: &[u8]) -> VersionedEd25519Signer {
        VersionedEd25519Signer::derive_from_secret(
            SigningKeyVersion::try_from(1).unwrap(),
            secret,
            KeyDerivationPurpose::Federation,
        )
        .unwrap()
    }

    fn derive(
        secret: &[u8],
        purpose: LinkSecretPurpose,
        consent: Uuid,
    ) -> String {
        derive_link_secret(&key(secret), purpose, consent).unwrap()
    }

    #[test]
    fn two_instances_holding_the_same_secret_agree() {
        let consent = Uuid::from_u128(1);

        assert_eq!(
            derive(SECRET, LinkSecretPurpose::Pkce, consent),
            derive(SECRET, LinkSecretPurpose::Pkce, consent)
        );
    }

    #[test]
    fn the_secret_is_bound_to_key_purpose_and_consent() {
        let consent = Uuid::from_u128(1);
        let pkce = derive(SECRET, LinkSecretPurpose::Pkce, consent);

        for other in [
            derive(SECRET, LinkSecretPurpose::Csrf, consent),
            derive(SECRET, LinkSecretPurpose::Pkce, Uuid::from_u128(2)),
            derive(b"another", LinkSecretPurpose::Pkce, consent),
        ] {
            assert_ne!(other, pkce);
        }
    }

    /// RFC 7636 section 4.1: 43 to 128 unreserved characters
    #[test]
    fn the_secret_is_a_valid_pkce_verifier() {
        for consent in [Uuid::nil(), Uuid::from_u128(1), Uuid::max()] {
            let verifier = derive(SECRET, LinkSecretPurpose::Pkce, consent);

            assert_eq!(verifier.len(), 43);
            assert!(verifier
                .chars()
                .all(|one| one.is_ascii_alphanumeric() || "-_".contains(one)));
        }
    }

    #[test]
    fn the_secret_no_longer_is_the_signature_based_value() {
        let consent = Uuid::from_u128(1);
        let previous = derive_previous_link_secret(
            &signer(SECRET),
            LinkSecretPurpose::Pkce,
            consent,
        )
        .unwrap();

        assert_eq!(previous.len(), 43);
        assert_ne!(derive(SECRET, LinkSecretPurpose::Pkce, consent), previous);
    }

    #[test]
    fn only_the_derived_secret_matches() {
        let consent = Uuid::from_u128(1);
        let csrf = derive(SECRET, LinkSecretPurpose::Csrf, consent);
        let matches = |candidate: &str| {
            link_secret_matches(
                &key(SECRET),
                &signer(SECRET),
                LinkSecretPurpose::Csrf,
                consent,
                candidate,
            )
        };

        assert!(matches(&csrf));
        assert!(!matches("x"));
        assert!(!matches(""));
        assert!(!matches(&derive(SECRET, LinkSecretPurpose::Pkce, consent)));
        assert!(!matches(&derive(
            b"another",
            LinkSecretPurpose::Csrf,
            consent
        )));
    }

    #[test]
    fn the_previous_signature_based_secret_still_matches() {
        let consent = Uuid::from_u128(1);
        let previous = |secret: &[u8], purpose| {
            derive_previous_link_secret(&signer(secret), purpose, consent)
                .unwrap()
        };
        let matches = |candidate: &str| {
            link_secret_matches(
                &key(SECRET),
                &signer(SECRET),
                LinkSecretPurpose::Csrf,
                consent,
                candidate,
            )
        };

        assert!(matches(&previous(SECRET, LinkSecretPurpose::Csrf)));
        assert!(!matches(&previous(SECRET, LinkSecretPurpose::Pkce)));
        assert!(!matches(&previous(b"another", LinkSecretPurpose::Csrf)));
    }

    #[test]
    fn the_challenge_follows_rfc_7636() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
