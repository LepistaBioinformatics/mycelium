use super::{
    external_providers_config::ExternalProviderConfig,
    internal_auth_config::InternalOauthConfig,
};

use myc_config::{load_config_from_file, optional_config::OptionalConfig};
use myc_core::models::{HostedLoginConfig, TotpPolicyConfig};
use mycelium_base::utils::errors::{creation_err, MappedErrors};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthConfig {
    #[serde(default)]
    pub internal: OptionalConfig<InternalOauthConfig>,
    #[serde(default)]
    pub external: OptionalConfig<Vec<ExternalProviderConfig>>,

    /// Clients allowed to use the gateway-hosted email login pages.
    #[serde(default)]
    pub hosted_login: OptionalConfig<HostedLoginConfig>,

    /// Account types that must use TOTP to log in (`[auth.totp]`).
    #[serde(default)]
    pub totp: TotpPolicyConfig,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TmpConfig {
    auth: AuthConfig,
}

impl AuthConfig {
    pub fn from_default_config_file(
        file: PathBuf,
    ) -> Result<Self, MappedErrors> {
        if !file.exists() {
            return creation_err(format!(
                "Could not find config file: {}",
                file.to_str().unwrap()
            ))
            .as_error();
        }

        match load_config_from_file::<TmpConfig>(file) {
            Ok(config) => Ok(config.auth),
            Err(err) => Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myc_core::domain::dtos::account_type::AccountType;

    #[test]
    fn auth_config_totp_defaults_to_empty_policy() {
        let config: AuthConfig = toml::from_str("").unwrap();

        assert!(config.totp.is_empty());
    }

    #[test]
    fn auth_config_reads_totp_required_for() {
        let config: AuthConfig =
            toml::from_str("[totp]\nrequiredFor = [\"manager\"]").unwrap();

        assert!(config.totp.covers(&AccountType::Staff));
        assert!(config.totp.covers(&AccountType::Manager));
    }

    #[test]
    fn auth_config_rejects_unknown_totp_account_type() {
        let parsed =
            toml::from_str::<AuthConfig>("[totp]\nrequiredFor = [\"user\"]");

        assert!(parsed.is_err());
    }
}
