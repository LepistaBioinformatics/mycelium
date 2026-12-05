use crate::domain::dtos::federation::{FederationPublicJwk, NewPeerKey};

/// The keys of a peer's self-description this instance records
///
/// Exactly two key forms are recorded, each under the JOSE name of its
/// algorithm: Ed25519 (`EdDSA`) and ML-DSA-65 (`ML-DSA-65`); see
/// `FederationPublicJwk::usable_key`. Anything else is ignored. A `kid`
/// listed twice under one algorithm is ambiguous: which key signs cannot be
/// told, so neither is recorded.
///
pub(super) fn usable_peer_keys(
    keys: &[FederationPublicJwk],
) -> Vec<NewPeerKey> {
    let usable: Vec<NewPeerKey> =
        keys.iter().filter_map(new_peer_key).collect();

    usable
        .iter()
        .filter(|key| is_listed_once(&usable, key))
        .cloned()
        .collect()
}

fn new_peer_key(key: &FederationPublicJwk) -> Option<NewPeerKey> {
    let (algorithm, public_key) = key.usable_key()?;

    Some(NewPeerKey {
        kid: key.kid.clone(),
        alg: algorithm.jose_name().to_string(),
        public_key: public_key.to_string(),
        expires_at: None,
    })
}

fn is_listed_once(usable: &[NewPeerKey], key: &NewPeerKey) -> bool {
    usable
        .iter()
        .filter(|other| other.kid == key.kid && other.alg == key.alg)
        .count()
        == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

    fn ed25519(kid: &str, fill: u8) -> FederationPublicJwk {
        FederationPublicJwk {
            kty: "OKP".to_string(),
            crv: Some("Ed25519".to_string()),
            x: Some(URL_SAFE_NO_PAD.encode([fill; 32])),
            public_key: None,
            kid: kid.to_string(),
            key_use: "sig".to_string(),
            alg: "EdDSA".to_string(),
        }
    }

    fn ml_dsa_65(kid: &str, fill: u8) -> FederationPublicJwk {
        FederationPublicJwk {
            kty: "AKP".to_string(),
            crv: None,
            x: None,
            public_key: Some(URL_SAFE_NO_PAD.encode([fill; 1952])),
            kid: kid.to_string(),
            key_use: "sig".to_string(),
            alg: "ML-DSA-65".to_string(),
        }
    }

    fn recorded(keys: &[FederationPublicJwk]) -> Vec<(String, String)> {
        usable_peer_keys(keys)
            .into_iter()
            .map(|key| (key.kid, key.alg))
            .collect()
    }

    fn pair(kid: &str, alg: &str) -> (String, String) {
        (kid.to_string(), alg.to_string())
    }

    #[test]
    fn a_classical_peer_is_recorded_as_before() {
        let keys = usable_peer_keys(&[ed25519("1", 1), ed25519("2", 2)]);

        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].kid, "1");
        assert_eq!(keys[0].alg, "EdDSA");
        assert_eq!(keys[0].public_key, URL_SAFE_NO_PAD.encode([1u8; 32]));
        assert_eq!(keys[0].public_key.len(), 43);
        assert_eq!(keys[0].expires_at, None);
    }

    #[test]
    fn both_key_forms_of_one_kid_are_recorded() {
        let keys = usable_peer_keys(&[ed25519("1", 1), ml_dsa_65("1", 2)]);

        assert_eq!(keys[1].kid, "1");
        assert_eq!(keys[1].alg, "ML-DSA-65");
        assert_eq!(keys[1].public_key.len(), 2603);
        assert_eq!(keys[1].public_key, URL_SAFE_NO_PAD.encode([2u8; 1952]));
        assert_eq!(keys[0].alg, "EdDSA");
    }

    #[test]
    fn everything_else_is_ignored() {
        let rsa = FederationPublicJwk {
            kty: "RSA".to_string(),
            ..ed25519("3", 3)
        };
        let other_set = FederationPublicJwk {
            alg: "ML-DSA-87".to_string(),
            ..ml_dsa_65("4", 4)
        };
        let truncated = FederationPublicJwk {
            x: Some("x-5".to_string()),
            ..ed25519("5", 5)
        };

        assert_eq!(
            recorded(&[ed25519("1", 1), rsa, other_set, truncated]),
            [pair("1", "EdDSA")]
        );
    }

    #[test]
    fn a_kid_listed_twice_under_one_algorithm_records_neither() {
        let keys = [
            ed25519("1", 1),
            ed25519("1", 9),
            ml_dsa_65("1", 1),
            ed25519("2", 2),
            ml_dsa_65("2", 2),
            ml_dsa_65("2", 9),
        ];

        assert_eq!(
            recorded(&keys),
            [pair("1", "ML-DSA-65"), pair("2", "EdDSA")]
        );
    }

    #[test]
    fn the_same_entry_repeated_is_ambiguous_too() {
        assert!(recorded(&[ed25519("1", 1), ed25519("1", 1)]).is_empty());
    }
}
