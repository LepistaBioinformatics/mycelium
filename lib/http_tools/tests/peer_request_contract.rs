//! Cross-language contract for signed federation peer requests (D-9)
//!
//! Produces shared vectors from the real signer and verifier with fixed
//! TEST ONLY keys, a fixed clock and fixed `jti`s, so a peer written in
//! another language can check its implementation against the gateway's.
//! Ed25519 signatures are deterministic: the committed `vectors.json` must
//! equal what this code produces. It is also what pins the wire format of
//! `postQuantumSignatures = "off"`: it must never change with this file.
//!
//! `dual-vectors.json` covers a caller signing in `dual` mode (a second JWS,
//! `alg: ML-DSA-65`, in `x-mycelium-peer-signature-pq`). ML-DSA signing is
//! randomized, so regenerating yields different, equally valid signatures:
//! that file is checked by its catalog (names, expectations and every
//! deterministic member) and by the outcome the verifier reports for each
//! committed case, never byte for byte.
//!
//! Regenerate:
//!
//! ```bash
//! MYC_REGENERATE_PEER_REQUEST_FIXTURES=1 \
//!     cargo test -p mycelium-http-tools --test peer_request_contract
//! ```
//!
//! The Ed25519 keys are the RFC 8032 section 7.1 test vectors 1 and 2 and
//! the ML-DSA-65 keys come from fixed seeds: public, well-known material
//! that must never be used operationally.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Local;
use myc_core::domain::dtos::{
    federation::PeerKey, profile_signature::SigningKeyVersion,
};
use myc_http_tools::{
    federation::{
        sign_peer_request, verify_peer_request, ExpectedPeerRequest,
        PeerRequest, PeerRequestRejection, PEER_REQUEST_TYP,
    },
    models::{ClaimsSigner, VersionedEd25519Signer, VersionedMlDsaSigner},
    settings::{PEER_REQUEST_SIGNATURE_KEY, PEER_REQUEST_SIGNATURE_PQ_KEY},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::BTreeMap, path::PathBuf};
use uuid::Uuid;

const PRIVATE_PEM_V1: &str = "-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEIJ1hsZ3v/VpguoRK9JLsLMREScVpezJpGXA7rAMcrn9g
-----END PRIVATE KEY-----
";
const PRIVATE_PEM_V2: &str = "-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEIEzNCJso/5banbbDRuwRTg9bijGfNaumJNqM9u1PuKb7
-----END PRIVATE KEY-----
";

const ISSUED_AT: u64 = 1_800_000_000;
const LIFETIME: u64 = 60;
const TOLERANCE: u64 = 30;
const METHOD: &str = "POST";
const PATH: &str = "/federation/resolve";
const BODY: &str = r#"{"subject":"opaque-subject-ref"}"#;
const FIXTURE_FILE: &str = "test/mock/federation-peer-request/vectors.json";

fn caller() -> Uuid {
    Uuid::from_u128(0x1111_1111_1111_4111_8111_1111_1111_1111)
}

fn callee() -> Uuid {
    Uuid::from_u128(0x2222_2222_2222_4222_8222_2222_2222_2222)
}

fn signer(version: u32, pem: &str) -> VersionedEd25519Signer {
    VersionedEd25519Signer::from_pem(
        SigningKeyVersion::try_from(version).unwrap(),
        pem,
    )
    .unwrap()
}

fn sign(signer: &impl ClaimsSigner, jti: &str) -> String {
    sign_peer_request(
        signer,
        &PeerRequest {
            iss: caller(),
            aud: callee(),
            method: METHOD,
            path: PATH,
            body: BODY.as_bytes(),
            jti,
            issued_at: ISSUED_AT,
            lifetime_secs: LIFETIME,
        },
    )
    .unwrap()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Vector {
    name: &'static str,
    description: &'static str,
    jws: String,
    trusted_kids: Vec<&'static str>,
    audience: Uuid,
    method: &'static str,
    path: &'static str,
    body: &'static str,
    now_seconds: u64,
    expected: String,
}

struct Case {
    name: &'static str,
    description: &'static str,
    jws: String,
    trusted_kids: Vec<&'static str>,
    audience: Uuid,
    method: &'static str,
    path: &'static str,
    body: &'static str,
    now: u64,
}

fn case(name: &'static str, description: &'static str, jws: String) -> Case {
    Case {
        name,
        description,
        jws,
        trusted_kids: vec!["1", "2"],
        audience: callee(),
        method: METHOD,
        path: PATH,
        body: BODY,
        now: ISSUED_AT,
    }
}

fn cases() -> Vec<Case> {
    let v1 = signer(1, PRIVATE_PEM_V1);
    let v2 = signer(2, PRIVATE_PEM_V2);
    let token = sign(&v1, "00000000-0000-4000-8000-000000000001");

    vec![
        case("valid_v1", "Signed with key 1, same instant", token.clone()),
        case(
            "valid_v2_during_rotation",
            "Caller rotated to key 2; callee trusts 1 and 2",
            sign(&v2, "00000000-0000-4000-8000-000000000002"),
        ),
        Case {
            now: ISSUED_AT + LIFETIME + TOLERANCE,
            ..case(
                "valid_at_expiry_tolerance",
                "exp + tolerance",
                token.clone(),
            )
        },
        Case {
            now: ISSUED_AT + LIFETIME + TOLERANCE + 1,
            ..case("expired", "One second past exp + tolerance", token.clone())
        },
        Case {
            now: ISSUED_AT - TOLERANCE - 1,
            ..case("issued_in_future", "iat ahead of the clock", token.clone())
        },
        Case {
            audience: caller(),
            ..case("wrong_audience", "aud is another instance", token.clone())
        },
        Case {
            trusted_kids: vec!["2"],
            ..case("unknown_kid", "Key 1 no longer published", token.clone())
        },
        Case {
            body: r#"{"subject":"other-ref"}"#,
            ..case("body_changed", "Body differs from bh", token.clone())
        },
        Case {
            path: "/federation/tombstone",
            ..case("path_changed", "Path differs from htp", token.clone())
        },
        Case {
            method: "PUT",
            ..case("method_changed", "Method differs from htm", token.clone())
        },
        case(
            "signed_by_another_key",
            "kid 1 header, signature by key 2",
            resign_as_kid_1(&v2),
        ),
        case(
            "untyped_token",
            "EdDSA token without the peer request typ",
            v1.sign_claims(&json!({"iss": caller(), "aud": callee()}))
                .unwrap(),
        ),
    ]
}

/// A token whose header names kid 1 but whose signature is key 2's
fn resign_as_kid_1(v2: &VersionedEd25519Signer) -> String {
    let forged = sign(v2, "00000000-0000-4000-8000-000000000003");
    let honest = sign(&signer(1, PRIVATE_PEM_V1), "unused");
    let header_v1 = honest.split('.').next().unwrap();
    let mut parts = forged.splitn(2, '.');
    parts.next();

    format!("{header_v1}.{}", parts.next().unwrap())
}

fn trusted_keys(kids: &[&str]) -> Vec<PeerKey> {
    [signer(1, PRIVATE_PEM_V1), signer(2, PRIVATE_PEM_V2)]
        .into_iter()
        .filter(|key| kids.contains(&key.version().to_string().as_str()))
        .map(|key| PeerKey {
            peer_id: Uuid::nil(),
            kid: key.version().to_string(),
            alg: "EdDSA".to_string(),
            public_key: key.public_jwk().x(),
            fetched_at: Local::now(),
            expires_at: None,
        })
        .collect()
}

fn outcome(case: &Case) -> String {
    let result = verify_peer_request(
        &case.jws,
        None,
        &trusted_keys(&case.trusted_kids),
        &ExpectedPeerRequest {
            audience: case.audience,
            method: case.method,
            path: case.path,
            body: case.body.as_bytes(),
            now: case.now,
            tolerance_secs: TOLERANCE,
        },
    );

    match result {
        Ok(_) => "valid".to_string(),
        Err(PeerRequestRejection::UnknownKid(_)) => "unknown_kid".to_string(),
        Err(rejection) => format!("{rejection:?}"),
    }
}

fn render_fixture() -> String {
    let vectors: Vec<Vector> = cases()
        .into_iter()
        .map(|case| Vector {
            expected: outcome(&case),
            name: case.name,
            description: case.description,
            jws: case.jws,
            trusted_kids: case.trusted_kids,
            audience: case.audience,
            method: case.method,
            path: case.path,
            body: case.body,
            now_seconds: case.now,
        })
        .collect();
    let fixture = json!({
        "description": "Federation signed peer request contract vectors. Generated by the gateway (mycelium-http-tools tests/peer_request_contract.rs) from the real signer and verifier. TEST ONLY keys (RFC 8032 section 7.1 vectors 1 and 2). Do not edit by hand.",
        "contract": {
            "algorithm": "EdDSA",
            "typ": PEER_REQUEST_TYP,
            "claims": ["iss", "aud", "iat", "exp", "jti", "htm", "htp", "bh"],
            "bodyHash": "base64url(sha256(body)), no padding",
            "toleranceSeconds": TOLERANCE,
            "caller": caller(),
            "callee": callee(),
        },
        "publicKeys": {
            "1": signer(1, PRIVATE_PEM_V1).public_jwk().x(),
            "2": signer(2, PRIVATE_PEM_V2).public_jwk().x(),
        },
        "vectors": vectors,
    });

    let mut rendered = serde_json::to_string_pretty(&fixture).unwrap();
    rendered.push('\n');
    rendered
}

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE_FILE)
}

#[test]
fn every_case_has_the_intended_outcome() {
    let outcomes: Vec<(String, String)> = cases()
        .iter()
        .map(|case| (case.name.to_string(), outcome(case)))
        .collect();
    let expected = [
        ("valid_v1", "valid"),
        ("valid_v2_during_rotation", "valid"),
        ("valid_at_expiry_tolerance", "valid"),
        ("expired", "Expired"),
        ("issued_in_future", "IssuedInFuture"),
        ("wrong_audience", "WrongAudience"),
        ("unknown_kid", "unknown_kid"),
        ("body_changed", "RequestMismatch"),
        ("path_changed", "RequestMismatch"),
        ("method_changed", "RequestMismatch"),
        ("signed_by_another_key", "BadSignature"),
        ("untyped_token", "WrongType"),
    ]
    .map(|(name, outcome)| (name.to_string(), outcome.to_string()));

    assert_eq!(outcomes, expected);
}

#[test]
fn committed_fixture_is_what_the_gateway_produces() {
    let rendered = render_fixture();

    if std::env::var("MYC_REGENERATE_PEER_REQUEST_FIXTURES").is_ok() {
        std::fs::create_dir_all(fixture_path().parent().unwrap()).unwrap();
        std::fs::write(fixture_path(), &rendered).unwrap();
    }

    let committed = std::fs::read_to_string(fixture_path())
        .expect("fixture missing: regenerate with MYC_REGENERATE_PEER_REQUEST_FIXTURES=1")
        .replace("\r\n", "\n");

    assert_eq!(committed, rendered, "fixture drifted: regenerate it");
}

// ? ---------------------------------------------------------------------------
// ? Dual-signed peer requests
// ? ---------------------------------------------------------------------------

/// TEST ONLY ML-DSA-65 seeds of key versions 1 and 2
const POST_QUANTUM_SEED_V1: [u8; 32] = [0x11; 32];
const POST_QUANTUM_SEED_V2: [u8; 32] = [0x22; 32];

const DUAL_FIXTURE_FILE: &str =
    "test/mock/federation-peer-request/dual-vectors.json";
const JTI: &str = "00000000-0000-4000-8000-000000000001";

fn classical(version: u32) -> VersionedEd25519Signer {
    signer(
        version,
        [PRIVATE_PEM_V1, PRIVATE_PEM_V2][version as usize - 1],
    )
}

fn post_quantum(version: u32) -> VersionedMlDsaSigner {
    let seed = [POST_QUANTUM_SEED_V1, POST_QUANTUM_SEED_V2];

    VersionedMlDsaSigner::from_seed(
        SigningKeyVersion::try_from(version).unwrap(),
        &seed[version as usize - 1],
    )
    .unwrap()
}

/// One key a callee stores for the caller
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct StoredKey {
    kid: String,
    alg: String,
    public_key: String,
}

fn stored_classical(version: u32) -> StoredKey {
    StoredKey {
        kid: version.to_string(),
        alg: "EdDSA".to_string(),
        public_key: classical(version).public_jwk().x(),
    }
}

fn stored_post_quantum(version: u32) -> StoredKey {
    let jwk = post_quantum(version).public_jwk().to_json();

    StoredKey {
        kid: version.to_string(),
        alg: "ML-DSA-65".to_string(),
        public_key: jwk["pub"].as_str().unwrap().to_string(),
    }
}

/// What the callee stores for the caller in the vectors, by name
fn key_sets() -> BTreeMap<String, Vec<StoredKey>> {
    let both = [1, 2].map(stored_classical).to_vec();
    let with = |versions: &[u32]| {
        let mut keys = both.clone();
        keys.extend(versions.iter().map(|one| stored_post_quantum(*one)));
        keys
    };

    [
        ("dual", with(&[1, 2])),
        ("classicalOnly", with(&[])),
        ("postQuantumKey2Only", with(&[2])),
    ]
    .into_iter()
    .map(|(name, keys)| (name.to_string(), keys))
    .collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct DualVector {
    name: String,
    description: String,
    key_set: String,
    jws: String,
    post_quantum_jws: Option<String>,
    audience: Uuid,
    method: String,
    path: String,
    body: String,
    now_seconds: u64,
    expected: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DualCorpus {
    key_sets: BTreeMap<String, Vec<StoredKey>>,
    vectors: Vec<DualVector>,
}

struct Pair {
    jws: String,
    post_quantum_jws: String,
}

fn pair(version: u32, jti: &str) -> Pair {
    Pair {
        jws: sign(&classical(version), jti),
        post_quantum_jws: sign(&post_quantum(version), jti),
    }
}

fn dual_vector(
    name: &str,
    description: &str,
    post_quantum_jws: Option<String>,
    expected: &str,
) -> DualVector {
    DualVector {
        name: name.to_string(),
        description: description.to_string(),
        key_set: "dual".to_string(),
        jws: pair(1, JTI).jws,
        post_quantum_jws,
        audience: callee(),
        method: METHOD.to_string(),
        path: PATH.to_string(),
        body: BODY.to_string(),
        now_seconds: ISSUED_AT,
        expected: expected.to_string(),
    }
}

/// The same token with the last signature byte flipped
fn corrupt_signature(token: &str) -> String {
    let (message, signature) = token.rsplit_once('.').unwrap();
    let mut raw = URL_SAFE_NO_PAD.decode(signature).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 0x01;

    format!("{message}.{}", URL_SAFE_NO_PAD.encode(raw))
}

/// The claims of key 1's request under the signature of ML-DSA key 2
fn post_quantum_signed_by_key_2_as_kid_1() -> String {
    let honest = pair(1, JTI).post_quantum_jws;
    let forged = sign(&post_quantum(2), JTI);
    let (message, _) = honest.rsplit_once('.').unwrap();
    let (_, signature) = forged.rsplit_once('.').unwrap();

    format!("{message}.{signature}")
}

fn dual_catalog() -> Vec<DualVector> {
    let mut vectors = dual_acceptance_vectors();
    vectors.extend(classical_peer_vectors());
    vectors.extend(downgrade_vectors());
    vectors.extend(request_check_vectors());
    vectors
}

fn dual_acceptance_vectors() -> Vec<DualVector> {
    let rotated = pair(2, "00000000-0000-4000-8000-000000000002");

    vec![
        dual_vector(
            "valid_dual",
            "Both signatures by key 1 over the same claims",
            Some(pair(1, JTI).post_quantum_jws),
            "valid",
        ),
        DualVector {
            jws: rotated.jws,
            ..dual_vector(
                "valid_dual_key_2",
                "Caller rotated to key 2; callee stores 1 and 2 of both",
                Some(rotated.post_quantum_jws),
                "valid",
            )
        },
    ]
}

/// A caller whose stored keys are Ed25519 only: verified as before, the
/// post-quantum header is not read
fn classical_peer_vectors() -> Vec<DualVector> {
    let classical_peer = |name: &str, description: &str, second| DualVector {
        key_set: "classicalOnly".to_string(),
        ..dual_vector(name, description, second, "valid")
    };

    vec![
        classical_peer(
            "classical_peer_without_post_quantum_header",
            "The request of a caller that does not sign with ML-DSA",
            None,
        ),
        classical_peer(
            "classical_peer_ignores_a_garbage_post_quantum_header",
            "The post-quantum header is not read at all",
            Some("garbage".to_string()),
        ),
        classical_peer(
            "classical_peer_ignores_a_post_quantum_signature",
            "A caller already in dual mode, before the callee refreshed its keys",
            Some(pair(1, JTI).post_quantum_jws),
        ),
    ]
}

/// A caller with a stored ML-DSA-65 key must send a valid second signature
/// over the same claims
fn downgrade_vectors() -> Vec<DualVector> {
    let honest = pair(1, JTI);
    let untyped = post_quantum(1)
        .sign_typed_claims(None, &json!({"iss": caller(), "aud": callee()}))
        .unwrap();
    let other_request = pair(1, "00000000-0000-4000-8000-000000000009");

    vec![
        dual_vector(
            "missing_post_quantum_signature",
            "Dropping the second header does not fall back to Ed25519",
            None,
            "MissingPostQuantumSignature",
        ),
        dual_vector(
            "eddsa_in_post_quantum_header",
            "The Ed25519 signature cannot stand in for the ML-DSA one",
            Some(honest.jws.clone()),
            "InvalidPostQuantumSignature",
        ),
        DualVector {
            jws: honest.post_quantum_jws.clone(),
            ..dual_vector(
                "ml_dsa_in_classical_header",
                "The first header accepts EdDSA only",
                Some(honest.post_quantum_jws.clone()),
                "UnsupportedAlgorithm",
            )
        },
        dual_vector(
            "post_quantum_signature_corrupted",
            "One signature bit flipped",
            Some(corrupt_signature(&honest.post_quantum_jws)),
            "InvalidPostQuantumSignature",
        ),
        dual_vector(
            "post_quantum_signed_by_another_key",
            "kid 1 header, signature by ML-DSA key 2",
            Some(post_quantum_signed_by_key_2_as_kid_1()),
            "InvalidPostQuantumSignature",
        ),
        dual_vector(
            "post_quantum_untyped_token",
            "ML-DSA-65 token without the peer request typ",
            Some(untyped),
            "InvalidPostQuantumSignature",
        ),
        dual_vector(
            "post_quantum_claims_of_another_request",
            "A valid second signature whose jti differs from the first",
            Some(other_request.post_quantum_jws),
            "PostQuantumClaimsMismatch",
        ),
        DualVector {
            key_set: "postQuantumKey2Only".to_string(),
            ..dual_vector(
                "unknown_post_quantum_kid",
                "kid 1 has an Ed25519 key but no stored ML-DSA-65 key",
                Some(honest.post_quantum_jws),
                "unknown_kid",
            )
        },
    ]
}

/// The checks of the request itself still apply to a dual-signed one
fn request_check_vectors() -> Vec<DualVector> {
    let second = || Some(pair(1, JTI).post_quantum_jws);

    vec![
        DualVector {
            now_seconds: ISSUED_AT + LIFETIME + TOLERANCE + 1,
            ..dual_vector(
                "dual_expired",
                "One second past exp + tolerance",
                second(),
                "Expired",
            )
        },
        DualVector {
            body: r#"{"subject":"other-ref"}"#.to_string(),
            ..dual_vector(
                "dual_body_changed",
                "Body differs from bh",
                second(),
                "RequestMismatch",
            )
        },
        DualVector {
            audience: caller(),
            ..dual_vector(
                "dual_wrong_audience",
                "aud is another instance",
                second(),
                "WrongAudience",
            )
        },
    ]
}

fn dual_outcome(vector: &DualVector, stored: &[StoredKey]) -> String {
    let keys: Vec<PeerKey> = stored
        .iter()
        .map(|key| PeerKey {
            peer_id: Uuid::nil(),
            kid: key.kid.clone(),
            alg: key.alg.clone(),
            public_key: key.public_key.clone(),
            fetched_at: Local::now(),
            expires_at: None,
        })
        .collect();
    let result = verify_peer_request(
        &vector.jws,
        vector.post_quantum_jws.as_deref(),
        &keys,
        &ExpectedPeerRequest {
            audience: vector.audience,
            method: &vector.method,
            path: &vector.path,
            body: vector.body.as_bytes(),
            now: vector.now_seconds,
            tolerance_secs: TOLERANCE,
        },
    );

    match result {
        Ok(_) => "valid".to_string(),
        Err(PeerRequestRejection::UnknownKid(_)) => "unknown_kid".to_string(),
        Err(rejection) => format!("{rejection:?}"),
    }
}

/// What does not depend on the randomness of an ML-DSA signature: the whole
/// token unless it is a compact JWS, of which only `header.payload` is kept
fn deterministic(token: &str) -> String {
    match token.split('.').count() {
        3 => token.rsplit_once('.').unwrap().0.to_string(),
        _ => token.to_string(),
    }
}

fn deterministic_members(vector: &DualVector) -> DualVector {
    DualVector {
        jws: deterministic(&vector.jws),
        post_quantum_jws: vector.post_quantum_jws.as_deref().map(deterministic),
        ..vector.clone()
    }
}

fn render_dual_fixture() -> String {
    let fixture = json!({
        "description": "Federation dual-signed (Ed25519 + ML-DSA-65) peer request contract vectors. Generated by the gateway (mycelium-http-tools tests/peer_request_contract.rs) from the real signers and verifier. TEST ONLY keys. ML-DSA signatures are randomized: a regenerated file differs and is equally valid. Do not edit by hand.",
        "contract": {
            "algorithms": ["EdDSA", "ML-DSA-65"],
            "typ": PEER_REQUEST_TYP,
            "headers": {
                "jws": PEER_REQUEST_SIGNATURE_KEY,
                "postQuantumJws": PEER_REQUEST_SIGNATURE_PQ_KEY,
            },
            "claims": ["iss", "aud", "iat", "exp", "jti", "htm", "htp", "bh"],
            "rule": "jws is always verified (EdDSA only). When the keys stored for the caller include an ML-DSA-65 key, postQuantumJws is required, accepts ML-DSA-65 only, must verify with a stored ML-DSA-65 key and must carry the same claims as jws; otherwise postQuantumJws is not read.",
            "bodyHash": "base64url(sha256(body)), no padding",
            "toleranceSeconds": TOLERANCE,
            "caller": caller(),
            "callee": callee(),
        },
        "keySets": key_sets(),
        "vectors": dual_catalog(),
    });

    let mut rendered = serde_json::to_string_pretty(&fixture).unwrap();
    rendered.push('\n');
    rendered
}

fn dual_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DUAL_FIXTURE_FILE)
}

fn committed_dual_corpus() -> DualCorpus {
    if std::env::var("MYC_REGENERATE_PEER_REQUEST_FIXTURES").is_ok() {
        std::fs::write(dual_fixture_path(), render_dual_fixture()).unwrap();
    }

    let committed = std::fs::read_to_string(dual_fixture_path())
        .expect("fixture missing: regenerate with MYC_REGENERATE_PEER_REQUEST_FIXTURES=1");

    serde_json::from_str(&committed).unwrap()
}

#[test]
fn every_dual_case_has_the_intended_outcome() {
    let key_sets = key_sets();

    for vector in dual_catalog() {
        assert_eq!(
            dual_outcome(&vector, &key_sets[&vector.key_set]),
            vector.expected,
            "{}",
            vector.name
        );
    }
}

#[test]
fn the_dual_catalog_covers_acceptance_and_every_new_refusal() {
    let expected: Vec<String> = dual_catalog()
        .into_iter()
        .map(|vector| vector.expected)
        .collect();

    for outcome in [
        "valid",
        "MissingPostQuantumSignature",
        "InvalidPostQuantumSignature",
        "PostQuantumClaimsMismatch",
        "UnsupportedAlgorithm",
        "unknown_kid",
    ] {
        assert!(expected.iter().any(|one| one == outcome), "{outcome}");
    }
}

/// The committed file cannot equal a fresh run byte for byte; it must carry
/// the same catalog, and the verifier must report each expected outcome
#[test]
fn committed_dual_fixture_carries_the_catalog_and_verifies() {
    let corpus = committed_dual_corpus();
    let catalog = dual_catalog();

    assert_eq!(corpus.key_sets, key_sets());
    assert_eq!(
        corpus
            .vectors
            .iter()
            .map(deterministic_members)
            .collect::<Vec<_>>(),
        catalog
            .iter()
            .map(deterministic_members)
            .collect::<Vec<_>>(),
        "fixture drifted: regenerate it"
    );
    for vector in &corpus.vectors {
        assert_eq!(
            dual_outcome(vector, &corpus.key_sets[&vector.key_set]),
            vector.expected,
            "{}",
            vector.name
        );
    }
}
