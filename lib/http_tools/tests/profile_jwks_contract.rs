//! Cross-language contract for the profile JWKS
//!
//! Produces `jwks-vectors.json`: the documents the gateway really publishes
//! for the TEST ONLY keys 1 and 2 (`PublishedProfileKeys`, Ed25519 only and
//! mixed with ML-DSA-65), JWKS documents with the keys every verifier must
//! trust from each, and the `Cache-Control` lifetimes they must derive.
//! A verifier skips the entries it cannot trust and refuses only a document
//! that leaves it with no key. The Rust verifier runs the same corpus below;
//! the SDKs copy the file.
//!
//! Regenerate (then copy to the SDKs, see the fixture README):
//!
//! ```bash
//! MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES=1 \
//!     cargo test -p mycelium-http-tools --test profile_jwks_contract
//! ```

use myc_core::domain::dtos::profile_signature::{
    JwksMaxAgeSeconds, SigningKeyVersion,
};
use myc_http_tools::{
    functions::read_jwks_cache_max_age,
    models::{
        KeyDerivationPurpose, MlDsaPublicJwk, ProfileJwksUrl,
        PublishedProfileKeys, TrustedProfileKeys, VersionedEd25519Signer,
        VersionedMlDsaSigner,
    },
    settings::{
        PROFILE_JWKS_DEFAULT_MAX_AGE_SECONDS, PROFILE_JWKS_EMPTY_RETRY_SECONDS,
        PROFILE_JWKS_FETCH_TIMEOUT_SECONDS, PROFILE_JWKS_MAX_BYTES,
        PROFILE_JWKS_MAX_MAX_AGE_SECONDS, PROFILE_JWKS_MIN_MAX_AGE_SECONDS,
        PROFILE_JWKS_PATH, PROFILE_JWKS_REFETCH_COOLDOWN_SECONDS,
        PROFILE_SIGNATURE_POLICY_ENV,
    },
};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;

const FIXTURE_FILE: &str = "test/mock/profile-signature/jwks-vectors.json";

/// TEST ONLY: RFC 8032 section 7.1 test vectors 1 and 2 (PKCS#8)
const PRIVATE_PEM_V1: &str = "-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEIJ1hsZ3v/VpguoRK9JLsLMREScVpezJpGXA7rAMcrn9g
-----END PRIVATE KEY-----
";
const PRIVATE_PEM_V2: &str = "-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEIEzNCJso/5banbbDRuwRTg9bijGfNaumJNqM9u1PuKb7
-----END PRIVATE KEY-----
";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JwksVector {
    name: &'static str,
    description: &'static str,
    document: String,
    expected: &'static str,
    expected_kids: Vec<&'static str>,
    expected_post_quantum_kids: Vec<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CacheVector {
    cache_control: Option<&'static str>,
    expected_seconds: u64,
}

// ? ---------------------------------------------------------------------------
// ? Inputs
// ? ---------------------------------------------------------------------------

fn signer(version: u32, pem: &str) -> VersionedEd25519Signer {
    VersionedEd25519Signer::from_pem(
        SigningKeyVersion::try_from(version).unwrap(),
        pem,
    )
    .unwrap()
}

/// TEST ONLY secret the ML-DSA-65 keys 1 and 2 are derived from
const POST_QUANTUM_SECRET: &[u8] = b"TEST ONLY profile signing secret";

fn post_quantum_key(version: u32) -> MlDsaPublicJwk {
    let secret = [POST_QUANTUM_SECRET, &version.to_be_bytes()[..]].concat();

    VersionedMlDsaSigner::derive_from_secret(
        SigningKeyVersion::try_from(version).unwrap(),
        &secret,
        KeyDerivationPurpose::ProfileSigning,
    )
    .unwrap()
    .public_jwk()
    .clone()
}

fn publish(post_quantum_keys: &[MlDsaPublicJwk]) -> String {
    let keys = [
        signer(2, PRIVATE_PEM_V2).public_jwk().clone(),
        signer(1, PRIVATE_PEM_V1).public_jwk().clone(),
    ];
    let published = PublishedProfileKeys::new(
        &keys,
        post_quantum_keys,
        JwksMaxAgeSeconds::default(),
    );

    match published {
        PublishedProfileKeys::Enabled { body, .. } => body.to_string(),
        PublishedProfileKeys::Disabled => unreachable!(),
    }
}

/// The exact body the gateway serves for keys 1 and 2
fn published_document() -> String {
    publish(&[])
}

/// The exact body a gateway in `dual` mode serves for keys 1 and 2
fn published_dual_document() -> String {
    publish(&[post_quantum_key(2), post_quantum_key(1)])
}

/// ML-DSA-65 key 1 with one member replaced (`Value::Null` removes it)
fn post_quantum_key1_with(member: &str, value: Value) -> Value {
    let mut jwk = post_quantum_key(1).to_json();
    let members = jwk.as_object_mut().unwrap();
    match value {
        Value::Null => members.remove(member),
        value => members.insert(member.to_string(), value),
    };
    jwk
}

fn published_keys() -> Vec<Value> {
    let document: Value = serde_json::from_str(&published_document()).unwrap();
    document["keys"].as_array().unwrap().clone()
}

/// Key 1 with one member replaced (`Value::Null` removes it)
fn key1_with(member: &str, value: Value) -> Value {
    let mut jwk = published_keys()[0].clone();
    let members = jwk.as_object_mut().unwrap();
    match value {
        Value::Null => members.remove(member),
        value => members.insert(member.to_string(), value),
    };
    jwk
}

fn without_optional_members() -> Value {
    let mut jwk = published_keys()[0].clone();
    let members = jwk.as_object_mut().unwrap();
    members.remove("use");
    members.remove("alg");
    jwk
}

fn set(keys: Vec<Value>) -> String {
    json!({ "keys": keys }).to_string()
}

// ? ---------------------------------------------------------------------------
// ? Catalog
// ? ---------------------------------------------------------------------------

fn valid(
    name: &'static str,
    description: &'static str,
    document: String,
    expected_kids: Vec<&'static str>,
) -> JwksVector {
    JwksVector {
        name,
        description,
        document,
        expected: "valid",
        expected_kids,
        expected_post_quantum_kids: vec![],
    }
}

/// A valid document that also yields ML-DSA-65 keys
fn valid_dual(
    name: &'static str,
    description: &'static str,
    document: String,
    expected_kids: Vec<&'static str>,
    expected_post_quantum_kids: Vec<&'static str>,
) -> JwksVector {
    JwksVector {
        expected_post_quantum_kids,
        ..valid(name, description, document, expected_kids)
    }
}

fn refused(
    name: &'static str,
    description: &'static str,
    document: String,
) -> JwksVector {
    JwksVector {
        name,
        description,
        document,
        expected: "invalid_jwks",
        expected_kids: vec![],
        expected_post_quantum_kids: vec![],
    }
}

fn catalog() -> Vec<JwksVector> {
    let [key1, key2] =
        [published_keys()[0].clone(), published_keys()[1].clone()];
    let x1 = key1["x"].as_str().unwrap().to_string();
    let rsa = json!({"kty": "RSA", "kid": "3", "n": "AQAB", "e": "AQAB"});

    vec![
        valid(
            "valid_published",
            "Exact document published by the gateway for keys 1 and 2",
            published_document(),
            vec!["1", "2"],
        ),
        valid(
            "valid_single_key",
            "One key",
            set(vec![key1.clone()]),
            vec!["1"],
        ),
        valid(
            "valid_without_optional_members",
            "use and alg are optional",
            set(vec![without_optional_members()]),
            vec!["1"],
        ),
        valid(
            "valid_unknown_members_ignored",
            "Unknown members are ignored (RFC 7517)",
            set(vec![key1_with("extra", json!("ignored")), key2.clone()]),
            vec!["1", "2"],
        ),
        valid(
            "valid_unknown_top_level_members_ignored",
            "Members besides keys are ignored",
            json!({"keys": [key1.clone()], "extra": 1}).to_string(),
            vec!["1"],
        ),
        refused(
            "invalid_not_json",
            "Body is not JSON",
            "not json".to_string(),
        ),
        refused(
            "invalid_not_an_object",
            "Top level is an array",
            json!([key1.clone()]).to_string(),
        ),
        refused(
            "invalid_missing_keys",
            "No keys member",
            json!({}).to_string(),
        ),
        refused(
            "invalid_keys_not_array",
            "keys is not an array",
            json!({"keys": key1.clone()}).to_string(),
        ),
        refused("invalid_empty_keys", "keys is empty", set(vec![])),
        valid(
            "skipped_entry_not_object",
            "An entry that is not an object is skipped",
            set(vec![key1.clone(), json!("x")]),
            vec!["1"],
        ),
        refused(
            "invalid_only_entry_not_object",
            "Nothing usable is left",
            set(vec![json!("x")]),
        ),
        refused(
            "invalid_private_member_d",
            "The only entry carries private key material",
            set(vec![key1_with("d", json!(x1.clone()))]),
        ),
        valid(
            "skipped_private_member_d",
            "An entry carrying private key material is never trusted",
            set(vec![key1_with("d", json!(x1.clone())), key2.clone()]),
            vec!["2"],
        ),
        refused(
            "invalid_kty_rsa",
            "Another key type",
            set(vec![key1_with("kty", json!("RSA"))]),
        ),
        refused(
            "invalid_kty_missing",
            "kty is required",
            set(vec![key1_with("kty", Value::Null)]),
        ),
        refused(
            "invalid_crv_x25519",
            "Another curve",
            set(vec![key1_with("crv", json!("X25519"))]),
        ),
        refused(
            "invalid_x_short",
            "x is not 32 bytes",
            set(vec![key1_with("x", json!("AAAA"))]),
        ),
        refused(
            "invalid_x_padded",
            "x must be Base64URL without padding",
            set(vec![key1_with("x", json!(format!("{x1}=")))]),
        ),
        refused(
            "invalid_x_standard_alphabet",
            "x must use the URL-safe alphabet",
            set(vec![key1_with("x", json!(x1.replace('_', "/")))]),
        ),
        refused(
            "invalid_x_missing",
            "x is required",
            set(vec![key1_with("x", Value::Null)]),
        ),
        refused(
            "invalid_kid_leading_zero",
            "kid must be canonical",
            set(vec![key1_with("kid", json!("01"))]),
        ),
        refused(
            "invalid_kid_zero",
            "kid 0 is reserved",
            set(vec![key1_with("kid", json!("0"))]),
        ),
        refused(
            "invalid_kid_number",
            "kid must be a string",
            set(vec![key1_with("kid", json!(1))]),
        ),
        refused(
            "invalid_kid_overflow",
            "kid must fit in u32",
            set(vec![key1_with("kid", json!("4294967296"))]),
        ),
        refused(
            "invalid_kid_missing",
            "kid is required",
            set(vec![key1_with("kid", Value::Null)]),
        ),
        refused(
            "invalid_duplicate_kid",
            "Two entries share a kid and an algorithm: neither is trusted",
            set(vec![key1.clone(), key1_with("x", key2["x"].clone())]),
        ),
        valid(
            "skipped_duplicate_kid",
            "An ambiguous kid is dropped; the other keys stay trusted",
            set(vec![
                key1.clone(),
                key1_with("x", key2["x"].clone()),
                key2.clone(),
            ]),
            vec!["2"],
        ),
        refused(
            "invalid_use_enc",
            "use must be sig",
            set(vec![key1_with("use", json!("enc"))]),
        ),
        refused(
            "invalid_alg_rs256",
            "alg must be EdDSA",
            set(vec![key1_with("alg", json!("RS256"))]),
        ),
        valid(
            "skipped_foreign_entry_among_good",
            "A key type the verifier does not read is skipped",
            set(vec![key1.clone(), key2.clone(), rsa.clone()]),
            vec!["1", "2"],
        ),
        valid(
            "skipped_every_unusable_entry_among_good",
            "Each unusable form of key 1 is skipped; key 2 stays trusted",
            set(vec![
                key1_with("kty", json!("RSA")),
                key1_with("crv", json!("X25519")),
                key1_with("x", json!("AAAA")),
                key1_with("kid", json!("01")),
                key1_with("use", json!("enc")),
                key1_with("alg", json!("RS256")),
                key2.clone(),
            ]),
            vec!["2"],
        ),
        valid_dual(
            "valid_published_dual",
            "Exact document published in dual mode: two keys per kid",
            published_dual_document(),
            vec!["1", "2"],
            vec!["1", "2"],
        ),
        valid_dual(
            "valid_post_quantum_for_one_kid",
            "A kid may have a key of one algorithm only",
            set(vec![
                key1.clone(),
                post_quantum_key(1).to_json(),
                key2.clone(),
            ]),
            vec!["1", "2"],
            vec!["1"],
        ),
        valid_dual(
            "valid_only_post_quantum_keys",
            "A document may list ML-DSA-65 keys only",
            set(vec![post_quantum_key(1).to_json()]),
            vec![],
            vec!["1"],
        ),
        valid_dual(
            "valid_post_quantum_without_use",
            "use is optional on an AKP key; alg is not",
            set(vec![post_quantum_key1_with("use", Value::Null)]),
            vec![],
            vec!["1"],
        ),
        valid(
            "skipped_every_unusable_post_quantum_entry",
            "Each unusable form of ML-DSA-65 key 1 is skipped",
            set(vec![
                key1.clone(),
                post_quantum_key1_with("priv", json!("AAAA")),
                post_quantum_key1_with("alg", Value::Null),
                post_quantum_key1_with("alg", json!("ML-DSA-44")),
                post_quantum_key1_with("alg", json!("ML-DSA-87")),
                post_quantum_key1_with("alg", json!("EdDSA")),
                post_quantum_key1_with("kty", json!("OKP")),
                post_quantum_key1_with("pub", json!("AAAA")),
                post_quantum_key1_with("pub", Value::Null),
                post_quantum_key1_with("kid", json!("01")),
                post_quantum_key1_with("kid", json!("0")),
                post_quantum_key1_with("use", json!("enc")),
            ]),
            vec!["1"],
        ),
        valid(
            "skipped_duplicate_post_quantum_kid",
            "An ambiguous ML-DSA-65 kid is dropped; its Ed25519 key stays",
            set(vec![
                key1,
                post_quantum_key(1).to_json(),
                post_quantum_key(1).to_json(),
            ]),
            vec!["1"],
        ),
        refused(
            "invalid_only_unusable_post_quantum",
            "Nothing usable is left",
            set(vec![post_quantum_key1_with("priv", json!("AAAA")), rsa]),
        ),
    ]
}

fn cache_catalog() -> Vec<CacheVector> {
    [
        (None, 43_200),
        (Some("public, max-age=43200"), 43_200),
        (Some("public, max-age=600"), 600),
        (Some("Max-Age=600"), 600),
        (Some("max-age=1"), 60),
        (Some("max-age=999999"), 86_400),
        (Some("no-cache"), 43_200),
        (Some("max-age=abc"), 43_200),
    ]
    .into_iter()
    .map(|(cache_control, expected_seconds)| CacheVector {
        cache_control,
        expected_seconds,
    })
    .collect()
}

/// What each verifier fetches for a configured `MYCELIUM_JWKS_URL`
///
/// `resolved` is `null` when the value is a configuration error.
///
fn url_catalog() -> Vec<Value> {
    [
        ("https://gateway.example/.well-known/mycelium-profile-jwks.json", false),
        ("gateway.example", false),
        ("https://gateway.example", false),
        ("https://gateway.example/", false),
        ("gateway.example/prod", false),
        ("https://gateway.example/prod/", false),
        ("https://gateway.example:8443/prod", false),
        ("https://gateway.example/prod/.well-known/mycelium-profile-jwks.json", false),
        ("  gateway.example  ", false),
        ("http://localhost:8080", true),
        ("http://localhost:8080", false),
        ("", false),
        ("/.well-known/mycelium-profile-jwks.json", false),
        ("ftp://gateway.example", true),
        ("https://user:pass@gateway.example", false),
        ("https://gateway.example/prod?tenant=1", false),
        ("https://gateway.example/prod#keys", false),
    ]
    .into_iter()
    .map(|(configured, allow_insecure_http)| {
        let resolved = ProfileJwksUrl::parse(configured, allow_insecure_http)
            .ok()
            .map(|url| url.as_str().to_string());

        json!({
            "configured": configured,
            "allowInsecureHttp": allow_insecure_http,
            "resolved": resolved,
        })
    })
    .collect()
}

// ? ---------------------------------------------------------------------------
// ? Tests
// ? ---------------------------------------------------------------------------

fn render_fixture() -> String {
    let fixture = json!({
        "description": "Profile JWKS contract vectors. Generated by the gateway (mycelium-http-tools tests/profile_jwks_contract.rs) from the real publisher. One kid names up to two keys, told apart by alg (EdDSA, ML-DSA-65). A verifier skips every entry that is not exactly one of the two key forms, drops a kid listed twice for the same algorithm, and refuses a document that leaves it with no key. expectedKids are the trusted Ed25519 kids, expectedPostQuantumKids the trusted ML-DSA-65 kids. TEST ONLY keys (RFC 8032 section 7.1 vectors 1 and 2, the same keys as vectors.json; ML-DSA-65 keys derived from a TEST ONLY secret). Do not edit by hand.",
        "contract": {
            "path": PROFILE_JWKS_PATH,
            "urlVariable": "MYCELIUM_JWKS_URL",
            "insecureHttpVariable": "MYCELIUM_JWKS_ALLOW_INSECURE_HTTP",
            "audienceVariable": "MYC_PROFILE_SIGNATURE_AUDIENCE",
            "policyVariable": PROFILE_SIGNATURE_POLICY_ENV,
            "fetchTimeoutSeconds": PROFILE_JWKS_FETCH_TIMEOUT_SECONDS,
            "maxBytes": PROFILE_JWKS_MAX_BYTES,
            "refetchCooldownSeconds": PROFILE_JWKS_REFETCH_COOLDOWN_SECONDS,
            "emptyRetrySeconds": PROFILE_JWKS_EMPTY_RETRY_SECONDS,
            "defaultMaxAgeSeconds": PROFILE_JWKS_DEFAULT_MAX_AGE_SECONDS,
            "minMaxAgeSeconds": PROFILE_JWKS_MIN_MAX_AGE_SECONDS,
            "maxMaxAgeSeconds": PROFILE_JWKS_MAX_MAX_AGE_SECONDS,
        },
        "published": published_document(),
        "publishedDual": published_dual_document(),
        "vectors": catalog(),
        "cacheControl": cache_catalog(),
        "urls": url_catalog(),
    });

    let mut rendered = serde_json::to_string_pretty(&fixture).unwrap();
    rendered.push('\n');
    rendered
}

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE_FILE)
}

fn trusted_kids(is_trusted: impl Fn(&str) -> bool) -> Vec<String> {
    ["1", "2", "3"]
        .into_iter()
        .filter(|kid| is_trusted(kid))
        .map(str::to_string)
        .collect()
}

fn outcome(document: &str) -> (&'static str, Vec<String>, Vec<String>) {
    match TrustedProfileKeys::from_jwks_document(document.as_bytes()) {
        Err(_) => ("invalid_jwks", vec![], vec![]),
        Ok(keys) => (
            "valid",
            trusted_kids(|kid| keys.key_for(kid).is_some()),
            trusted_kids(|kid| keys.post_quantum_key_for(kid).is_some()),
        ),
    }
}

#[test]
fn rust_verifier_matches_every_jwks_vector() {
    for vector in catalog() {
        let (expected, kids, post_quantum_kids) = outcome(&vector.document);

        assert_eq!(expected, vector.expected, "{}", vector.name);
        assert_eq!(kids, vector.expected_kids, "{}", vector.name);
        assert_eq!(
            post_quantum_kids, vector.expected_post_quantum_kids,
            "{}",
            vector.name
        );
    }
}

/// A gateway that does not sign with ML-DSA publishes what it always did
#[test]
fn the_classical_document_did_not_move() {
    let committed: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture_path()).unwrap())
            .unwrap();

    assert_eq!(committed["published"], published_document());
}

#[test]
fn rust_verifier_matches_every_cache_vector() {
    for vector in cache_catalog() {
        assert_eq!(
            read_jwks_cache_max_age(vector.cache_control).as_secs(),
            vector.expected_seconds,
            "{:?}",
            vector.cache_control
        );
    }
}

#[test]
fn published_document_never_carries_private_or_certificate_members() {
    for key in published_keys() {
        for member in ["d", "x5c", "x5u", "p", "q"] {
            assert!(key.get(member).is_none(), "{member}");
        }
    }
}

#[test]
fn vector_names_are_unique() {
    let mut names: Vec<&str> = catalog().iter().map(|v| v.name).collect();
    let total = names.len();
    names.sort_unstable();
    names.dedup();

    assert_eq!(names.len(), total);
}

#[test]
fn committed_fixture_is_what_the_gateway_produces() {
    let rendered = render_fixture();

    if std::env::var("MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES").is_ok() {
        std::fs::write(fixture_path(), &rendered).unwrap();
    }

    let committed = std::fs::read_to_string(fixture_path())
        .expect("fixture missing: regenerate with MYC_REGENERATE_PROFILE_SIGNATURE_FIXTURES=1")
        .replace("\r\n", "\n");

    assert_eq!(
        committed, rendered,
        "fixture drifted: regenerate and copy to the SDKs"
    );
}
