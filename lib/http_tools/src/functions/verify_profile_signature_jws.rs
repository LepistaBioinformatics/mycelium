use super::{
    check_profile_signature_claims, read_profile_signature_claims,
    verify_ml_dsa_signature,
};
use crate::models::{
    MlDsaPublicJwk, ProfileSignatureScheme, ProfileSignatureVerifier,
    TrustedProfileKeys,
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{crypto::verify, Algorithm};
use myc_core::domain::dtos::profile_signature::{
    ProfileSignatureRejection, UnixTimestampSeconds,
};
use serde_json::{Map, Value};

/// JOSE members a strict verifier must never honor
const FORBIDDEN_HEADER_MEMBERS: [&str; 6] =
    ["crit", "b64", "jku", "jwk", "x5u", "x5c"];

/// The three still-encoded segments of a compact JWS
struct CompactJws<'a> {
    header: &'a str,
    payload: &'a str,
    signature: &'a str,
}

/// Verify that one signature header authenticates `profile_header`
///
/// The check both schemes share: compact JWS within the scheme's size, the
/// scheme's one algorithm, no forbidden header member, a trusted canonical
/// `kid` of that algorithm, then the claims `{iat, ph, aud}`. Checks run in
/// the precedence shared with every SDK, so all verifiers report the same
/// reason for the same input.
///
pub(crate) fn verify_profile_signature_jws(
    profile_header: &str,
    signature_header: &str,
    scheme: ProfileSignatureScheme,
    verifier: &ProfileSignatureVerifier,
    now: UnixTimestampSeconds,
) -> Result<(), ProfileSignatureRejection> {
    let token = split_token(signature_header, scheme)?;
    let header = decode_object(token.header)
        .ok_or(ProfileSignatureRejection::MalformedSignature)?;
    let kid = select_kid(&header, scheme)?;
    let payload = verify_segments(&token, kid, scheme, verifier.keys())?;
    let claims = read_profile_signature_claims(&payload)?;

    check_profile_signature_claims(&claims, profile_header, verifier, now)
}

fn split_token(
    signature_header: &str,
    scheme: ProfileSignatureScheme,
) -> Result<CompactJws<'_>, ProfileSignatureRejection> {
    if signature_header.is_empty() {
        return Err(scheme.missing());
    }

    let parts: Vec<&str> = signature_header.split('.').collect();
    let [header, payload, signature] = parts.as_slice() else {
        return Err(ProfileSignatureRejection::MalformedSignature);
    };

    if signature_header.len() > scheme.max_bytes() {
        return Err(ProfileSignatureRejection::MalformedSignature);
    }

    Ok(CompactJws {
        header,
        payload,
        signature,
    })
}

fn decode_object(segment: &str) -> Option<Map<String, Value>> {
    let bytes = URL_SAFE_NO_PAD.decode(segment).ok()?;

    match serde_json::from_slice::<Value>(&bytes).ok()? {
        Value::Object(members) => Some(members),
        _ => None,
    }
}

/// The `kid` of a header that names the scheme's algorithm and nothing unsafe
fn select_kid(
    header: &Map<String, Value>,
    scheme: ProfileSignatureScheme,
) -> Result<&str, ProfileSignatureRejection> {
    if header.get("alg").and_then(Value::as_str) != Some(scheme.algorithm()) {
        return Err(ProfileSignatureRejection::UnsupportedAlgorithm);
    }

    if FORBIDDEN_HEADER_MEMBERS
        .iter()
        .any(|member| header.contains_key(*member))
    {
        return Err(ProfileSignatureRejection::MalformedSignature);
    }

    header
        .get("kid")
        .and_then(Value::as_str)
        .ok_or(ProfileSignatureRejection::UnknownKey)
}

/// The decoded payload, once the signature is authentic under a trusted key
fn verify_segments(
    token: &CompactJws<'_>,
    kid: &str,
    scheme: ProfileSignatureScheme,
    keys: &TrustedProfileKeys,
) -> Result<Vec<u8>, ProfileSignatureRejection> {
    let message = format!("{}.{}", token.header, token.payload);
    let is_authentic = match scheme {
        ProfileSignatureScheme::Classical => {
            classical_is_authentic(token, kid, keys, message.as_bytes())?
        }
        ProfileSignatureScheme::PostQuantum => {
            post_quantum_is_authentic(token, kid, keys, message.as_bytes())?
        }
    };

    is_authentic
        .then(|| URL_SAFE_NO_PAD.decode(token.payload).ok())
        .flatten()
        .ok_or(ProfileSignatureRejection::InvalidSignature)
}

fn classical_is_authentic(
    token: &CompactJws<'_>,
    kid: &str,
    keys: &TrustedProfileKeys,
    message: &[u8],
) -> Result<bool, ProfileSignatureRejection> {
    let key = keys
        .key_for(kid)
        .ok_or(ProfileSignatureRejection::UnknownKey)?;
    decode_segments(token)?;

    Ok(
        verify(token.signature, message, key, Algorithm::EdDSA)
            .unwrap_or(false),
    )
}

fn post_quantum_is_authentic(
    token: &CompactJws<'_>,
    kid: &str,
    keys: &TrustedProfileKeys,
    message: &[u8],
) -> Result<bool, ProfileSignatureRejection> {
    let key = keys
        .post_quantum_key_for(kid)
        .ok_or(ProfileSignatureRejection::UnknownKey)?;
    let signature = decode_segments(token)?;

    Ok(verify_ml_dsa_signature(
        MlDsaPublicJwk::PARAMETER_SET,
        key.public_key(),
        message,
        &signature,
    ))
}

/// The raw signature, once payload and signature are both Base64URL
fn decode_segments(
    token: &CompactJws<'_>,
) -> Result<Vec<u8>, ProfileSignatureRejection> {
    URL_SAFE_NO_PAD
        .decode(token.payload)
        .map_err(|_| ProfileSignatureRejection::MalformedSignature)?;

    URL_SAFE_NO_PAD
        .decode(token.signature)
        .map_err(|_| ProfileSignatureRejection::MalformedSignature)
}
