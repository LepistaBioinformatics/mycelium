use super::{federation_public_jwk::read_public_jwks, FederationPublicJwk};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The public self-description of an instance (FED-03)
///
/// Served without authentication at `/.well-known/mycelium-instance`. Never
/// carries private material.
///
/// Reading a peer's description is tolerant about `keys`: an entry of a key
/// type this gateway does not know, one missing members or one carrying
/// private members is left out instead of failing the whole description.
///
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSelfDescription {
    pub instance_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub base_url: String,
    pub version: String,
    pub assertion_kinds: Vec<String>,
    #[serde(deserialize_with = "read_public_jwks")]
    pub keys: Vec<FederationPublicJwk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_catalog_url: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn description(keys: Value) -> Value {
        json!({
            "instanceId": "11111111-1111-4111-8111-111111111111",
            "baseUrl": "https://myc-02.example.com",
            "version": "11.0.0",
            "assertionKinds": ["profile.v1"],
            "keys": keys,
        })
    }

    fn ed25519(kid: &str) -> Value {
        json!({
            "kty": "OKP",
            "crv": "Ed25519",
            "x": "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo",
            "kid": kid,
            "use": "sig",
            "alg": "EdDSA",
        })
    }

    fn kids(document: Value) -> Vec<String> {
        serde_json::from_value::<InstanceSelfDescription>(document)
            .unwrap()
            .keys
            .into_iter()
            .map(|key| key.kid)
            .collect()
    }

    #[test]
    fn a_classical_description_round_trips_unchanged() {
        let document = description(json!([ed25519("1"), ed25519("2")]));
        let read: InstanceSelfDescription =
            serde_json::from_value(document.clone()).unwrap();

        assert_eq!(serde_json::to_value(read).unwrap(), document);
    }

    #[test]
    fn unknown_or_incomplete_entries_do_not_fail_the_description() {
        let document = description(json!([
            ed25519("1"),
            {"kty": "RSA", "n": "AQAB", "e": "AQAB"},
            {"kty": "FUTURE", "kid": "9", "use": "sig", "alg": "X", "z": 1},
            {"kty": "OKP", "crv": "Ed25519", "kid": "2"},
            "not an object",
            7,
            ed25519("3"),
        ]));

        assert_eq!(kids(document), ["1", "9", "3"]);
    }

    #[test]
    fn an_entry_with_private_members_is_left_out() {
        let mut leaked = ed25519("1");
        leaked["d"] = json!("AAAA");
        let mut leaked_post_quantum = ed25519("2");
        leaked_post_quantum["priv"] = json!("AAAA");

        let document =
            description(json!([leaked, leaked_post_quantum, ed25519("3")]));

        assert_eq!(kids(document), ["3"]);
    }

    #[test]
    fn keys_that_are_not_a_list_fail_the_description() {
        let document = description(json!({"kid": "1"}));

        assert!(serde_json::from_value::<InstanceSelfDescription>(document)
            .is_err());
    }
}
