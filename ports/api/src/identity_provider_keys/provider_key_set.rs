use super::ProviderKey;

use serde_json::Value;
use std::collections::HashMap;

/// A JWKS document with no key the gateway can verify tokens with
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnusableProviderKeySet {
    NotAKeySet,
    NoUsableKey,
}

/// The verification keys an identity provider publishes, by `kid`
///
/// Read tolerantly: an entry the gateway cannot use (another key type, an
/// encryption key, a malformed or weak key) is skipped alone, so a provider
/// that starts publishing a new kind of key next to its current ones keeps
/// working. Two usable entries sharing a `kid` are both dropped: which one a
/// token means would be ambiguous.
///
#[derive(Clone, Debug)]
pub(crate) struct ProviderKeySet {
    keys: HashMap<String, ProviderKey>,
    skipped_entries: usize,
}

impl ProviderKeySet {
    pub(crate) fn from_document(
        document: &[u8],
    ) -> Result<Self, UnusableProviderKeySet> {
        let entries = serde_json::from_slice::<Value>(document)
            .ok()
            .and_then(|parsed| parsed.get("keys").cloned())
            .and_then(|keys| keys.as_array().cloned())
            .ok_or(UnusableProviderKeySet::NotAKeySet)?;

        let mut keys: HashMap<String, ProviderKey> = HashMap::new();
        let mut ambiguous: Vec<String> = Vec::new();
        for key in entries.iter().filter_map(|e| ProviderKey::from_jwk(e).ok())
        {
            if keys.insert(key.kid().to_string(), key.clone()).is_some() {
                ambiguous.push(key.kid().to_string());
            }
        }
        for kid in &ambiguous {
            keys.remove(kid);
        }

        if keys.is_empty() {
            return Err(UnusableProviderKeySet::NoUsableKey);
        }

        Ok(Self {
            skipped_entries: entries.len() - keys.len(),
            keys,
        })
    }

    pub(crate) fn key_for(&self, kid: &str) -> Option<&ProviderKey> {
        self.keys.get(kid)
    }

    /// Entries of the document that were not kept
    pub(crate) fn skipped_entries(&self) -> usize {
        self.skipped_entries
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.keys.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_provider_keys::provider_token_test_doubles::TestProviderKey;
    use serde_json::json;

    fn document(keys: Vec<Value>) -> Vec<u8> {
        json!({ "keys": keys }).to_string().into_bytes()
    }

    #[test]
    fn keeps_every_family_and_skips_what_it_cannot_use() {
        let set = ProviderKeySet::from_document(&document(vec![
            TestProviderKey::rsa("rsa").jwk,
            TestProviderKey::ec_p256("ec").jwk,
            TestProviderKey::ed25519("okp").jwk,
            TestProviderKey::ml_dsa_65("akp").jwk,
            json!({"kty": "oct", "kid": "sym", "k": "AAAA"}),
            json!({"kty": "FUTURE", "kid": "new", "pub": "AAAA"}),
            json!("garbage"),
        ]))
        .unwrap();

        assert_eq!(set.len(), 4);
        assert_eq!(set.skipped_entries(), 3);
        for kid in ["rsa", "ec", "okp", "akp"] {
            assert!(set.key_for(kid).is_some(), "{kid}");
        }
        for kid in ["sym", "new", "absent"] {
            assert!(set.key_for(kid).is_none(), "{kid}");
        }
    }

    #[test]
    fn drops_both_entries_of_a_duplicated_kid() {
        let set = ProviderKeySet::from_document(&document(vec![
            TestProviderKey::rsa("same").jwk,
            TestProviderKey::ed25519("same").jwk,
            TestProviderKey::ed25519("other").jwk,
        ]))
        .unwrap();

        assert!(set.key_for("same").is_none());
        assert!(set.key_for("other").is_some());
    }

    #[test]
    fn refuses_a_document_without_a_usable_key() {
        use UnusableProviderKeySet::*;

        let cases = [
            (b"not json".to_vec(), NotAKeySet),
            (b"{}".to_vec(), NotAKeySet),
            (br#"{"keys": {}}"#.to_vec(), NotAKeySet),
            (document(vec![]), NoUsableKey),
            (
                document(vec![json!({"kty": "oct", "kid": "s"})]),
                NoUsableKey,
            ),
            (
                document(vec![
                    TestProviderKey::ed25519("same").jwk,
                    TestProviderKey::ed25519("same").jwk,
                ]),
                NoUsableKey,
            ),
        ];

        for (document, expected) in cases {
            assert_eq!(
                ProviderKeySet::from_document(&document).unwrap_err(),
                expected
            );
        }
    }
}
