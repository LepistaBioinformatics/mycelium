use lazy_static::lazy_static;
use std::env::var_os;
use zstd::DEFAULT_COMPRESSION_LEVEL as ZSTD_DEFAULT_COMPRESSION_LEVEL;

// ? ---------------------------------------------------------------------------
// ? Configure default system constants
// ? ---------------------------------------------------------------------------

/// Mycelium header namespace
///
/// Every header the gateway injects into the downstream request is namespaced
/// under this prefix. The gateway strips all inbound headers matching it from
/// the client request before forwarding, so a client can never forge identity
/// context that a downstream service would attribute to the gateway. Any new
/// `x-mycelium-*` header is therefore covered by construction — never enumerate
/// the keys individually when filtering.
///
pub const MYCELIUM_HEADER_PREFIX: &str = "x-mycelium-";

/// Default profile key
///
/// This is the default key used to store the profile in the request headers and
/// send it to the gateway downstream services.
///
pub const DEFAULT_PROFILE_KEY: &str = "x-mycelium-profile";

/// Default profile signature key
///
/// Carries the compact JWS (EdDSA) issued by the gateway over the exact value
/// of `DEFAULT_PROFILE_KEY`. Signed with the Ed25519 key derived from the
/// primary connection-string HMAC secret; downstream SDKs verify it when
/// `MYCELIUM_JWKS_URL` is set.
///
pub const DEFAULT_PROFILE_SIGNATURE_KEY: &str = "x-mycelium-profile-signature";

/// Default post-quantum profile signature key
///
/// Carries a second compact JWS (`alg: ML-DSA-65`) over the same claims as
/// `DEFAULT_PROFILE_SIGNATURE_KEY`. Sent only when the gateway runs with
/// `postQuantumSignatures = "dual"`, always together with the Ed25519 one.
/// A separate header because each value stays a standard compact JWS.
///
pub const DEFAULT_PROFILE_SIGNATURE_PQ_KEY: &str =
    "x-mycelium-profile-signature-pq";

/// Signed federation peer request
///
/// Carries the compact JWS (EdDSA, `typ: mycelium-peer-request+jwt`) a peer
/// instance signs with its federation key over the request (D-9).
///
pub const PEER_REQUEST_SIGNATURE_KEY: &str = "x-mycelium-peer-signature";

/// Post-quantum signature of a federation peer request
///
/// Carries a second compact JWS (`alg: ML-DSA-65`, same `typ`, same `kid`)
/// over the same claims as `PEER_REQUEST_SIGNATURE_KEY`. Sent only when the
/// calling instance runs with `postQuantumSignatures = "dual"`, always
/// together with the EdDSA one. A callee that stores an ML-DSA-65 key of the
/// caller refuses a request without it. About 4.6 KB: any proxy in front of
/// the callee must accept a header line of that size.
///
pub const PEER_REQUEST_SIGNATURE_PQ_KEY: &str = "x-mycelium-peer-signature-pq";

/// Where an instance serves its federation self-description (FED-03)
pub const INSTANCE_SELF_DESCRIPTION_PATH: &str =
    "/.well-known/mycelium-instance";

/// Where an instance serves its role catalog (D-10, FED-55)
pub const ROLE_CATALOG_PATH: &str = "/.well-known/mycelium-instance/roles";

/// Where a peer asks this instance to handshake again (FED-08)
pub const FEDERATION_HANDSHAKE_PATH: &str = "/federation/handshake";

/// Consumer page a link initiation URL opens (FED-42)
pub const FEDERATION_LINK_START_PATH: &str = "/federation/link/start";

/// Consumer page the browser returns to once a link is settled
pub const FEDERATION_LINK_DONE_PATH: &str = "/federation/link/done";

/// Issuer page a consumer redirects a linking user to, with the signed state
pub const FEDERATION_LINK_AUTHORIZE_PATH: &str = "/federation/link/authorize";

/// Issuer page the hosted login returns to during linking
pub const FEDERATION_LINK_CALLBACK_PATH: &str = "/federation/link/callback";

/// Issuer form the user submits to confirm a link (FED-46)
pub const FEDERATION_LINK_APPROVE_PATH: &str = "/federation/link/approve";

/// Where an issuer tells the consumer a link was confirmed (signed request)
pub const FEDERATION_LINK_CONFIRM_PATH: &str = "/federation/link/confirm";

/// Where a peer pushes a tombstone: grants or a link revoked on its side
/// (FED-22, signed request)
pub const FEDERATION_TOMBSTONE_PATH: &str = "/federation/tombstone";

/// Where a peer asks this instance for a linked subject's grants (FED-11)
pub const FEDERATION_RESOLVE_PATH: &str = "/federation/resolve";

/// Where a peer asks this instance for its guest-role vocabulary (FED-40)
pub const FEDERATION_VOCABULARY_PATH: &str = "/federation/vocabulary";

/// Upper bound of a peer response body read by the federation client
///
/// An answer of a peer signing in `dual` mode carries its assertion twice,
/// once per signature, plus an ML-DSA-65 signature of 4412 characters: the
/// bound leaves each assertion the 64 KiB a single one had.
///
pub const PEER_RESPONSE_MAX_BYTES: usize = 2 * 64 * 1024 + 8 * 1024;

/// Where the gateway is; enables verification in `GatewayProfileData` (same
/// variable as the SDKs). Either the gateway address, to which
/// `PROFILE_JWKS_PATH` is appended, or the complete JWKS endpoint. `https://`
/// only, unless `PROFILE_JWKS_ALLOW_INSECURE_HTTP_ENV` is `true` (development)
pub const PROFILE_JWKS_URL_ENV: &str = "MYCELIUM_JWKS_URL";

/// Development-only switch that accepts an `http://` JWKS URL
pub const PROFILE_JWKS_ALLOW_INSECURE_HTTP_ENV: &str =
    "MYCELIUM_JWKS_ALLOW_INSECURE_HTTP";

/// Path where the gateway publishes the profile JWKS
pub const PROFILE_JWKS_PATH: &str = "/.well-known/mycelium-profile-jwks.json";

/// Upper bound of one JWKS request
pub const PROFILE_JWKS_FETCH_TIMEOUT_SECONDS: u64 = 5;

/// Largest accepted JWKS response body, in bytes
pub const PROFILE_JWKS_MAX_BYTES: usize = 64 * 1024;

/// Minimum interval between JWKS requests (unknown `kid`, failed refresh)
pub const PROFILE_JWKS_REFETCH_COOLDOWN_SECONDS: u64 = 30;

/// Shorter retry interval while no key set was ever downloaded (first use)
pub const PROFILE_JWKS_EMPTY_RETRY_SECONDS: u64 = 5;

/// Cache lifetime when the response carries no usable `max-age` (12 h)
pub const PROFILE_JWKS_DEFAULT_MAX_AGE_SECONDS: u64 = 43_200;

/// Bounds applied to the `max-age` announced by the gateway
pub const PROFILE_JWKS_MIN_MAX_AGE_SECONDS: u64 = 60;
pub const PROFILE_JWKS_MAX_MAX_AGE_SECONDS: u64 = 86_400;

/// Optional symmetric `iat` tolerance, in seconds (default 60)
pub const PROFILE_SIGNATURE_TOLERANCE_ENV: &str =
    "MYC_PROFILE_SIGNATURE_TOLERANCE_SECONDS";

/// Expected `aud`, required whenever verification is enabled
pub const PROFILE_SIGNATURE_AUDIENCE_ENV: &str =
    "MYC_PROFILE_SIGNATURE_AUDIENCE";

/// Default symmetric, inclusive `iat` tolerance, in seconds
pub const DEFAULT_PROFILE_SIGNATURE_TOLERANCE_SECONDS: u64 = 60;

/// Largest accepted `iat` tolerance, in seconds (5 minutes)
///
/// The tolerance is the replay window of a captured signed profile, so a
/// mistyped value must not silently widen it to hours or days.
///
pub const MAX_PROFILE_SIGNATURE_TOLERANCE_SECONDS: u64 = 300;

/// How long an expired key set stays trusted while refreshes fail (1 day)
///
/// Bounds how long a key the gateway retired keeps verifying when the
/// downstream cannot reach the JWKS; after it, requests fail closed.
///
pub const PROFILE_JWKS_MAX_STALE_SECONDS: u64 = 86_400;

/// Largest accepted `x-mycelium-profile-signature` value, in bytes
pub const MAX_PROFILE_SIGNATURE_BYTES: usize = 4096;

/// Largest accepted `x-mycelium-profile-signature-pq` value, in bytes
///
/// An ML-DSA-65 signature alone is 4412 Base64URL characters.
///
pub const MAX_PROFILE_SIGNATURE_PQ_BYTES: usize = 8192;

/// Which signatures a downstream requires: `classical` (default) or `dual`
pub const PROFILE_SIGNATURE_POLICY_ENV: &str = "MYC_PROFILE_SIGNATURE_POLICY";

/// Default email key
///
/// This is the default key used to store the email in the request headers and
/// send it to the gateway downstream services.
///
pub const DEFAULT_EMAIL_KEY: &str = "x-mycelium-email";

/// Default scope key
///
/// The scope key should be used to inject the scope present on the connection
/// string into the request headers and send it to the gateway downstream
/// services.
///
pub const DEFAULT_SCOPE_KEY: &str = "x-mycelium-scope";

/// Default mycelium role key
///
/// This is the default key used to store the mycelium role in the request
/// headers and send it to the gateway downstream services.
///
pub const DEFAULT_MYCELIUM_ROLE_KEY: &str = "x-mycelium-role";

/// Default request id key
///
/// This is the default key used to store the request id in the request headers
/// and send it to the gateway downstream services.
///
pub const DEFAULT_REQUEST_ID_KEY: &str = "x-mycelium-request-id";

/// Default connection string key
///
/// This is the default key used to store the connection string in the request
/// headers and send it to the gateway downstream services.
///
pub const DEFAULT_CONNECTION_STRING_KEY: &str = "x-mycelium-connection-string";

/// Default tenant id key
///
/// This is the default key used to store the tenant id in the request headers
/// and send it to the gateway downstream services.
///
pub const DEFAULT_TENANT_ID_KEY: &str = "x-mycelium-tenant-id";

/// Default forward header key (unofficial, pre-RFC 7239)
///
/// This is the default key used to store the forward header in the request
/// headers and send it to the gateway downstream services.
///
pub const FORWARD_FOR_KEY: &str = "x-forwarded-for";

/// RFC 7239 standard Forwarded header key
///
/// The standard `Forwarded` header as defined in RFC 7239. Takes priority
/// over `X-Forwarded-For` when present. The gateway parses the `for=`
/// directive from this header to resolve the original client IP.
///
pub const RFC7239_FORWARDED_KEY: &str = "forwarded";

/// Default forwarded keys
///
/// This is the default key used to store the forwarded host, protocol and port
/// in the request headers and send it to the gateway downstream services.
///
pub const MYCELIUM_SERVICE_NAME: &str = "x-mycelium-service-name";

/// Default security group key
///
/// This is the default key used to store the security group in the request
/// headers and send it to the gateway downstream services.
///
pub const MYCELIUM_SECURITY_GROUP: &str = "x-mycelium-security-group";

/// Hop-by-hop headers blocklist
///
/// Such keys are used to map the headers that should be removed from the
/// downstream response before stream it back to the client. RFC 7230 § 6.1
/// forbids a proxy from forwarding them. Every other downstream response
/// header is forwarded verbatim.
///
pub const FORWARDING_KEYS: [&str; 9] = [
    "Host",
    "Connection",
    "Keep-Alive",
    "Proxy-Authenticate",
    "Proxy-Authorization",
    "Te",
    "Trailers",
    "Transfer-Encoding",
    "Upgrade",
];

/// Mycelium provider key
///
/// This is the key used to indicate that the request is coming from the
/// internal provider. This key should be used to validate the issuer of the
/// request.
///
pub const MYCELIUM_PROVIDER_KEY: &str = "mycelium";

/// The scope used to indicate MCP routes
pub const MYCELIUM_AI_AWARE: &str = "mycelium-ai-aware";

/// Default compression level
///
/// This is the default compression level used to compress the profile before
/// encoding to Base64.
///
pub const DEFAULT_COMPRESSION_LEVEL: i32 = ZSTD_DEFAULT_COMPRESSION_LEVEL;

// ? ---------------------------------------------------------------------------
// ? Authentication and authorization
// ? ---------------------------------------------------------------------------

lazy_static! {
    #[derive(Debug)]
    pub(crate) static ref PROFILE_FETCHING_URL: String =
        match var_os("PROFILE_FETCHING_URL") {
            Some(path) => path.into_string().unwrap(),
            None => panic!("PROFILE_FETCHING_URL not configured."),
        };
}

// ? ---------------------------------------------------------------------------
// ? Rate limiting
// ? ---------------------------------------------------------------------------

/// Standard IETF draft header naming the policy of each applied limit.
pub const RATE_LIMIT_POLICY_KEY: &str = "ratelimit-policy";

/// Standard IETF draft header with the remaining quota of each applied limit.
pub const RATE_LIMIT_KEY: &str = "ratelimit";

/// Internal header carrying the real client IP from the gateway to its own
/// MCP loopback. Stripped like every `x-mycelium-*` header before forwarding.
pub const MCP_LOOPBACK_CLIENT_IP_KEY: &str = "x-mycelium-rate-limit-client-ip";

/// Internal header carrying the per-boot proof that the loopback request came
/// from this gateway's MCP handler. Never forwarded.
pub const MCP_LOOPBACK_PROOF_KEY: &str = "x-mycelium-rate-limit-proof";
