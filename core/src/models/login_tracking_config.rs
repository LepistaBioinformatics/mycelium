use super::LoginTrackingGeoIpConfig;

use serde::{Deserialize, Serialize};

/// `[core.loginTracking]` — login history and new-device alerts
///
/// ```toml
/// [core.loginTracking]
/// notifyNewDevice = true
/// deviceCookieLifetimeDays = 400
/// eventRetentionDays = 180
/// newDeviceAlertDedupMinutes = 60
///
/// # [core.loginTracking.geoIp]      # optional, off when absent
/// # databasePath = "/data/GeoLite2-City.mmdb"
/// # alertOnCountryChange = true
/// ```
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", try_from = "LoginTrackingConfigRaw")]
pub struct LoginTrackingConfig {
    /// Email the user when a login comes from a new device
    pub notify_new_device: bool,

    /// Max-Age of the device cookie; devices unseen for longer are purged
    pub device_cookie_lifetime_days: u32,

    /// How long login events are kept
    pub event_retention_days: u32,

    /// An alert already sent for the same fingerprint and IP within this
    /// window suppresses another one
    pub new_device_alert_dedup_minutes: u32,

    /// GeoIP enrichment; `None` disables it
    pub geo_ip: Option<LoginTrackingGeoIpConfig>,
}

/// Raw config, validated into `LoginTrackingConfig`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LoginTrackingConfigRaw {
    #[serde(default = "default_notify_new_device")]
    notify_new_device: bool,
    #[serde(default = "default_device_cookie_lifetime_days")]
    device_cookie_lifetime_days: u32,
    #[serde(default = "default_event_retention_days")]
    event_retention_days: u32,
    #[serde(default = "default_new_device_alert_dedup_minutes")]
    new_device_alert_dedup_minutes: u32,
    #[serde(default)]
    geo_ip: Option<LoginTrackingGeoIpConfig>,
}

fn default_notify_new_device() -> bool {
    true
}

fn default_device_cookie_lifetime_days() -> u32 {
    400
}

fn default_event_retention_days() -> u32 {
    180
}

fn default_new_device_alert_dedup_minutes() -> u32 {
    60
}

impl Default for LoginTrackingConfig {
    fn default() -> Self {
        Self {
            notify_new_device: default_notify_new_device(),
            device_cookie_lifetime_days: default_device_cookie_lifetime_days(),
            event_retention_days: default_event_retention_days(),
            new_device_alert_dedup_minutes:
                default_new_device_alert_dedup_minutes(),
            geo_ip: None,
        }
    }
}

impl TryFrom<LoginTrackingConfigRaw> for LoginTrackingConfig {
    type Error = String;

    fn try_from(config: LoginTrackingConfigRaw) -> Result<Self, Self::Error> {
        if config.device_cookie_lifetime_days == 0 {
            return Err("loginTracking.deviceCookieLifetimeDays must be \
                        greater than zero"
                .into());
        }

        if config.event_retention_days == 0 {
            return Err(
                "loginTracking.eventRetentionDays must be greater than zero"
                    .into(),
            );
        }

        Ok(Self {
            notify_new_device: config.notify_new_device,
            device_cookie_lifetime_days: config.device_cookie_lifetime_days,
            event_retention_days: config.event_retention_days,
            new_device_alert_dedup_minutes: config
                .new_device_alert_dedup_minutes,
            geo_ip: config.geo_ip,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Wrapper {
        #[serde(default)]
        login_tracking: LoginTrackingConfig,
    }

    #[test]
    fn defaults_apply_when_block_absent() {
        let wrapper: Wrapper = toml::from_str("").unwrap();
        let config = wrapper.login_tracking;

        assert_eq!(config, LoginTrackingConfig::default());
        assert!(config.notify_new_device);
        assert_eq!(config.device_cookie_lifetime_days, 400);
        assert_eq!(config.event_retention_days, 180);
        assert_eq!(config.new_device_alert_dedup_minutes, 60);
        assert!(config.geo_ip.is_none());
    }

    #[test]
    fn geo_ip_is_disabled_when_absent() {
        let config: LoginTrackingConfig =
            toml::from_str("notifyNewDevice = false").unwrap();

        assert!(!config.notify_new_device);
        assert!(config.geo_ip.is_none());
    }

    #[test]
    fn parses_explicit_values() {
        let config: LoginTrackingConfig = toml::from_str(
            r#"
            notifyNewDevice = false
            deviceCookieLifetimeDays = 30
            eventRetentionDays = 7
            newDeviceAlertDedupMinutes = 5

            [geoIp]
            databasePath = "/data/GeoLite2-Country.mmdb"
            alertOnCountryChange = false
            "#,
        )
        .unwrap();

        assert_eq!(config.device_cookie_lifetime_days, 30);
        assert_eq!(config.event_retention_days, 7);
        assert_eq!(config.new_device_alert_dedup_minutes, 5);
        assert_eq!(
            config.geo_ip,
            Some(LoginTrackingGeoIpConfig {
                database_path: PathBuf::from("/data/GeoLite2-Country.mmdb"),
                alert_on_country_change: false,
            })
        );
    }

    #[test]
    fn rejects_zero_retention() {
        let result =
            toml::from_str::<LoginTrackingConfig>("eventRetentionDays = 0");

        assert!(result.is_err());
    }

    #[test]
    fn rejects_zero_cookie_lifetime() {
        let result = toml::from_str::<LoginTrackingConfig>(
            "deviceCookieLifetimeDays = 0",
        );

        assert!(result.is_err());
    }

    #[test]
    fn rejects_unknown_key() {
        let result = toml::from_str::<LoginTrackingConfig>("unknownKey = 1");

        assert!(result.is_err());
    }

    #[test]
    fn rejects_geo_ip_without_database_path() {
        let result = toml::from_str::<LoginTrackingConfig>(
            "[geoIp]\nalertOnCountryChange = true",
        );

        assert!(result.is_err());
    }
}
