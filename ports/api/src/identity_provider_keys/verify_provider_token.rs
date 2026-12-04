use super::{
    resolve_token_algorithm, validate_token_claims, verify_token_signature,
    ProviderKeySet, TokenAlgorithmRejection, TokenClaimsRejection,
};
use crate::dtos::GenericAccessTokenClaims;

use myc_http_tools::{
    functions::{decode_segment, header_kid, split_jws, MalformedJws},
    models::TokenSignatureAlgorithm,
};
use serde_json::Value;

/// A token whose signature and claims were checked against its provider
#[derive(Clone, Debug)]
pub(crate) struct VerifiedProviderToken {
    pub(crate) claims: GenericAccessTokenClaims,
    pub(crate) algorithm: TokenSignatureAlgorithm,
}

/// Why an external provider's token is refused
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProviderTokenRejection {
    Malformed,
    /// The provider's key set has no such key; it may have rotated, so the
    /// caller may fetch the key set once more before refusing
    UnknownKid,
    Algorithm(TokenAlgorithmRejection),
    BadSignature,
    Claims(TokenClaimsRejection),
}

impl ProviderTokenRejection {
    /// A short reason safe to return to the caller: it never contains any
    /// part of the token
    pub(crate) fn reason(&self) -> &'static str {
        match self {
            Self::Malformed => "malformed token",
            Self::UnknownKid => "unknown signing key",
            Self::Algorithm(TokenAlgorithmRejection::NotAccepted(_)) => {
                "signature algorithm not accepted"
            }
            Self::Algorithm(TokenAlgorithmRejection::DoesNotFitKey) => {
                "signature algorithm does not fit the signing key"
            }
            Self::Algorithm(TokenAlgorithmRejection::NotAllowedForProvider) => {
                "signature algorithm not allowed for this provider"
            }
            Self::BadSignature => "invalid signature",
            Self::Claims(TokenClaimsRejection::MissingExpiration) => {
                "token has no expiration"
            }
            Self::Claims(TokenClaimsRejection::Expired) => "token expired",
            Self::Claims(TokenClaimsRejection::NotYetValid) => {
                "token not yet valid"
            }
            Self::Claims(TokenClaimsRejection::WrongAudience) => {
                "invalid audience"
            }
        }
    }
}

impl From<MalformedJws> for ProviderTokenRejection {
    fn from(_: MalformedJws) -> Self {
        Self::Malformed
    }
}

/// Verify a bearer token against the key set of its (already identified)
/// provider
///
/// The header contributes two untrusted hints, `kid` and `alg`. `kid`
/// selects a key of the provider; that key decides which algorithm may
/// verify (see `resolve_token_algorithm`). The payload is decoded only
/// after the signature holds. No I/O: key set, pin, audience and clock are
/// inputs.
///
pub(crate) fn verify_provider_token(
    token: &str,
    key_set: &ProviderKeySet,
    allowed_algorithms: Option<&[TokenSignatureAlgorithm]>,
    expected_audience: &str,
    now: u64,
) -> Result<VerifiedProviderToken, ProviderTokenRejection> {
    let segments = split_jws(token)?;
    let header = decode_segment(segments.header)?;
    let header_algorithm = header
        .get("alg")
        .and_then(Value::as_str)
        .ok_or(ProviderTokenRejection::Malformed)?;

    let key = key_set
        .key_for(&header_kid(&header)?)
        .ok_or(ProviderTokenRejection::UnknownKid)?;
    let algorithm =
        resolve_token_algorithm(header_algorithm, key, allowed_algorithms)
            .map_err(ProviderTokenRejection::Algorithm)?;

    let signing_input = segments.signing_input();
    if !verify_token_signature(
        algorithm,
        key,
        &signing_input,
        segments.signature,
    ) {
        return Err(ProviderTokenRejection::BadSignature);
    }

    let claims: GenericAccessTokenClaims =
        serde_json::from_value(decode_segment(segments.payload)?)
            .map_err(|_| ProviderTokenRejection::Malformed)?;
    validate_token_claims(&claims, expected_audience, now)
        .map_err(ProviderTokenRejection::Claims)?;

    Ok(VerifiedProviderToken { claims, algorithm })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_provider_keys::provider_token_test_doubles::TestProviderKey;
    use serde_json::json;
    use TokenSignatureAlgorithm::*;

    const NOW: u64 = 1_800_000_000;
    const AUDIENCE: &str = "client-id";

    fn claims() -> Value {
        json!({
            "iss": "https://idp.example.com",
            "sub": "user",
            "aud": AUDIENCE,
            "iat": NOW,
            "exp": NOW + 300,
            "email": "user@example.com",
        })
    }

    struct Provider {
        rsa: TestProviderKey,
        ec: TestProviderKey,
        okp: TestProviderKey,
        akp: TestProviderKey,
        key_set: ProviderKeySet,
    }

    /// A provider in the middle of a migration: one key of every family,
    /// next to entries the gateway cannot use
    fn provider() -> Provider {
        let rsa = TestProviderKey::rsa("rsa");
        let ec = TestProviderKey::ec_p256("ec");
        let okp = TestProviderKey::ed25519("okp");
        let akp = TestProviderKey::ml_dsa_65("akp");
        let document = json!({ "keys": [
            rsa.jwk, ec.jwk, okp.jwk, akp.jwk,
            {"kty": "oct", "kid": "sym", "k": "AAAA"},
            "garbage",
        ]});
        let key_set =
            ProviderKeySet::from_document(document.to_string().as_bytes())
                .unwrap();

        Provider {
            rsa,
            ec,
            okp,
            akp,
            key_set,
        }
    }

    fn verify(
        provider: &Provider,
        token: &str,
    ) -> Result<VerifiedProviderToken, ProviderTokenRejection> {
        verify_provider_token(token, &provider.key_set, None, AUDIENCE, NOW)
    }

    #[test]
    fn a_token_of_every_family_authenticates_with_no_configuration() {
        let provider = provider();
        let cases = [
            (&provider.rsa, Rs256),
            (&provider.ec, Es256),
            (&provider.okp, EdDsa),
            (&provider.akp, MlDsa65),
        ];

        for (key, algorithm) in cases {
            let verified = verify(&provider, &key.token(&claims())).unwrap();

            assert_eq!(verified.algorithm, algorithm);
            assert_eq!(
                verified.claims.email.as_deref(),
                Some("user@example.com")
            );
        }
    }

    /// The header may name any algorithm: only the one that fits the key
    /// selected by `kid` is ever run, so no header changes which key
    /// family verifies a token
    #[test]
    fn the_header_cannot_choose_another_key_family() {
        let provider = provider();
        let keys = [&provider.rsa, &provider.ec, &provider.okp, &provider.akp];

        for key in keys {
            for algorithm in TokenSignatureAlgorithm::ALL {
                let name = algorithm.jose_name();
                if name == key.algorithm() {
                    continue;
                }
                let outcome =
                    verify(&provider, &key.token_claiming(name, &claims()));

                assert!(
                    matches!(
                        outcome,
                        Err(ProviderTokenRejection::Algorithm(
                            TokenAlgorithmRejection::DoesNotFitKey
                        )) | Err(ProviderTokenRejection::BadSignature)
                    ),
                    "{name} with a {} key: {outcome:?}",
                    key.algorithm()
                );
            }
        }
    }

    #[test]
    fn none_and_symmetric_algorithms_are_refused_before_verification() {
        let provider = provider();

        for name in ["none", "HS256", "HS384", "HS512"] {
            let token = provider.rsa.token_claiming(name, &claims());

            assert_eq!(
                verify(&provider, &token).unwrap_err(),
                ProviderTokenRejection::Algorithm(
                    TokenAlgorithmRejection::NotAccepted(name.to_string())
                )
            );
        }
    }

    #[test]
    fn a_token_without_a_valid_signature_is_refused() {
        let provider = provider();
        let token = provider.rsa.token(&claims());
        let (input, _) = token.rsplit_once('.').unwrap();

        assert_eq!(
            verify(&provider, &format!("{input}.")).unwrap_err(),
            ProviderTokenRejection::Malformed
        );
        assert_eq!(
            verify(&provider, &format!("{input}.AAAA")).unwrap_err(),
            ProviderTokenRejection::BadSignature
        );
    }

    #[test]
    fn a_pinned_provider_refuses_a_valid_token_of_another_algorithm() {
        let provider = provider();
        let pinned = [MlDsa65];
        let verify = |key: &TestProviderKey| {
            verify_provider_token(
                &key.token(&claims()),
                &provider.key_set,
                Some(&pinned),
                AUDIENCE,
                NOW,
            )
        };

        assert_eq!(verify(&provider.akp).unwrap().algorithm, MlDsa65);
        assert_eq!(
            verify(&provider.rsa).unwrap_err(),
            ProviderTokenRejection::Algorithm(
                TokenAlgorithmRejection::NotAllowedForProvider
            )
        );
    }

    #[test]
    fn an_unknown_or_unusable_kid_is_reported_as_unknown() {
        let provider = provider();
        let stranger = TestProviderKey::rsa("rotated");
        let symmetric = provider.rsa.token_with_header(
            &json!({"alg": "RS256", "kid": "sym"}),
            &claims(),
        );

        for token in [stranger.token(&claims()), symmetric] {
            assert_eq!(
                verify(&provider, &token).unwrap_err(),
                ProviderTokenRejection::UnknownKid
            );
        }
    }

    #[test]
    fn a_key_of_another_provider_with_the_same_kid_fails_the_signature() {
        let provider = provider();
        let impostor = TestProviderKey::rsa("rsa");

        assert_eq!(
            verify(&provider, &impostor.token(&claims())).unwrap_err(),
            ProviderTokenRejection::BadSignature
        );
    }

    #[test]
    fn claims_are_checked_after_the_signature() {
        let provider = provider();
        let mut expired = claims();
        expired["exp"] = json!(NOW - 3600);
        let mut elsewhere = claims();
        elsewhere["aud"] = json!("another-client");

        assert_eq!(
            verify(&provider, &provider.akp.token(&expired)).unwrap_err(),
            ProviderTokenRejection::Claims(TokenClaimsRejection::Expired)
        );
        assert_eq!(
            verify(&provider, &provider.akp.token(&elsewhere)).unwrap_err(),
            ProviderTokenRejection::Claims(TokenClaimsRejection::WrongAudience)
        );
    }

    #[test]
    fn malformed_tokens_are_refused() {
        let provider = provider();
        let no_kid = provider
            .rsa
            .token_with_header(&json!({"alg": "RS256"}), &claims());
        let no_alg = provider
            .rsa
            .token_with_header(&json!({"kid": "rsa"}), &claims());

        for token in ["", "a.b", "a.b.c.d", "***.***.***", &no_kid, &no_alg] {
            assert_eq!(
                verify(&provider, token).unwrap_err(),
                ProviderTokenRejection::Malformed,
                "{token:?}"
            );
        }
    }
}
