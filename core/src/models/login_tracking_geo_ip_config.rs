use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// `[core.loginTracking.geoIp]` — optional GeoIP enrichment of logins
///
/// ```toml
/// [core.loginTracking.geoIp]
/// databasePath = "/data/GeoLite2-City.mmdb"
/// alertOnCountryChange = true
/// ```
///
/// Absent means no lookup at all. The operator supplies and licenses the
/// MaxMind-format database; a missing or unreadable file fails the boot.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LoginTrackingGeoIpConfig {
    /// MaxMind-format `.mmdb` file (GeoLite2-Country or GeoLite2-City)
    pub database_path: PathBuf,

    /// A known device logging in from a new country counts as a new device
    #[serde(default = "default_alert_on_country_change")]
    pub alert_on_country_change: bool,
}

fn default_alert_on_country_change() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_on_country_change_defaults_to_true() {
        let config: LoginTrackingGeoIpConfig =
            toml::from_str(r#"databasePath = "/data/GeoLite2-City.mmdb""#)
                .unwrap();

        assert_eq!(
            config.database_path,
            PathBuf::from("/data/GeoLite2-City.mmdb")
        );
        assert!(config.alert_on_country_change);
    }

    #[test]
    fn database_path_is_required() {
        let result = toml::from_str::<LoginTrackingGeoIpConfig>(
            "alertOnCountryChange = false",
        );

        assert!(result.is_err());
    }

    #[test]
    fn rejects_unknown_key() {
        let result = toml::from_str::<LoginTrackingGeoIpConfig>(
            "databasePath = \"a.mmdb\"\ncity = true",
        );

        assert!(result.is_err());
    }
}
