use super::{
    account_life_cycle_config::AccountLifeCycle, LoginTrackingConfig,
    ServiceNotificationsConfig, WebhookConfig,
};

use myc_config::load_config_from_file;
use mycelium_base::utils::errors::{creation_err, MappedErrors};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreConfig {
    pub account_life_cycle: AccountLifeCycle,
    pub webhook: WebhookConfig,
    #[serde(default)]
    pub service_notifications: ServiceNotificationsConfig,
    #[serde(default)]
    pub login_tracking: LoginTrackingConfig,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TmpConfig {
    core: CoreConfig,
}

impl CoreConfig {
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
            Ok(config) => {
                config.core.account_life_cycle.validate_hmac_config()?;
                Ok(config.core)
            }
            Err(err) => Err(err),
        }
    }
}
