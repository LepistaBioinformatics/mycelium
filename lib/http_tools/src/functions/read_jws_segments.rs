use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::Value;

/// A token that is not a compact JWS of three non-empty segments, or whose
/// segment is not Base64URL-encoded JSON
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MalformedJws;

/// The three segments of a compact JWS, still encoded
///
/// Nothing read from them is trusted until the signature is verified.
///
#[derive(Clone, Copy, Debug)]
pub struct JwsSegments<'a> {
    pub header: &'a str,
    pub payload: &'a str,
    pub signature: &'a str,
}

impl JwsSegments<'_> {
    /// What the signature covers: `header.payload`
    pub fn signing_input(&self) -> String {
        format!("{}.{}", self.header, self.payload)
    }
}

pub fn split_jws(jws: &str) -> Result<JwsSegments<'_>, MalformedJws> {
    let mut parts = jws.split('.');

    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(header), Some(payload), Some(signature), None)
            if !header.is_empty()
                && !payload.is_empty()
                && !signature.is_empty() =>
        {
            Ok(JwsSegments {
                header,
                payload,
                signature,
            })
        }
        _ => Err(MalformedJws),
    }
}

/// The JSON value of one header or payload segment
pub fn decode_segment(segment: &str) -> Result<Value, MalformedJws> {
    let bytes = URL_SAFE_NO_PAD.decode(segment).map_err(|_| MalformedJws)?;

    serde_json::from_slice(&bytes).map_err(|_| MalformedJws)
}

/// The `kid` a decoded protected header names
pub fn header_kid(header: &Value) -> Result<String, MalformedJws> {
    header
        .get("kid")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or(MalformedJws)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn encode(value: &Value) -> String {
        URL_SAFE_NO_PAD.encode(value.to_string())
    }

    #[test]
    fn splits_three_non_empty_segments() {
        let segments = split_jws("aa.bb.cc").unwrap();

        assert_eq!(segments.header, "aa");
        assert_eq!(segments.payload, "bb");
        assert_eq!(segments.signature, "cc");
        assert_eq!(segments.signing_input(), "aa.bb");
    }

    #[test]
    fn refuses_any_other_shape() {
        for token in [
            "",
            "aa",
            "aa.bb",
            "aa.bb.cc.dd",
            ".bb.cc",
            "aa..cc",
            "aa.bb.",
        ] {
            assert_eq!(split_jws(token).unwrap_err(), MalformedJws);
        }
    }

    #[test]
    fn decodes_a_json_segment() {
        let header = json!({"alg": "ML-DSA-65", "kid": "3"});

        assert_eq!(decode_segment(&encode(&header)).unwrap(), header);
    }

    #[test]
    fn refuses_a_segment_that_is_not_base64url_json() {
        let not_json = URL_SAFE_NO_PAD.encode("not json");

        for segment in ["***", "YQ==", not_json.as_str()] {
            assert_eq!(decode_segment(segment).unwrap_err(), MalformedJws);
        }
    }

    #[test]
    fn reads_the_kid_only_when_it_is_a_string() {
        assert_eq!(header_kid(&json!({"kid": "3"})).unwrap(), "3");

        for header in [json!({}), json!({"kid": 3}), json!({"kid": null})] {
            assert_eq!(header_kid(&header).unwrap_err(), MalformedJws);
        }
    }
}
