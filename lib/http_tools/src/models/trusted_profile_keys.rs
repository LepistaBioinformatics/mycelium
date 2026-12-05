use super::{Ed25519PublicJwk, MlDsaPublicJwk};

use jsonwebtoken::DecodingKey;
use myc_core::domain::dtos::{
    native_error_codes::NativeErrorCodes, profile_signature::SigningKeyVersion,
};
use mycelium_base::utils::errors::{dto_err, MappedErrors};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
};

/// Label used in configuration errors about a published key set
const JWKS: &str = "profile JWKS";

/// The public keys a downstream service trusts, by key version
///
/// Read from the gateway's profile JWKS, where one `kid` names up to two
/// keys told apart by their algorithm: Ed25519 and ML-DSA-65. Reading is
/// tolerant of the document and strict with each entry: an entry that is
/// not exactly one of the two key forms (another key type, a private
/// member, a wrong length, a non-canonical `kid`) is skipped, so a gateway
/// can publish key types this verifier does not know yet. A `kid` listed
/// twice for the same algorithm is ambiguous and trusted for neither. A
/// document with no usable key is refused, so the verifier keeps its last
/// valid set.
///
#[derive(Clone, Debug, Default)]
pub struct TrustedProfileKeys {
    classical: BTreeMap<SigningKeyVersion, DecodingKey>,
    post_quantum: BTreeMap<SigningKeyVersion, MlDsaPublicJwk>,
    skipped_entries: usize,
}

impl TrustedProfileKeys {
    /// Parse a JWKS document (`{"keys": [...]}`)
    pub fn from_jwks_document(document: &[u8]) -> Result<Self, MappedErrors> {
        let parsed: Value = serde_json::from_slice(document)
            .map_err(|_| invalid_verification_setting(JWKS, "is not JSON"))?;
        let entries = read_entries(&parsed)?;

        let mut reading = KeySetReading::default();
        for entry in entries {
            reading.read(entry);
        }
        let keys = reading.finish();

        if keys.is_empty() {
            return Err(invalid_verification_setting(
                JWKS,
                "has no usable key",
            ));
        }

        Ok(keys)
    }

    /// The Ed25519 key selected by a JWS `kid`, when the version is trusted
    pub fn key_for(&self, kid: &str) -> Option<&DecodingKey> {
        let version = SigningKeyVersion::from_str(kid).ok()?;

        self.classical.get(&version)
    }

    /// The ML-DSA-65 key selected by a JWS `kid`, when the version is trusted
    pub fn post_quantum_key_for(&self, kid: &str) -> Option<&MlDsaPublicJwk> {
        let version = SigningKeyVersion::from_str(kid).ok()?;

        self.post_quantum.get(&version)
    }

    /// How many keys are trusted, of both algorithms
    pub fn len(&self) -> usize {
        self.classical.len() + self.post_quantum.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many entries of the document were not a key this verifier reads
    pub fn skipped_entries(&self) -> usize {
        self.skipped_entries
    }
}

/// A key set being read: what is trusted so far and what turned ambiguous
#[derive(Default)]
struct KeySetReading {
    keys: TrustedProfileKeys,
    ambiguous_classical: BTreeSet<SigningKeyVersion>,
    ambiguous_post_quantum: BTreeSet<SigningKeyVersion>,
}

impl KeySetReading {
    fn read(&mut self, entry: &Value) {
        if let Some((version, key)) = read_classical(entry) {
            return insert_or_mark(
                &mut self.keys.classical,
                &mut self.ambiguous_classical,
                version,
                key,
            );
        }

        if let Ok(key) = MlDsaPublicJwk::from_json(entry) {
            return insert_or_mark(
                &mut self.keys.post_quantum,
                &mut self.ambiguous_post_quantum,
                key.version(),
                key,
            );
        }

        self.keys.skipped_entries += 1;
    }

    /// Drop every version that was listed twice for one algorithm
    fn finish(mut self) -> TrustedProfileKeys {
        for version in &self.ambiguous_classical {
            self.keys.classical.remove(version);
        }
        for version in &self.ambiguous_post_quantum {
            self.keys.post_quantum.remove(version);
        }

        self.keys
    }
}

/// Trust a key under its version, remembering a version listed twice
fn insert_or_mark<Key>(
    keys: &mut BTreeMap<SigningKeyVersion, Key>,
    ambiguous: &mut BTreeSet<SigningKeyVersion>,
    version: SigningKeyVersion,
    key: Key,
) {
    if keys.insert(version, key).is_some() {
        ambiguous.insert(version);
    }
}

fn read_entries(parsed: &Value) -> Result<&Vec<Value>, MappedErrors> {
    parsed
        .get("keys")
        .and_then(Value::as_array)
        .filter(|entries| !entries.is_empty())
        .ok_or_else(|| invalid_verification_setting(JWKS, "has no keys array"))
}

fn read_classical(entry: &Value) -> Option<(SigningKeyVersion, DecodingKey)> {
    let jwk = Ed25519PublicJwk::from_json(entry).ok()?;
    let key = DecodingKey::from_ed_components(&jwk.x()).ok()?;

    Some((jwk.version(), key))
}

/// Configuration error of a downstream verification setting (`MYC00043`)
///
/// Names the setting and the problem only; never echoes the value.
///
pub(crate) fn invalid_verification_setting(
    name: &str,
    problem: &str,
) -> MappedErrors {
    dto_err(format!("{name} {problem}")).with_code(NativeErrorCodes::MYC00043)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use serde_json::json;

    /// TEST ONLY: RFC 8032 section 7.1 test vectors 1 and 2 public keys
    const X1: &str = "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo";
    const X2: &str = "PUAXw-hDiVqStwqnTRt-vJyYLM8uxJaMwM1V8Sr0Zgw";

    fn jwk(kid: &str, x: &str) -> Value {
        json!({"kty": "OKP", "crv": "Ed25519", "x": x, "kid": kid})
    }

    fn post_quantum_jwk(kid: &str) -> Value {
        json!({
            "kty": "AKP",
            "alg": "ML-DSA-65",
            "pub": URL_SAFE_NO_PAD.encode([7u8; 1952]),
            "kid": kid,
        })
    }

    fn parse(document: Value) -> Result<TrustedProfileKeys, MappedErrors> {
        TrustedProfileKeys::from_jwks_document(document.to_string().as_bytes())
    }

    #[test]
    fn selects_keys_by_canonical_kid_only() {
        let keys =
            parse(json!({"keys": [jwk("1", X1), jwk("2", X2)]})).unwrap();

        assert_eq!(keys.len(), 2);
        assert!(keys.key_for("1").is_some());
        assert!(keys.key_for("2").is_some());
        assert!(keys.key_for("3").is_none());
        assert!(keys.key_for("01").is_none());
        assert!(keys.key_for("../1").is_none());
    }

    #[test]
    fn one_kid_names_a_key_of_each_algorithm() {
        let keys = parse(json!({"keys": [
            jwk("1", X1),
            post_quantum_jwk("1"),
            jwk("2", X2),
        ]}))
        .unwrap();

        assert_eq!(keys.len(), 3);
        assert_eq!(keys.skipped_entries(), 0);
        assert!(keys.key_for("1").is_some());
        assert!(keys.post_quantum_key_for("1").is_some());
        assert!(keys.key_for("2").is_some());
        assert!(keys.post_quantum_key_for("2").is_none());
    }

    #[test]
    fn entries_it_cannot_trust_are_skipped_not_fatal() {
        let mut private = jwk("2", X2);
        private["d"] = json!(X1);
        let mut private_post_quantum = post_quantum_jwk("2");
        private_post_quantum["priv"] = json!("AAAA");

        let keys = parse(json!({"keys": [
            jwk("1", X1),
            private,
            private_post_quantum,
            jwk("0", X2),
            {"kty": "RSA", "kid": "3", "n": "AQAB", "e": "AQAB"},
            {"kty": "AKP", "alg": "ML-DSA-87", "pub": "AAAA", "kid": "4"},
            {"kty": "FUTURE", "kid": "5"},
            "not an object",
        ]}))
        .unwrap();

        assert_eq!(keys.len(), 1);
        assert_eq!(keys.skipped_entries(), 7);
        assert!(keys.key_for("1").is_some());
        assert!(keys.key_for("2").is_none());
        assert!(keys.post_quantum_key_for("2").is_none());
    }

    #[test]
    fn a_kid_listed_twice_for_one_algorithm_is_trusted_for_neither() {
        let keys = parse(json!({"keys": [
            jwk("1", X1),
            jwk("1", X2),
            post_quantum_jwk("1"),
            jwk("2", X2),
            post_quantum_jwk("2"),
            post_quantum_jwk("2"),
        ]}))
        .unwrap();

        assert!(keys.key_for("1").is_none());
        assert!(keys.post_quantum_key_for("1").is_some());
        assert!(keys.key_for("2").is_some());
        assert!(keys.post_quantum_key_for("2").is_none());
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn a_document_with_no_usable_key_is_refused() {
        let invalid = [
            json!([]),
            json!({"keys": []}),
            json!({"keys": "x"}),
            json!({"keys": [jwk("0", X1)]}),
            json!({"keys": [jwk("1", X1), jwk("1", X2)]}),
            json!({"keys": [{"kty": "FUTURE", "kid": "1"}]}),
        ];

        for document in invalid {
            let error = parse(document.clone()).unwrap_err();
            assert!(error.has_str_code("MYC00043"), "{document}");
        }

        let error =
            TrustedProfileKeys::from_jwks_document(b"not json").unwrap_err();
        assert!(error.has_str_code("MYC00043"));
    }
}
