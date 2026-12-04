use super::{MlDsaParameterSet, TokenSignatureAlgorithm};
use crate::models::invalid_verification_setting;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use myc_core::domain::dtos::profile_signature::SigningKeyVersion;
use mycelium_base::utils::errors::MappedErrors;
use serde_json::{json, Map, Value};
use std::str::FromStr;

/// Label used in configuration errors about a published key set
const JWKS: &str = "profile JWKS";

/// Members that would carry private key material (RFC 9964 `priv`)
const PRIVATE_MEMBERS: [&str; 2] = ["priv", "d"];

/// One ML-DSA-65 public key as a JSON Web Key (RFC 9964, `kty: AKP`)
///
/// The post-quantum counterpart of `Ed25519PublicJwk`: published by the
/// gateway next to the Ed25519 key of the same `kid`, read back by the Rust
/// downstream verifier. Reading is strict: a private member, another key
/// type or algorithm, a `pub` that is not the raw 1952-byte key, a
/// non-canonical `kid` or a non-signature use is refused (`MYC00043`).
///
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MlDsaPublicJwk {
    version: SigningKeyVersion,
    public_key: Vec<u8>,
}

impl MlDsaPublicJwk {
    /// The only parameter set the gateway signs with
    pub const PARAMETER_SET: MlDsaParameterSet = MlDsaParameterSet::MlDsa65;

    /// `None` when `public_key` is not a raw ML-DSA-65 public key
    pub fn new(version: SigningKeyVersion, public_key: &[u8]) -> Option<Self> {
        (public_key.len() == Self::PARAMETER_SET.public_key_len()).then(|| {
            Self {
                version,
                public_key: public_key.to_vec(),
            }
        })
    }

    pub fn version(&self) -> SigningKeyVersion {
        self.version
    }

    /// The raw public key
    pub fn public_key(&self) -> &[u8] {
        &self.public_key
    }

    /// The JOSE algorithm name of this key (`ML-DSA-65`)
    pub fn algorithm() -> &'static str {
        TokenSignatureAlgorithm::MlDsa65.jose_name()
    }

    /// The JWK published by the gateway (never `priv`)
    pub fn to_json(&self) -> Value {
        json!({
            "kty": "AKP",
            "alg": Self::algorithm(),
            "pub": URL_SAFE_NO_PAD.encode(&self.public_key),
            "kid": self.version.to_string(),
            "use": "sig",
        })
    }

    /// Read one JWK of a published profile key set
    pub fn from_json(value: &Value) -> Result<Self, MappedErrors> {
        let Value::Object(members) = value else {
            return Err(invalid("entry is not a JSON object"));
        };

        if PRIVATE_MEMBERS
            .iter()
            .any(|member| members.contains_key(*member))
        {
            return Err(invalid("entry carries private key material"));
        }

        expect_member(members, "kty", "AKP", true)?;
        expect_member(members, "alg", Self::algorithm(), true)?;
        expect_member(members, "use", "sig", false)?;

        Self::new(read_kid(members)?, &read_public_key(members)?)
            .ok_or_else(|| invalid("entry pub must be a 1952-byte key"))
    }
}

fn expect_member(
    members: &Map<String, Value>,
    name: &str,
    expected: &str,
    required: bool,
) -> Result<(), MappedErrors> {
    match members.get(name) {
        None if !required => Ok(()),
        Some(Value::String(value)) if value == expected => Ok(()),
        _ => Err(invalid(&format!("entry member {name} must be {expected}"))),
    }
}

fn read_kid(
    members: &Map<String, Value>,
) -> Result<SigningKeyVersion, MappedErrors> {
    members
        .get("kid")
        .and_then(Value::as_str)
        .and_then(|kid| SigningKeyVersion::from_str(kid).ok())
        .ok_or_else(|| {
            invalid("entry kid must be a canonical positive integer")
        })
}

fn read_public_key(
    members: &Map<String, Value>,
) -> Result<Vec<u8>, MappedErrors> {
    members
        .get("pub")
        .and_then(Value::as_str)
        .and_then(|public_key| URL_SAFE_NO_PAD.decode(public_key).ok())
        .ok_or_else(|| invalid("entry pub must be a Base64URL key"))
}

fn invalid(problem: &str) -> MappedErrors {
    invalid_verification_setting(JWKS, problem)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(value: u32) -> SigningKeyVersion {
        SigningKeyVersion::try_from(value).unwrap()
    }

    fn public_key() -> String {
        URL_SAFE_NO_PAD.encode([7u8; 1952])
    }

    fn valid() -> Value {
        json!({
            "kty": "AKP",
            "alg": "ML-DSA-65",
            "pub": public_key(),
            "kid": "1",
        })
    }

    fn with(member: &str, value: Value) -> Value {
        let mut jwk = valid();
        jwk[member] = value;
        jwk
    }

    #[test]
    fn round_trips_the_published_form() {
        let jwk = MlDsaPublicJwk::new(version(3), &[7u8; 1952]).unwrap();
        let published = jwk.to_json();

        assert_eq!(published["kty"], "AKP");
        assert_eq!(published["alg"], "ML-DSA-65");
        assert_eq!(published["pub"], public_key());
        assert_eq!(published["kid"], "3");
        assert_eq!(published["use"], "sig");
        assert!(published.get("priv").is_none());
        assert_eq!(MlDsaPublicJwk::from_json(&published).unwrap(), jwk);
    }

    #[test]
    fn only_a_raw_ml_dsa_65_key_is_a_public_key() {
        for length in [0, 32, 1312, 1951, 1953, 2592] {
            assert!(
                MlDsaPublicJwk::new(version(1), &vec![7u8; length]).is_none(),
                "{length}"
            );
        }
    }

    #[test]
    fn rejects_every_unsafe_or_foreign_entry() {
        let short = URL_SAFE_NO_PAD.encode([7u8; 1312]);
        let mut without_alg = valid();
        without_alg.as_object_mut().unwrap().remove("alg");

        let invalid = [
            json!("not an object"),
            without_alg,
            with("priv", json!("AAAA")),
            with("d", json!("AAAA")),
            with("kty", json!("OKP")),
            with("alg", json!("ML-DSA-44")),
            with("alg", json!("ML-DSA-87")),
            with("alg", json!("EdDSA")),
            with("pub", json!(short)),
            with("pub", json!(format!("{}==", public_key()))),
            with("pub", json!(1)),
            with("kid", json!("01")),
            with("kid", json!(1)),
            with("use", json!("enc")),
        ];

        for entry in invalid {
            let error = MlDsaPublicJwk::from_json(&entry).unwrap_err();
            assert!(error.has_str_code("MYC00043"), "{entry}");
        }
    }
}
