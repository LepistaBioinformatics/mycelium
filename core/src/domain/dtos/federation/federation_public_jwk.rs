use super::PeerKeyAlgorithm;
use crate::domain::dtos::profile_signature::SigningKeyVersion;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::str::FromStr;

/// Members that would carry private key material (RFC 8037 `d`, RFC 9964
/// `priv`)
const PRIVATE_MEMBERS: [&str; 2] = ["d", "priv"];

/// One federation public key as a JSON Web Key
///
/// Either an Ed25519 key (RFC 8037: `kty: OKP`, `crv`, `x`) or an ML-DSA-65
/// key (RFC 9964: `kty: AKP`, `pub`), both of one version under the same
/// `kid`. Carries only public members; the members a key form does not use
/// are absent, never empty. `core` cannot depend on `http_tools`, so the
/// gateway maps its own JWK types into this shape.
///
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationPublicJwk {
    pub kty: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crv: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    #[serde(default, rename = "pub", skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    pub kid: String,
    #[serde(rename = "use")]
    pub key_use: String,
    pub alg: String,
}

impl FederationPublicJwk {
    /// The algorithm this entry verifies and its raw key, still encoded
    ///
    /// `None` unless the entry is exactly one of the two key forms a peer
    /// key is recorded from: Ed25519 (`OKP`, `Ed25519`, `EdDSA`, `x` of 32
    /// bytes) or ML-DSA-65 (`AKP`, `ML-DSA-65`, `pub` of 1952 bytes), the
    /// key being Base64URL without padding. The `kid` must be a key version
    /// (a canonical positive integer), which is what every instance
    /// publishes: any other `kid` names no key a peer can sign with, and
    /// recording it could only fail the storage of the peer's real keys.
    ///
    pub fn usable_key(&self) -> Option<(PeerKeyAlgorithm, &str)> {
        SigningKeyVersion::from_str(&self.kid).ok()?;
        let algorithm = self.key_form()?;
        let encoded = match algorithm {
            PeerKeyAlgorithm::EdDsa => self.x.as_deref()?,
            PeerKeyAlgorithm::MlDsa65 => self.public_key.as_deref()?,
        };
        let raw = URL_SAFE_NO_PAD.decode(encoded).ok()?;

        (raw.len() == algorithm.public_key_len())
            .then_some((algorithm, encoded))
    }

    fn key_form(&self) -> Option<PeerKeyAlgorithm> {
        let algorithm = PeerKeyAlgorithm::from_jose_name(&self.alg)?;
        let (kty, crv) = match algorithm {
            PeerKeyAlgorithm::EdDsa => ("OKP", Some("Ed25519")),
            PeerKeyAlgorithm::MlDsa65 => ("AKP", None),
        };
        let same_curve = crv.is_none() || self.crv.as_deref() == crv;

        (self.kty == kty && same_curve).then_some(algorithm)
    }
}

/// Read the `keys` of a peer's self-description, keeping what can be read
///
/// An entry that is not a JWK of the members above (another key type, a
/// missing member) or that carries private members is left out: it is not a
/// usable key, and it must not make the whole description unreadable.
///
pub(super) fn read_public_jwks<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<FederationPublicJwk>, D::Error> {
    let entries = Vec::<Value>::deserialize(deserializer)?;

    Ok(entries
        .into_iter()
        .filter(|entry| !carries_private_member(entry))
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect())
}

fn carries_private_member(entry: &Value) -> bool {
    PRIVATE_MEMBERS
        .iter()
        .any(|member| entry.get(member).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ed25519() -> FederationPublicJwk {
        FederationPublicJwk {
            kty: "OKP".to_string(),
            crv: Some("Ed25519".to_string()),
            x: Some(URL_SAFE_NO_PAD.encode([7u8; 32])),
            public_key: None,
            kid: "1".to_string(),
            key_use: "sig".to_string(),
            alg: "EdDSA".to_string(),
        }
    }

    fn ml_dsa_65() -> FederationPublicJwk {
        FederationPublicJwk {
            kty: "AKP".to_string(),
            crv: None,
            x: None,
            public_key: Some(URL_SAFE_NO_PAD.encode([7u8; 1952])),
            kid: "1".to_string(),
            key_use: "sig".to_string(),
            alg: "ML-DSA-65".to_string(),
        }
    }

    /// Pins the wire form of `off`: members and their order are today's
    #[test]
    fn an_ed25519_key_serialises_exactly_as_before() {
        assert_eq!(
            serde_json::to_string(&ed25519()).unwrap(),
            format!(
                r#"{{"kty":"OKP","crv":"Ed25519","x":"{}","kid":"1","use":"sig","alg":"EdDSA"}}"#,
                URL_SAFE_NO_PAD.encode([7u8; 32])
            )
        );
    }

    #[test]
    fn an_ml_dsa_65_key_serialises_as_an_akp_jwk() {
        let published = serde_json::to_value(ml_dsa_65()).unwrap();

        assert_eq!(
            published,
            json!({
                "kty": "AKP",
                "alg": "ML-DSA-65",
                "pub": URL_SAFE_NO_PAD.encode([7u8; 1952]),
                "kid": "1",
                "use": "sig",
            })
        );
        assert_eq!(published["pub"].as_str().unwrap().len(), 2603);
        assert_eq!(
            serde_json::from_value::<FederationPublicJwk>(published).unwrap(),
            ml_dsa_65()
        );
    }

    #[test]
    fn both_key_forms_are_usable_under_their_algorithm() {
        let classical = ed25519();
        let post_quantum = ml_dsa_65();

        assert_eq!(
            classical.usable_key(),
            Some((PeerKeyAlgorithm::EdDsa, classical.x.as_deref().unwrap()))
        );
        assert_eq!(
            post_quantum.usable_key(),
            Some((
                PeerKeyAlgorithm::MlDsa65,
                post_quantum.public_key.as_deref().unwrap()
            ))
        );
    }

    #[test]
    fn a_kid_that_is_not_a_key_version_is_not_a_usable_key() {
        for kid in ["", "0", "01", "v1", "4294967296", "a-very-long-key-id"] {
            let key = FederationPublicJwk {
                kid: kid.to_string(),
                ..ed25519()
            };

            assert!(key.usable_key().is_none(), "{kid}");
        }
    }

    #[test]
    fn anything_else_is_not_a_usable_key() {
        let short = Some(URL_SAFE_NO_PAD.encode([7u8; 31]));
        let padded = ed25519().x.map(|x| format!("{x}="));
        let other_set = Some(URL_SAFE_NO_PAD.encode([7u8; 1312]));
        let unusable = [
            FederationPublicJwk {
                kty: "RSA".to_string(),
                ..ed25519()
            },
            FederationPublicJwk {
                crv: Some("X25519".to_string()),
                ..ed25519()
            },
            FederationPublicJwk {
                crv: None,
                ..ed25519()
            },
            FederationPublicJwk {
                alg: "ES256".to_string(),
                ..ed25519()
            },
            FederationPublicJwk {
                alg: "ML-DSA-65".to_string(),
                ..ed25519()
            },
            FederationPublicJwk {
                x: None,
                ..ed25519()
            },
            FederationPublicJwk {
                x: short,
                ..ed25519()
            },
            FederationPublicJwk {
                x: padded,
                ..ed25519()
            },
            FederationPublicJwk {
                kty: "OKP".to_string(),
                ..ml_dsa_65()
            },
            FederationPublicJwk {
                alg: "ML-DSA-44".to_string(),
                ..ml_dsa_65()
            },
            FederationPublicJwk {
                alg: "EdDSA".to_string(),
                ..ml_dsa_65()
            },
            FederationPublicJwk {
                public_key: None,
                ..ml_dsa_65()
            },
            FederationPublicJwk {
                public_key: other_set,
                ..ml_dsa_65()
            },
            FederationPublicJwk {
                public_key: ed25519().x,
                ..ml_dsa_65()
            },
        ];

        for entry in unusable {
            assert_eq!(entry.usable_key(), None, "{entry:?}");
        }
    }
}
