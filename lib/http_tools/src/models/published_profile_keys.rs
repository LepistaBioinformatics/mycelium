use super::{Ed25519PublicJwk, MlDsaPublicJwk};

use myc_core::domain::dtos::profile_signature::{
    JwksMaxAgeSeconds, SigningKeyVersion,
};
use serde_json::{json, Value};
use std::sync::Arc;

/// JOSE algorithm name of the Ed25519 entries
const ED25519_ALGORITHM: &str = "EdDSA";

/// The profile JWKS the gateway publishes to downstream verifiers
///
/// Built once at boot from every configured signing key (not only the
/// primary), so a downstream already knows the next key before the gateway
/// starts signing with it. The body is serialized once; the route only
/// returns it. `Disabled` when the gateway does not sign profiles.
///
#[derive(Clone, Debug)]
pub enum PublishedProfileKeys {
    Disabled,
    Enabled {
        body: Arc<str>,
        max_age: JwksMaxAgeSeconds,
    },
}

impl PublishedProfileKeys {
    /// The document listing every key, ordered by `(kid, alg)`
    ///
    /// One `kid` names up to two keys, told apart by `alg` (RFC 7517 section
    /// 4.5). With no post-quantum key the document is exactly the Ed25519
    /// one.
    ///
    pub fn new(
        keys: &[Ed25519PublicJwk],
        post_quantum_keys: &[MlDsaPublicJwk],
        max_age: JwksMaxAgeSeconds,
    ) -> Self {
        let mut entries: Vec<(SigningKeyVersion, &str, Value)> = keys
            .iter()
            .map(|key| (key.version(), ED25519_ALGORITHM, key.to_json()))
            .chain(post_quantum_keys.iter().map(|key| {
                (key.version(), MlDsaPublicJwk::algorithm(), key.to_json())
            }))
            .collect();
        entries.sort_by_key(|(version, algorithm, _)| (*version, *algorithm));

        let document = json!({
            "keys": entries
                .into_iter()
                .map(|(_, _, jwk)| jwk)
                .collect::<Vec<Value>>(),
        });

        Self::Enabled {
            body: Arc::from(document.to_string()),
            max_age,
        }
    }

    /// Value of the `Cache-Control` response header
    pub fn cache_control(max_age: JwksMaxAgeSeconds) -> String {
        format!("public, max-age={}", max_age.value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(version: u32, byte: u8) -> Ed25519PublicJwk {
        Ed25519PublicJwk::new(
            SigningKeyVersion::try_from(version).unwrap(),
            [byte; 32],
        )
    }

    #[test]
    fn publishes_every_key_sorted_by_version() {
        let published = PublishedProfileKeys::new(
            &[key(2, 2), key(1, 1)],
            &[],
            JwksMaxAgeSeconds::default(),
        );

        let PublishedProfileKeys::Enabled { body, max_age } = published else {
            panic!("expected an enabled key set");
        };
        let document: Value = serde_json::from_str(&body).unwrap();
        let kids: Vec<&str> = document["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|jwk| jwk["kid"].as_str().unwrap())
            .collect();

        assert_eq!(kids, ["1", "2"]);
        assert!(!body.contains("\"d\""));
        assert_eq!(
            PublishedProfileKeys::cache_control(max_age),
            "public, max-age=43200"
        );
    }

    fn post_quantum_key(version: u32) -> MlDsaPublicJwk {
        MlDsaPublicJwk::new(
            SigningKeyVersion::try_from(version).unwrap(),
            &[version as u8; 1952],
        )
        .unwrap()
    }

    fn body_of(published: PublishedProfileKeys) -> Arc<str> {
        let PublishedProfileKeys::Enabled { body, .. } = published else {
            panic!("expected an enabled key set");
        };

        body
    }

    /// The exact bytes gateway 10 served: a gateway that does not sign
    /// with ML-DSA must not move them
    #[test]
    fn without_post_quantum_keys_the_document_is_the_ed25519_one() {
        let body = body_of(PublishedProfileKeys::new(
            &[key(1, 1)],
            &[],
            JwksMaxAgeSeconds::default(),
        ));

        assert_eq!(
            &*body,
            r#"{"keys":[{"alg":"EdDSA","crv":"Ed25519","kid":"1","kty":"OKP","use":"sig","x":"AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE"}]}"#
        );
    }

    #[test]
    fn mixed_keys_are_ordered_by_kid_then_algorithm() {
        let body = body_of(PublishedProfileKeys::new(
            &[key(2, 2), key(1, 1)],
            &[post_quantum_key(2), post_quantum_key(1)],
            JwksMaxAgeSeconds::default(),
        ));
        let document: Value = serde_json::from_str(&body).unwrap();
        let entries: Vec<(&str, &str)> = document["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|jwk| {
                (jwk["kid"].as_str().unwrap(), jwk["alg"].as_str().unwrap())
            })
            .collect();

        assert_eq!(
            entries,
            [
                ("1", "EdDSA"),
                ("1", "ML-DSA-65"),
                ("2", "EdDSA"),
                ("2", "ML-DSA-65"),
            ]
        );
        assert!(!body.contains("\"d\""));
        assert!(!body.contains("\"priv\""));
    }
}
