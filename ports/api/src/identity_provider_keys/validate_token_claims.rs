use crate::dtos::{Audience, GenericAccessTokenClaims};

/// Clock skew tolerated on `exp` and `nbf`, in seconds
const CLOCK_SKEW_TOLERANCE_SECS: u64 = 60;

/// Why the claims of a correctly signed token are refused
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenClaimsRejection {
    MissingExpiration,
    Expired,
    NotYetValid,
    WrongAudience,
}

/// Check the time window and the audience of a verified token
///
/// One path for every signature algorithm. `exp` is mandatory; `exp` and
/// `nbf` tolerate 60 seconds of clock skew; the audience must contain the
/// one configured for the provider. The clock is an input.
///
pub(crate) fn validate_token_claims(
    claims: &GenericAccessTokenClaims,
    expected_audience: &str,
    now: u64,
) -> Result<(), TokenClaimsRejection> {
    let expiration = claims
        .expiration
        .ok_or(TokenClaimsRejection::MissingExpiration)?;

    if expiration.saturating_add(CLOCK_SKEW_TOLERANCE_SECS) < now {
        return Err(TokenClaimsRejection::Expired);
    }
    if claims.not_before.is_some_and(|not_before| {
        not_before > now.saturating_add(CLOCK_SKEW_TOLERANCE_SECS)
    }) {
        return Err(TokenClaimsRejection::NotYetValid);
    }

    let addressed = match &claims.audience {
        Audience::Single(audience) => audience == expected_audience,
        Audience::Multiple(audiences) => {
            audiences.iter().any(|one| one == expected_audience)
        }
    };
    if !addressed {
        return Err(TokenClaimsRejection::WrongAudience);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const NOW: u64 = 1_800_000_000;

    fn claims(overrides: Value) -> GenericAccessTokenClaims {
        let mut claims = json!({
            "sub": "user",
            "aud": "client-id",
            "iat": NOW,
            "exp": NOW + 300,
        });
        for (name, value) in overrides.as_object().unwrap() {
            claims[name] = value.clone();
        }
        if overrides.get("exp") == Some(&Value::Null) {
            claims.as_object_mut().unwrap().remove("exp");
        }

        serde_json::from_value(claims).unwrap()
    }

    fn validate(overrides: Value) -> Result<(), TokenClaimsRejection> {
        validate_token_claims(&claims(overrides), "client-id", NOW)
    }

    #[test]
    fn accepts_a_current_token_for_this_audience() {
        assert_eq!(validate(json!({})), Ok(()));
        assert_eq!(validate(json!({"aud": ["other", "client-id"]})), Ok(()));
        assert_eq!(validate(json!({"nbf": NOW - 10})), Ok(()));
    }

    #[test]
    fn expiration_is_mandatory_and_tolerates_one_minute() {
        assert_eq!(
            validate(json!({"exp": null})),
            Err(TokenClaimsRejection::MissingExpiration)
        );
        assert_eq!(validate(json!({"exp": NOW - 60})), Ok(()));
        assert_eq!(
            validate(json!({"exp": NOW - 61})),
            Err(TokenClaimsRejection::Expired)
        );
    }

    #[test]
    fn not_before_tolerates_one_minute() {
        assert_eq!(validate(json!({"nbf": NOW + 60})), Ok(()));
        assert_eq!(
            validate(json!({"nbf": NOW + 61})),
            Err(TokenClaimsRejection::NotYetValid)
        );
    }

    #[test]
    fn refuses_a_token_for_another_audience() {
        for audience in [json!("other"), json!(["a", "b"]), json!([])] {
            assert_eq!(
                validate(json!({"aud": audience})),
                Err(TokenClaimsRejection::WrongAudience)
            );
        }
    }
}
