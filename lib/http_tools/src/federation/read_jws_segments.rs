use super::PeerRequestRejection;
use crate::functions::{decode_segment, header_kid, split_jws};

use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

pub(super) fn decode_claims<Claims: DeserializeOwned>(
    segment: &str,
) -> Result<Claims, PeerRequestRejection> {
    serde_json::from_value(decode_segment(segment)?)
        .map_err(|_| PeerRequestRejection::Malformed)
}

/// The issuer and key a signed peer request or link state *claims*, read
/// without verification
///
/// Only for finding the issuer's stored keys; nothing here is trusted until
/// the token is verified.
///
pub fn peek_peer_request_issuer(
    jws: &str,
) -> Result<(Uuid, String), PeerRequestRejection> {
    let segments = split_jws(jws)?;
    let kid = header_kid(&decode_segment(segments.header)?)?;

    let payload = decode_segment(segments.payload)?;
    let issuer = payload
        .get("iss")
        .and_then(Value::as_str)
        .and_then(|iss| Uuid::parse_str(iss).ok())
        .ok_or(PeerRequestRejection::Malformed)?;

    Ok((issuer, kid))
}
