//! TEST ONLY signers of one peer and the keys a callee stores for it

use crate::models::{
    KeyDerivationPurpose, VersionedEd25519Signer, VersionedMlDsaSigner,
};

use chrono::Local;
use myc_core::domain::dtos::{
    federation::PeerKey, profile_signature::SigningKeyVersion,
};
use uuid::Uuid;

const SECRET: &[u8] = b"test-only-secret";

fn version() -> SigningKeyVersion {
    SigningKeyVersion::try_from(1).unwrap()
}

pub(crate) fn classical_signer() -> VersionedEd25519Signer {
    VersionedEd25519Signer::derive_from_secret(
        version(),
        SECRET,
        KeyDerivationPurpose::Federation,
    )
    .unwrap()
}

pub(crate) fn post_quantum_signer() -> VersionedMlDsaSigner {
    VersionedMlDsaSigner::derive_from_secret(
        version(),
        SECRET,
        KeyDerivationPurpose::Federation,
    )
    .unwrap()
}

fn stored(alg: &str, public_key: String) -> PeerKey {
    PeerKey {
        peer_id: Uuid::nil(),
        kid: version().to_string(),
        alg: alg.to_string(),
        public_key,
        fetched_at: Local::now(),
        expires_at: None,
    }
}

/// What a callee stores for a peer signing with Ed25519 alone
pub(crate) fn classical_keys() -> Vec<PeerKey> {
    vec![stored("EdDSA", classical_signer().public_jwk().x())]
}

/// What a callee stores for a peer signing in `dual` mode: the Ed25519 key
/// first, then the ML-DSA-65 key of the same `kid`
pub(crate) fn dual_keys() -> Vec<PeerKey> {
    let post_quantum = post_quantum_signer().public_jwk().to_json();
    let public_key = post_quantum["pub"].as_str().unwrap().to_string();

    vec![
        stored("EdDSA", classical_signer().public_jwk().x()),
        stored("ML-DSA-65", public_key),
    ]
}
