use crate::functions::{derive_signing_seed, SIGNING_SEED_BYTES};

use aws_lc_rs::hkdf::{Salt, HKDF_SHA256};
use std::fmt::{Debug, Formatter, Result as FmtResult};

/// HKDF domain separation label of every link secret
///
/// Part of the secrets: changing it changes every derived value.
///
const LINK_SECRET_LABEL: &[u8] = b"mycelium/federation/link-secret/v1";

/// Length of a derived link secret: 43 Base64URL characters once encoded
pub(super) const LINK_SECRET_BYTES: usize = 32;

/// The key the secrets of link consents are derived from
///
/// HKDF-SHA256 of the shared secret the federation keys come from, under
/// its own label: independent of every signing key and of the HMAC use of
/// that secret. Deterministic, so every replica holding the same secret
/// derives the same link secrets and nothing is stored. Only ever in memory.
///
#[derive(Clone)]
pub struct LinkSecretKey([u8; SIGNING_SEED_BYTES]);

impl LinkSecretKey {
    /// `None` when the derivation itself fails
    pub fn derive_from_secret(secret: &[u8]) -> Option<Self> {
        derive_signing_seed(secret, LINK_SECRET_LABEL).map(Self)
    }

    /// One secret per `info`: HKDF-SHA256 expansion under the link secret
    /// label followed by the parts of `info`
    pub(super) fn expand(
        &self,
        info: &[&[u8]],
    ) -> Option<[u8; LINK_SECRET_BYTES]> {
        let mut labelled = vec![LINK_SECRET_LABEL];
        labelled.extend_from_slice(info);
        let mut secret = [0u8; LINK_SECRET_BYTES];

        Salt::new(HKDF_SHA256, &[])
            .extract(&self.0)
            .expand(&labelled, HKDF_SHA256)
            .ok()?
            .fill(&mut secret)
            .ok()?;

        Some(secret)
    }
}

impl Debug for LinkSecretKey {
    fn fmt(&self, formatter: &mut Formatter) -> FmtResult {
        formatter.write_str("LinkSecretKey(<redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::KeyDerivationPurpose;

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";

    fn key(secret: &[u8]) -> LinkSecretKey {
        LinkSecretKey::derive_from_secret(secret).unwrap()
    }

    #[test]
    fn two_replicas_holding_the_same_secret_derive_the_same_secrets() {
        let info: [&[u8]; 2] = [b"pkce", b"consent-01"];

        assert_eq!(key(SECRET).expand(&info), key(SECRET).expand(&info));
        assert!(key(SECRET).expand(&info).is_some());
    }

    #[test]
    fn the_secret_depends_on_the_shared_secret_and_on_every_part_of_info() {
        let derived = key(SECRET).expand(&[b"pkce", b"consent-01"]);

        assert_ne!(
            key(b"another secret").expand(&[b"pkce", b"consent-01"]),
            derived
        );
        assert_ne!(key(SECRET).expand(&[b"csrf", b"consent-01"]), derived);
        assert_ne!(key(SECRET).expand(&[b"pkce", b"consent-02"]), derived);
    }

    #[test]
    fn the_key_is_independent_of_the_signing_seeds() {
        let key = key(SECRET);

        for label in [
            KeyDerivationPurpose::Federation.ed25519_label(),
            KeyDerivationPurpose::Federation.ml_dsa_65_label(),
        ] {
            assert_ne!(Some(key.0), derive_signing_seed(SECRET, label));
        }
    }

    #[test]
    fn debug_never_shows_the_key() {
        assert_eq!(format!("{:?}", key(SECRET)), "LinkSecretKey(<redacted>)");
    }
}
