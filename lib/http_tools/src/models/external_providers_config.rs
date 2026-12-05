use super::TokenSignatureAlgorithm;

use myc_config::secret_resolver::SecretResolver;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalProviderConfig {
    /// The issuer of the token
    ///
    /// This is the issuer of the token that will be used to validate the token.
    ///
    /// Example:
    ///  - Google: https://accounts.google.com
    ///  - Microsoft: https://login.microsoftonline.com/{tenant_id}/v2.0
    ///  - Auth0: https://your-tenant.auth0.com/
    ///
    pub issuer: SecretResolver<String>,
    /// The jwks uri of the token
    ///
    /// This is the jwks uri of the token that will be used to validate the
    /// token.
    ///
    /// Example:
    ///  - Google: https://www.googleapis.com/oauth2/v1/certs
    ///  - Microsoft: https://login.microsoftonline.com/{tenant_id}/discovery/v2.0/keys
    ///  - Auth0: https://{your-auth0-domain}/.well-known/jwks.json
    ///
    pub jwks_uri: SecretResolver<String>,
    /// The audience of the token
    ///
    /// This is the audience of the token that will be used to validate the
    /// token.
    ///
    /// Example:
    ///  - Google: YOUR_CLIENT_ID
    ///  - Microsoft: YOUR_CLIENT_ID
    ///  - Auth0: YOUR_CLIENT_ID
    ///
    pub audience: SecretResolver<String>,
    /// The discovery url of the token
    ///
    /// This is the discovery url of the token that will be used to validate the
    /// token.
    ///
    /// Example:
    ///  - Google: https://accounts.google.com/.well-known/openid-configuration
    ///  - Microsoft: https://login.microsoftonline.com/{tenant_id}/v2.0/.well-known/openid-configuration
    ///  - Auth0: https://{your-auth0-domain}/.well-known/openid-configuration
    ///
    pub discovery_url: Option<SecretResolver<String>>,
    /// The user info url of the token
    ///
    /// This is the user info url of the token that will be used to validate the
    /// token.
    ///
    /// Example:
    ///  - Google: https://www.googleapis.com/oauth2/v3/userinfo
    ///  - Microsoft: https://graph.microsoft.com/oidc/userinfo
    ///  - Auth0: https://{your-auth0-domain}.auth0.com/userinfo
    ///
    pub user_info_url: Option<SecretResolver<String>>,
    /// The signature algorithms accepted on this provider's tokens
    ///
    /// Optional. When omitted, any accepted asymmetric algorithm that fits
    /// the provider's published key verifies, so a provider that rotates to
    /// a new algorithm keeps working with no change here. Set it to restrict
    /// the provider to an explicit list (JOSE names), for example to require
    /// post-quantum signatures once the provider issues them.
    ///
    /// `none` and the symmetric `HS*` algorithms are not valid values: a
    /// configuration naming them does not load.
    ///
    /// Example:
    ///  - `["RS256"]`
    ///  - `["ML-DSA-65"]`
    ///
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_algorithms: Option<Vec<TokenSignatureAlgorithm>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider(allowed_algorithms: serde_json::Value) -> serde_json::Value {
        let mut provider = json!({
            "issuer": "https://idp.example.com",
            "jwksUri": "https://idp.example.com/jwks.json",
            "audience": "client-id",
        });
        if !allowed_algorithms.is_null() {
            provider["allowedAlgorithms"] = allowed_algorithms;
        }
        provider
    }

    fn load(
        allowed_algorithms: serde_json::Value,
    ) -> Result<ExternalProviderConfig, serde_json::Error> {
        serde_json::from_value(provider(allowed_algorithms))
    }

    #[test]
    fn the_algorithm_list_is_optional() {
        assert_eq!(load(json!(null)).unwrap().allowed_algorithms, None);
    }

    #[test]
    fn reads_an_explicit_algorithm_list() {
        let config = load(json!(["RS256", "ML-DSA-65"])).unwrap();

        assert_eq!(
            config.allowed_algorithms,
            Some(vec![
                TokenSignatureAlgorithm::Rs256,
                TokenSignatureAlgorithm::MlDsa65
            ])
        );
    }

    #[test]
    fn a_symmetric_absent_or_unknown_algorithm_does_not_load() {
        for name in ["HS256", "HS512", "none", "RS257", ""] {
            let error = load(json!(["RS256", name])).unwrap_err().to_string();

            assert!(error.contains("is not accepted"), "{error}");
            assert!(error.contains(&format!("{name:?}")), "{error}");
        }
    }
}
