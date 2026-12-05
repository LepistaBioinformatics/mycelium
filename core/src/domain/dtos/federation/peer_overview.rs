use super::{FederationPeer, PeerKey};

use serde::{Deserialize, Serialize};

/// One key stored for a peer, as an operator sees it: never the key itself
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerKeyOverview {
    pub kid: String,

    /// The JOSE name of the algorithm the key verifies
    pub alg: String,
}

/// What an operator sees of a peer: the peer itself, the `kid`s of the keys
/// stored for it and the algorithm of each key (FED-33)
///
/// `key_ids` names each `kid` once; a peer signing with Ed25519 and
/// ML-DSA-65 has two entries of the same `kid` in `keys`.
///
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerOverview {
    #[serde(flatten)]
    pub peer: FederationPeer,
    pub key_ids: Vec<String>,
    #[serde(default)]
    pub keys: Vec<PeerKeyOverview>,
}

impl PeerOverview {
    pub fn new(peer: FederationPeer, stored_keys: Vec<PeerKey>) -> Self {
        let kids: Vec<&String> =
            stored_keys.iter().map(|key| &key.kid).collect();
        let key_ids = kids
            .iter()
            .enumerate()
            .filter(|(position, kid)| !kids[..*position].contains(kid))
            .map(|(_, kid)| kid.to_string())
            .collect();
        let keys = stored_keys
            .iter()
            .map(|key| PeerKeyOverview {
                kid: key.kid.clone(),
                alg: key.alg.clone(),
            })
            .collect();

        Self {
            peer,
            key_ids,
            keys,
        }
    }
}
