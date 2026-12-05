//! Cross-language contract for the dual (Ed25519 + ML-DSA-65) profile
//! signature
//!
//! Produces `dual-vectors.json` from the real gateway code paths
//! (`compress_and_encode_profile_to_base64`, `sign_profile_payload` with
//! `VersionedEd25519Signer` and `VersionedMlDsaSigner`, `PublishedProfileKeys`)
//! with fixed TEST ONLY keys and a fixed clock.
//!
//! ML-DSA signing is randomized, so regenerating yields different, equally
//! valid signatures: unlike `vectors.json`, the committed file cannot be
//! compared byte for byte with a fresh run. This test instead proves that
//! the committed file still carries the catalog below (names, expectations
//! and every deterministic member) and that the Rust verifier reports the
//! expected outcome for each committed case.
//!
//! Regenerate (then copy to the SDKs, see the fixture README):
//!
//! ```bash
//! MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES=1 \
//!     cargo test -p mycelium-http-tools --test profile_dual_signature_contract
//! ```

use aws_lc_rs::signature::{PqdsaKeyPair, ML_DSA_65_SIGNING};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use myc_core::domain::dtos::{
    profile::Profile,
    profile_signature::{
        JwksMaxAgeSeconds, ProfileHeaderHash, ProfileSignatureAudience,
        SigningKeyVersion, UnixTimestampSeconds,
    },
};
use myc_http_tools::{
    functions::{
        compress_and_encode_profile_to_base64, sign_profile_payload,
        verify_and_decode_profile,
    },
    models::{
        ClaimsSigner, MlDsaPublicJwk, ProfileSignaturePolicy,
        ProfileSignatureTolerance, ProfileSignatureVerifier,
        PublishedProfileKeys, SignedProfileHeaders, TrustedProfileKeys,
        VersionedEd25519Signer, VersionedMlDsaSigner,
    },
    settings::{
        DEFAULT_PROFILE_KEY, DEFAULT_PROFILE_SIGNATURE_KEY,
        DEFAULT_PROFILE_SIGNATURE_PQ_KEY, MAX_PROFILE_SIGNATURE_BYTES,
        MAX_PROFILE_SIGNATURE_PQ_BYTES, PROFILE_SIGNATURE_POLICY_ENV,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use uuid::Uuid;

/// TEST ONLY: RFC 8032 section 7.1 test vectors 1 and 2 (PKCS#8)
const PRIVATE_PEM_V1: &str = "-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEIJ1hsZ3v/VpguoRK9JLsLMREScVpezJpGXA7rAMcrn9g
-----END PRIVATE KEY-----
";
const PRIVATE_PEM_V2: &str = "-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEIEzNCJso/5banbbDRuwRTg9bijGfNaumJNqM9u1PuKb7
-----END PRIVATE KEY-----
";

/// TEST ONLY ML-DSA-65 seeds of key versions 1 and 2
const POST_QUANTUM_SEED_V1: [u8; 32] = [0x11; 32];
const POST_QUANTUM_SEED_V2: [u8; 32] = [0x22; 32];

const ISSUED_AT: u64 = 1_800_000_000;
const TOLERANCE: u64 = 60;
const AUDIENCE: &str = "billing-api";
const FIXTURE_FILE: &str = "test/mock/profile-signature/dual-vectors.json";

// ? ---------------------------------------------------------------------------
// ? Fixture model
// ? ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Vector {
    name: String,
    description: String,
    policy: String,
    key_set: String,
    profile_header: String,
    signature: String,
    post_quantum_signature: Option<String>,
    now_seconds: u64,
    tolerance_seconds: u64,
    expected_audience: String,
    expected: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Corpus {
    key_sets: BTreeMap<String, String>,
    vectors: Vec<Vector>,
}

// ? ---------------------------------------------------------------------------
// ? Keys
// ? ---------------------------------------------------------------------------

fn version(value: u32) -> SigningKeyVersion {
    SigningKeyVersion::try_from(value).unwrap()
}

fn classical(value: u32) -> VersionedEd25519Signer {
    let pem = [PRIVATE_PEM_V1, PRIVATE_PEM_V2][value as usize - 1];

    VersionedEd25519Signer::from_pem(version(value), pem).unwrap()
}

fn seed(value: u32) -> [u8; 32] {
    [POST_QUANTUM_SEED_V1, POST_QUANTUM_SEED_V2][value as usize - 1]
}

fn post_quantum(value: u32) -> VersionedMlDsaSigner {
    VersionedMlDsaSigner::from_seed(version(value), &seed(value)).unwrap()
}

fn publish(post_quantum_versions: &[u32]) -> String {
    let keys = [
        classical(1).public_jwk().clone(),
        classical(2).public_jwk().clone(),
    ];
    let post_quantum_keys: Vec<MlDsaPublicJwk> = post_quantum_versions
        .iter()
        .map(|value| post_quantum(*value).public_jwk().clone())
        .collect();
    let published = PublishedProfileKeys::new(
        &keys,
        &post_quantum_keys,
        JwksMaxAgeSeconds::default(),
    );

    match published {
        PublishedProfileKeys::Enabled { body, .. } => body.to_string(),
        PublishedProfileKeys::Disabled => unreachable!(),
    }
}

/// The key sets a verifier trusts in the vectors, by name
fn key_sets() -> BTreeMap<String, String> {
    [
        ("dual", publish(&[1, 2])),
        ("classicalOnly", publish(&[])),
        ("postQuantumKey2Only", publish(&[2])),
    ]
    .into_iter()
    .map(|(name, document)| (name.to_string(), document))
    .collect()
}

// ? ---------------------------------------------------------------------------
// ? Token builders
// ? ---------------------------------------------------------------------------

fn profile_header(account: u128) -> String {
    let profile = Profile::new(
        vec![],
        Uuid::from_u128(account),
        false,
        false,
        true,
        true,
        true,
        true,
        false,
        false,
        None,
        None,
        None,
    );

    compress_and_encode_profile_to_base64(profile).unwrap()
}

fn issue(
    header: &str,
    signer: &impl ClaimsSigner,
    audience: &str,
    issued_at: u64,
) -> String {
    sign_profile_payload(
        header,
        ProfileSignatureAudience::try_from(audience.to_string()).unwrap(),
        signer,
        UnixTimestampSeconds::try_from(issued_at).unwrap(),
    )
    .unwrap()
}

fn encode_segment(value: &Value) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(value).unwrap())
}

/// Sign an arbitrary header/claims pair with ML-DSA-65 key `value`, for
/// validly signed hostile tokens
fn sign_raw(header: Value, claims: Value, value: u32) -> String {
    let message =
        format!("{}.{}", encode_segment(&header), encode_segment(&claims));
    let pair =
        PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, &seed(value)).unwrap();
    let mut signature = vec![0u8; pair.algorithm().signature_len()];
    let written = pair.sign(message.as_bytes(), &mut signature).unwrap();
    signature.truncate(written);

    format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature))
}

fn post_quantum_header(kid: &str) -> Value {
    json!({ "alg": "ML-DSA-65", "kid": kid })
}

fn valid_claims(header: &str) -> Value {
    json!({
        "iat": ISSUED_AT,
        "ph": ProfileHeaderHash::from_profile_header(header).as_str(),
        "aud": AUDIENCE,
    })
}

fn with_member(mut base: Value, key: &str, value: Value) -> Value {
    base[key] = value;
    base
}

fn without_member(mut base: Value, key: &str) -> Value {
    base.as_object_mut().unwrap().remove(key);
    base
}

/// The same token with the last signature byte flipped
fn corrupt_signature(token: &str) -> String {
    let (message, signature) = token.rsplit_once('.').unwrap();
    let mut raw = URL_SAFE_NO_PAD.decode(signature).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 0x01;

    format!("{message}.{}", URL_SAFE_NO_PAD.encode(raw))
}

// ? ---------------------------------------------------------------------------
// ? Catalog
// ? ---------------------------------------------------------------------------

struct Inputs {
    header: String,
    signature: String,
    post_quantum_signature: String,
}

fn inputs() -> Inputs {
    let header = profile_header(0x1111_1111_1111_4111_8111_1111_1111_1111);

    Inputs {
        signature: issue(&header, &classical(1), AUDIENCE, ISSUED_AT),
        post_quantum_signature: issue(
            &header,
            &post_quantum(1),
            AUDIENCE,
            ISSUED_AT,
        ),
        header,
    }
}

fn vector(
    inputs: &Inputs,
    name: &str,
    description: &str,
    post_quantum_signature: Option<String>,
    expected: &str,
) -> Vector {
    Vector {
        name: name.to_string(),
        description: description.to_string(),
        policy: "dual".to_string(),
        key_set: "dual".to_string(),
        profile_header: inputs.header.clone(),
        signature: inputs.signature.clone(),
        post_quantum_signature,
        now_seconds: ISSUED_AT,
        tolerance_seconds: TOLERANCE,
        expected_audience: AUDIENCE.to_string(),
        expected: expected.to_string(),
    }
}

fn catalog() -> Vec<Vector> {
    let inputs = inputs();
    let mut vectors = acceptance_vectors(&inputs);
    vectors.extend(policy_vectors(&inputs));
    vectors.extend(post_quantum_rejection_vectors(&inputs));
    vectors.extend(hostile_post_quantum_vectors(&inputs));
    vectors.extend(classical_precedence_vectors(&inputs));
    vectors
}

fn acceptance_vectors(inputs: &Inputs) -> Vec<Vector> {
    let pair = Some(inputs.post_quantum_signature.clone());
    let key2 =
        Some(issue(&inputs.header, &post_quantum(2), AUDIENCE, ISSUED_AT));

    vec![
        vector(
            inputs,
            "valid_dual",
            "Both signatures by key 1 over the same claims",
            pair.clone(),
            "valid",
        ),
        Vector {
            signature: issue(
                &inputs.header,
                &classical(2),
                AUDIENCE,
                ISSUED_AT,
            ),
            ..vector(
                inputs,
                "valid_dual_key_2",
                "Both signatures by key 2",
                key2.clone(),
                "valid",
            )
        },
        vector(
            inputs,
            "valid_dual_with_different_kids",
            "Each signature is checked on its own: Ed25519 key 1, ML-DSA key 2",
            key2,
            "valid",
        ),
        Vector {
            now_seconds: ISSUED_AT + TOLERANCE,
            ..vector(
                inputs,
                "valid_dual_at_the_tolerance_edge",
                "The time window is inclusive for both signatures",
                pair,
                "valid",
            )
        },
    ]
}

/// What the `classical` policy does with the post-quantum header: nothing
fn policy_vectors(inputs: &Inputs) -> Vec<Vector> {
    let under_classical = |name: &str, description: &str, value| Vector {
        policy: "classical".to_string(),
        ..vector(inputs, name, description, value, "valid")
    };

    vec![
        under_classical(
            "classical_policy_accepts_a_dual_pair",
            "A dual pair is valid for a verifier that only requires Ed25519",
            Some(inputs.post_quantum_signature.clone()),
        ),
        under_classical(
            "classical_policy_without_post_quantum_header",
            "The post-quantum header is not required",
            None,
        ),
        under_classical(
            "classical_policy_ignores_a_garbage_post_quantum_header",
            "The post-quantum header is not read at all",
            Some("garbage".to_string()),
        ),
        Vector {
            key_set: "classicalOnly".to_string(),
            ..under_classical(
                "classical_policy_with_a_classical_only_key_set",
                "A gateway that does not sign with ML-DSA",
                None,
            )
        },
    ]
}

fn post_quantum_rejection_vectors(inputs: &Inputs) -> Vec<Vector> {
    let header = &inputs.header;
    let other_header =
        profile_header(0x2222_2222_2222_4222_8222_2222_2222_2222);
    let oversized = format!(
        "{}.{}.{}",
        encode_segment(&post_quantum_header("1")),
        encode_segment(&valid_claims(header)),
        "A".repeat(MAX_PROFILE_SIGNATURE_PQ_BYTES)
    );
    let reject = |name: &str, description: &str, value, expected: &str| {
        vector(inputs, name, description, value, expected)
    };

    vec![
        reject(
            "missing_post_quantum_signature",
            "The dual policy requires the post-quantum header",
            None,
            "missing_post_quantum_signature",
        ),
        reject(
            "empty_post_quantum_signature",
            "An empty header is a missing one",
            Some(String::new()),
            "missing_post_quantum_signature",
        ),
        reject(
            "malformed_post_quantum_two_segments",
            "Not a compact JWS",
            Some("e30.e30".to_string()),
            "malformed_signature",
        ),
        reject(
            "malformed_post_quantum_oversized",
            "Larger than the post-quantum header limit",
            Some(oversized),
            "malformed_signature",
        ),
        reject(
            "unsupported_algorithm_eddsa_in_post_quantum_header",
            "The Ed25519 signature cannot stand in for the ML-DSA one",
            Some(inputs.signature.clone()),
            "unsupported_algorithm",
        ),
        Vector {
            key_set: "postQuantumKey2Only".to_string(),
            ..reject(
                "unknown_post_quantum_key",
                "The kid has an Ed25519 key but no trusted ML-DSA-65 key",
                Some(inputs.post_quantum_signature.clone()),
                "unknown_key",
            )
        },
        Vector {
            key_set: "classicalOnly".to_string(),
            ..reject(
                "unknown_post_quantum_key_classical_only_key_set",
                "The dual policy against a gateway that publishes no ML-DSA key",
                Some(inputs.post_quantum_signature.clone()),
                "unknown_key",
            )
        },
        reject(
            "invalid_post_quantum_signature_corrupted",
            "One signature bit flipped",
            Some(corrupt_signature(&inputs.post_quantum_signature)),
            "invalid_signature",
        ),
        reject(
            "invalid_post_quantum_signature_other_key",
            "Signed by ML-DSA key 2 under kid 1",
            Some(sign_raw(post_quantum_header("1"), valid_claims(header), 2)),
            "invalid_signature",
        ),
        reject(
            "post_quantum_profile_hash_mismatch",
            "A valid ML-DSA signature of another profile",
            Some(issue(&other_header, &post_quantum(1), AUDIENCE, ISSUED_AT)),
            "profile_hash_mismatch",
        ),
        reject(
            "post_quantum_audience_mismatch",
            "A valid ML-DSA signature issued for another service",
            Some(issue(header, &post_quantum(1), "other-api", ISSUED_AT)),
            "audience_mismatch",
        ),
        reject(
            "post_quantum_timestamp_out_of_tolerance",
            "A valid ML-DSA signature issued outside the time window",
            Some(issue(
                header,
                &post_quantum(1),
                AUDIENCE,
                ISSUED_AT - TOLERANCE - 1,
            )),
            "timestamp_out_of_tolerance",
        ),
    ]
}

/// Validly signed ML-DSA tokens whose header or claims must be refused
fn hostile_post_quantum_vectors(inputs: &Inputs) -> Vec<Vector> {
    let claims = valid_claims(&inputs.header);
    let hostile = |name: &str, description: &str, header, claims, expected| {
        vector(
            inputs,
            name,
            description,
            Some(sign_raw(header, claims, 1)),
            expected,
        )
    };

    vec![
        hostile(
            "post_quantum_other_parameter_set",
            "alg names another ML-DSA parameter set",
            with_member(post_quantum_header("1"), "alg", json!("ML-DSA-87")),
            claims.clone(),
            "unsupported_algorithm",
        ),
        hostile(
            "post_quantum_alg_none",
            "alg none",
            with_member(post_quantum_header("1"), "alg", json!("none")),
            claims.clone(),
            "unsupported_algorithm",
        ),
        hostile(
            "post_quantum_forbidden_jwk_member",
            "A header that brings its own key",
            with_member(post_quantum_header("1"), "jwk", json!({})),
            claims.clone(),
            "malformed_signature",
        ),
        hostile(
            "post_quantum_forbidden_crit_member",
            "A critical extension",
            with_member(post_quantum_header("1"), "crit", json!(["b64"])),
            claims.clone(),
            "malformed_signature",
        ),
        hostile(
            "post_quantum_missing_kid",
            "No kid",
            without_member(post_quantum_header("1"), "kid"),
            claims.clone(),
            "unknown_key",
        ),
        hostile(
            "post_quantum_non_canonical_kid",
            "kid with a leading zero",
            post_quantum_header("01"),
            claims.clone(),
            "unknown_key",
        ),
        hostile(
            "post_quantum_claims_without_ph",
            "Authentic claims without the profile hash",
            post_quantum_header("1"),
            without_member(claims.clone(), "ph"),
            "invalid_claims",
        ),
        hostile(
            "post_quantum_claims_with_string_iat",
            "iat must be an integer",
            post_quantum_header("1"),
            with_member(claims, "iat", json!(ISSUED_AT.to_string())),
            "invalid_claims",
        ),
    ]
}

/// The Ed25519 signature is checked first: its reason wins
fn classical_precedence_vectors(inputs: &Inputs) -> Vec<Vector> {
    let pair = Some(inputs.post_quantum_signature.clone());
    let with_signature =
        |name: &str, description: &str, signature, expected| Vector {
            signature,
            ..vector(inputs, name, description, pair.clone(), expected)
        };

    vec![
        with_signature(
            "classical_missing_with_valid_post_quantum",
            "A valid ML-DSA signature does not replace the Ed25519 one",
            String::new(),
            "missing_signature",
        ),
        with_signature(
            "classical_invalid_with_valid_post_quantum",
            "A corrupted Ed25519 signature refuses the pair",
            corrupt_signature(&inputs.signature),
            "invalid_signature",
        ),
        with_signature(
            "malformed_ml_dsa_token_in_classical_header",
            "The ML-DSA signature cannot stand in for the Ed25519 one: it \
             exceeds that header's size limit before its alg is read",
            inputs.post_quantum_signature.clone(),
            "malformed_signature",
        ),
    ]
}

// ? ---------------------------------------------------------------------------
// ? Fixture
// ? ---------------------------------------------------------------------------

fn render_fixture() -> String {
    let fixture = json!({
        "description": "Dual profile signature contract vectors. Generated by the gateway (mycelium-http-tools tests/profile_dual_signature_contract.rs) from the real signers and publisher. ML-DSA signing is randomized: regenerating changes the ML-DSA signatures, never their validity. TEST ONLY keys (RFC 8032 section 7.1 vectors 1 and 2; ML-DSA-65 seeds 0x11 and 0x22 repeated 32 times). Do not edit by hand.",
        "contract": {
            "profileHeader": DEFAULT_PROFILE_KEY,
            "signatureHeader": DEFAULT_PROFILE_SIGNATURE_KEY,
            "postQuantumSignatureHeader": DEFAULT_PROFILE_SIGNATURE_PQ_KEY,
            "algorithm": "EdDSA",
            "postQuantumAlgorithm": MlDsaPublicJwk::algorithm(),
            "maxSignatureBytes": MAX_PROFILE_SIGNATURE_BYTES,
            "maxPostQuantumSignatureBytes": MAX_PROFILE_SIGNATURE_PQ_BYTES,
            "policyVariable": PROFILE_SIGNATURE_POLICY_ENV,
            "policies": ["classical", "dual"],
            "defaultPolicy": "classical",
            "rules": [
                "classical: verify the Ed25519 header exactly as vectors.json describes; never read the post-quantum header",
                "dual: verify the Ed25519 header first and report its reason; then verify the post-quantum header by the same rules and precedence, with alg ML-DSA-65, the ML-DSA-65 key of its kid and its own size limit",
                "dual: an absent or empty post-quantum header is missing_post_quantum_signature",
                "each header accepts one algorithm only; the two kids need not be equal",
            ],
        },
        "keySets": key_sets(),
        "vectors": catalog(),
    });

    let mut rendered = serde_json::to_string_pretty(&fixture).unwrap();
    rendered.push('\n');
    rendered
}

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE_FILE)
}

fn committed_corpus() -> Corpus {
    if std::env::var("MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES").is_ok() {
        std::fs::write(fixture_path(), render_fixture()).unwrap();
    }

    let committed = std::fs::read_to_string(fixture_path())
        .expect("fixture missing: regenerate with MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES=1");

    serde_json::from_str(&committed).unwrap()
}

// ? ---------------------------------------------------------------------------
// ? Tests
// ? ---------------------------------------------------------------------------

fn policy(name: &str) -> ProfileSignaturePolicy {
    ProfileSignaturePolicy::from_variable(Some(&name.to_string())).unwrap()
}

fn verifier(corpus: &Corpus, vector: &Vector) -> ProfileSignatureVerifier {
    let document = &corpus.key_sets[&vector.key_set];
    let tolerance = vector.tolerance_seconds.to_string();

    ProfileSignatureVerifier::new(
        Arc::new(
            TrustedProfileKeys::from_jwks_document(document.as_bytes())
                .unwrap(),
        ),
        ProfileSignatureTolerance::from_variable(Some(&tolerance)).unwrap(),
        Some(
            ProfileSignatureAudience::try_from(
                vector.expected_audience.clone(),
            )
            .unwrap(),
        ),
    )
    .with_policy(policy(&vector.policy))
}

fn outcome(corpus: &Corpus, vector: &Vector) -> String {
    let headers = SignedProfileHeaders {
        profile: &vector.profile_header,
        signature: &vector.signature,
        post_quantum_signature: vector.post_quantum_signature.as_deref(),
    };
    let result = verify_and_decode_profile(
        &headers,
        &verifier(corpus, vector),
        UnixTimestampSeconds::try_from(vector.now_seconds).unwrap(),
    );

    match result {
        Ok(_) => "valid".to_string(),
        Err(reason) => reason.as_str().to_string(),
    }
}

/// Run first: it is the test that writes the fixture when asked to
#[test]
fn rust_verifier_matches_every_committed_vector() {
    let corpus = committed_corpus();
    assert_eq!(corpus.vectors.len(), 31);

    let mismatches: Vec<String> = corpus
        .vectors
        .iter()
        .filter_map(|vector| {
            let actual = outcome(&corpus, vector);
            (actual != vector.expected).then(|| {
                format!(
                    "{}: expected {}, got {actual}",
                    vector.name, vector.expected
                )
            })
        })
        .collect();

    assert!(mismatches.is_empty(), "{mismatches:#?}");
}

/// A fresh run of the generator passes the verifier too
#[test]
fn rust_verifier_matches_every_fresh_vector() {
    let corpus = Corpus {
        key_sets: key_sets(),
        vectors: catalog(),
    };

    for vector in &corpus.vectors {
        assert_eq!(
            outcome(&corpus, vector),
            vector.expected,
            "{}",
            vector.name
        );
    }
}

/// Everything but the randomized ML-DSA signatures must equal the catalog
#[test]
fn committed_fixture_carries_the_catalog() {
    let without_post_quantum_signature = |vector: &Vector| Vector {
        post_quantum_signature: None,
        ..vector.clone()
    };
    let is_deterministic = |vector: &Vector| {
        !vector
            .signature
            .starts_with(&encode_segment(&post_quantum_header("1")))
    };
    let committed = committed_corpus();
    let fresh = catalog();

    assert_eq!(committed.key_sets, key_sets());
    assert_eq!(committed.vectors.len(), fresh.len());
    for (committed, fresh) in committed.vectors.iter().zip(&fresh) {
        if !is_deterministic(fresh) {
            assert_eq!(committed.name, fresh.name);
            continue;
        }

        assert_eq!(
            without_post_quantum_signature(committed),
            without_post_quantum_signature(fresh),
            "fixture drifted: regenerate and copy to the SDKs"
        );
    }
}

#[test]
fn vector_names_are_unique() {
    let mut names: Vec<String> =
        catalog().into_iter().map(|vector| vector.name).collect();
    let total = names.len();
    names.sort_unstable();
    names.dedup();

    assert_eq!(names.len(), total);
}

#[test]
fn post_quantum_signatures_fit_their_header_limit() {
    let largest = catalog()
        .iter()
        .filter(|vector| vector.expected == "valid")
        .filter_map(|vector| vector.post_quantum_signature.as_ref())
        .map(String::len)
        .max()
        .unwrap();

    assert!(largest > MAX_PROFILE_SIGNATURE_BYTES, "{largest}");
    assert!(largest < MAX_PROFILE_SIGNATURE_PQ_BYTES, "{largest}");
}
