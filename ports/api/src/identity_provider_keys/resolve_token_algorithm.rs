use super::ProviderKey;

use myc_http_tools::models::TokenSignatureAlgorithm;

/// Why a token may not be verified, decided before any cryptography runs
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TokenAlgorithmRejection {
    /// The header names `none`, a symmetric algorithm or an unknown one
    NotAccepted(String),
    /// The header names an algorithm the selected key cannot verify
    DoesNotFitKey,
    /// The operator restricted this provider to other algorithms
    NotAllowedForProvider,
}

/// The algorithm a token is verified with
///
/// The token's header is only a claim. The key selected from the
/// provider's own key set decides: the algorithm must be one of the
/// accepted asymmetric ones, fit that key (family, curve or parameter set,
/// and the key's `alg` when it declares one) and, when the operator pinned
/// the provider, be in the pinned list. A token can therefore never choose
/// how it is verified, only fail to match.
///
pub(crate) fn resolve_token_algorithm(
    header_algorithm: &str,
    key: &ProviderKey,
    allowed_for_provider: Option<&[TokenSignatureAlgorithm]>,
) -> Result<TokenSignatureAlgorithm, TokenAlgorithmRejection> {
    let algorithm: TokenSignatureAlgorithm =
        header_algorithm.parse().map_err(|_| {
            TokenAlgorithmRejection::NotAccepted(header_algorithm.to_string())
        })?;

    if !key.admits(algorithm) {
        return Err(TokenAlgorithmRejection::DoesNotFitKey);
    }
    if allowed_for_provider.is_some_and(|allowed| !allowed.contains(&algorithm))
    {
        return Err(TokenAlgorithmRejection::NotAllowedForProvider);
    }

    Ok(algorithm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_provider_keys::provider_token_test_doubles::TestProviderKey;
    use myc_http_tools::models::SignatureKeyFamily;
    use TokenSignatureAlgorithm::*;

    fn keys() -> Vec<ProviderKey> {
        [
            TestProviderKey::rsa("r"),
            TestProviderKey::ec_p256("e"),
            TestProviderKey::ed25519("o"),
            TestProviderKey::ml_dsa_65("a"),
        ]
        .iter()
        .map(|key| ProviderKey::from_jwk(&key.jwk).unwrap())
        .collect()
    }

    /// Every (algorithm, key) pair: accepted only inside the key's family,
    /// and for the exact curve or parameter set
    #[test]
    fn no_algorithm_is_accepted_outside_its_key_family() {
        for key in keys() {
            for algorithm in TokenSignatureAlgorithm::ALL {
                let resolved =
                    resolve_token_algorithm(algorithm.jose_name(), &key, None);
                let fits = algorithm.key_family() == key.family()
                    && algorithm != Es384;

                assert_eq!(
                    resolved,
                    match fits {
                        true => Ok(algorithm),
                        false => Err(TokenAlgorithmRejection::DoesNotFitKey),
                    },
                    "{algorithm} with {:?}",
                    key.family()
                );
            }
        }
    }

    #[test]
    fn the_matrix_covers_every_family() {
        let families: Vec<SignatureKeyFamily> =
            keys().iter().map(ProviderKey::family).collect();

        for algorithm in [Rs256, Es256, EdDsa, MlDsa65] {
            assert!(families.contains(&algorithm.key_family()));
        }
    }

    #[test]
    fn symmetric_absent_and_unknown_algorithms_never_resolve() {
        for key in keys() {
            for name in ["none", "None", "HS256", "HS384", "HS512", "", "XX"] {
                assert_eq!(
                    resolve_token_algorithm(name, &key, None),
                    Err(TokenAlgorithmRejection::NotAccepted(name.to_string()))
                );
            }
        }
    }

    #[test]
    fn a_pinned_provider_accepts_only_its_list() {
        let rsa = &keys()[0];
        let pinned = [MlDsa65, Rs384];

        assert_eq!(
            resolve_token_algorithm("RS384", rsa, Some(&pinned)),
            Ok(Rs384)
        );
        assert_eq!(
            resolve_token_algorithm("RS256", rsa, Some(&pinned)),
            Err(TokenAlgorithmRejection::NotAllowedForProvider)
        );
        assert_eq!(
            resolve_token_algorithm("RS256", rsa, Some(&[])),
            Err(TokenAlgorithmRejection::NotAllowedForProvider)
        );
    }

    #[test]
    fn a_pin_never_widens_what_the_key_admits() {
        let rsa = &keys()[0];

        assert_eq!(
            resolve_token_algorithm("ML-DSA-65", rsa, Some(&[MlDsa65])),
            Err(TokenAlgorithmRejection::DoesNotFitKey)
        );
    }
}
