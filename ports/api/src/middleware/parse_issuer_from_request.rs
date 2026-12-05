use actix_web::HttpRequest;
use actix_web_httpauth::headers::authorization::{Authorization, Bearer};
use awc::http::header::Header;
use myc_http_tools::{
    functions::{decode_segment, split_jws},
    responses::GatewayError,
};
use serde_json::Value;

/// Parse issuer from request
///
/// Returns the lower-cased `iss` the bearer token *claims* and the token.
/// Nothing is verified here: the issuer only selects which provider
/// (internal or external) is asked to verify the token.
#[tracing::instrument(name = "parse_issuer_from_request", skip_all)]
pub(crate) async fn parse_issuer_from_request(
    req: HttpRequest,
) -> Result<(String, String), GatewayError> {
    let token = Authorization::<Bearer>::parse(&req)
        .map_err(|err| {
            tracing::error!("Unable to parse Authorization header: {err}");

            GatewayError::Unauthorized(
                "Unable to parse Authorization header".to_string(),
            )
        })?
        .to_string()
        .replace("Bearer ", "")
        .replace("bearer ", "");

    let issuer = read_claimed_issuer(&token)?;

    Ok((issuer, token))
}

/// The `iss` claim of a compact JWS, whatever algorithm its header names
///
/// Reads the payload only, so a token signed with an algorithm unknown to
/// a JWT library (EdDSA, ML-DSA) still reaches its provider's verifier.
///
fn read_claimed_issuer(token: &str) -> Result<String, GatewayError> {
    let unparsable = || {
        tracing::error!("Unable to parse unverified token");

        GatewayError::Unauthorized(
            "Unable to parse unverified token".to_string(),
        )
    };

    let segments = split_jws(token).map_err(|_| unparsable())?;
    let claims = decode_segment(segments.payload).map_err(|_| unparsable())?;

    claims
        .get("iss")
        .and_then(Value::as_str)
        .map(str::to_lowercase)
        .ok_or(GatewayError::Unauthorized(
            "Could not check issuer.".to_string(),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use serde_json::json;

    fn token(header: Value, claims: Value) -> String {
        format!(
            "{}.{}.c2ln",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        )
    }

    #[test]
    fn reads_the_issuer_whatever_the_header_algorithm() {
        for algorithm in ["RS256", "HS512", "EdDSA", "ML-DSA-65", "FUTURE"] {
            let token = token(
                json!({"alg": algorithm, "kid": "1"}),
                json!({"iss": "https://IdP.Example.com/"}),
            );

            assert_eq!(
                read_claimed_issuer(&token).unwrap(),
                "https://idp.example.com/",
                "{algorithm}"
            );
        }
    }

    #[test]
    fn refuses_a_token_without_a_readable_issuer() {
        let no_issuer = token(json!({"alg": "RS256"}), json!({"sub": "u"}));
        let numeric = token(json!({"alg": "RS256"}), json!({"iss": 7}));

        for token in ["", "a.b", "***.***.***", &no_issuer, &numeric] {
            assert!(read_claimed_issuer(token).is_err(), "{token:?}");
        }
    }
}
