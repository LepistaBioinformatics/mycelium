use super::{FederationSigning, PreparedFederation};

use myc_core::{
    domain::dtos::federation::{FederationPublicJwk, InstanceSelfDescription},
    use_cases::federation::describe_instance,
};
use myc_http_tools::settings::ROLE_CATALOG_PATH;

/// The self-description this instance publishes, from what boot prepared
///
/// `keys` lists the Ed25519 key of every version and, in `dual` mode, the
/// ML-DSA-65 key of every version after them, under the same `kid`s.
/// `role_catalog_published` adds the catalog URL (D-10); the caller reads
/// the catalog mode, since it lives in the database.
///
pub(crate) fn describe_this_instance(
    prepared: &PreparedFederation,
    role_catalog_published: bool,
) -> InstanceSelfDescription {
    let keys = published_keys(&prepared.signing);
    let base_url = prepared.config.base_url.trim_end_matches('/');
    let role_catalog_url = role_catalog_published
        .then(|| format!("{base_url}{ROLE_CATALOG_PATH}"));

    describe_instance(
        prepared.instance_id,
        &prepared.config,
        env!("CARGO_PKG_VERSION"),
        keys,
        role_catalog_url,
    )
}

fn published_keys(signing: &FederationSigning) -> Vec<FederationPublicJwk> {
    let classical = signing.public_keys.iter().map(|key| key.to_json());
    let post_quantum = signing
        .post_quantum
        .iter()
        .flat_map(|keys| keys.public_keys.iter().map(|key| key.to_json()));

    classical
        .chain(post_quantum)
        .filter_map(|jwk| serde_json::from_value(jwk).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::federation::federation_signing_for_tests;
    use myc_core::{
        domain::dtos::profile_signature::PostQuantumSignatureMode,
        models::FederationConfig,
    };
    use serde_json::{json, Value};
    use uuid::Uuid;

    fn described(
        mode: PostQuantumSignatureMode,
    ) -> (PreparedFederation, Value) {
        let prepared = PreparedFederation {
            config: serde_json::from_value::<FederationConfig>(
                json!({"baseUrl": "https://myc-01.example.com"}),
            )
            .unwrap(),
            instance_id: Uuid::from_u128(1),
            signing: federation_signing_for_tests(b"test-only-secret", mode),
        };
        let document =
            serde_json::to_value(describe_this_instance(&prepared, false))
                .unwrap();

        (prepared, document)
    }

    /// Pins the wire form of `off`: one Ed25519 entry per version, with
    /// exactly the members a gateway before this feature published
    #[test]
    fn off_publishes_the_ed25519_keys_exactly_as_before() {
        let (prepared, document) = described(PostQuantumSignatureMode::Off);

        assert_eq!(
            document["keys"],
            json!([prepared.signing.public_keys[0].to_json()])
        );
        assert_eq!(
            serde_json::to_string(&document["keys"][0]).unwrap(),
            format!(
                r#"{{"alg":"EdDSA","crv":"Ed25519","kid":"1","kty":"OKP","use":"sig","x":"{}"}}"#,
                prepared.signing.public_keys[0].x()
            )
        );
    }

    #[test]
    fn dual_adds_the_ml_dsa_key_of_the_same_kid_as_an_akp_jwk() {
        let (prepared, document) = described(PostQuantumSignatureMode::Dual);
        let (_, off) = described(PostQuantumSignatureMode::Off);
        let post_quantum = prepared.signing.post_quantum.unwrap();
        let keys = document["keys"].as_array().unwrap();

        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], off["keys"][0]);
        assert_eq!(keys[1], post_quantum.public_keys[0].to_json());
        assert_eq!(keys[1]["kty"], "AKP");
        assert_eq!(keys[1]["alg"], "ML-DSA-65");
        assert_eq!(keys[1]["kid"], keys[0]["kid"]);
        assert_eq!(keys[1]["use"], "sig");
        assert_eq!(keys[1]["pub"].as_str().unwrap().len(), 2603);
        assert!(keys[1].get("crv").is_none() && keys[1].get("x").is_none());
        assert!(keys.iter().all(|key| key.get("priv").is_none()));
    }
}
