use crate::{DisabledLocationResolver, MaxMindLocationResolver};

use myc_core::{
    domain::entities::LoginLocationResolving, models::LoginTrackingConfig,
};
use mycelium_base::utils::errors::MappedErrors;
use std::sync::Arc;

/// The location resolver for `[core.loginTracking]`
///
/// Fails when `geoIp.databasePath` is set but the file cannot be opened, so a
/// misconfigured path stops the boot instead of silently dropping locations.
pub fn build_location_resolver(
    config: &LoginTrackingConfig,
) -> Result<Arc<dyn LoginLocationResolving>, MappedErrors> {
    let Some(geo_ip) = &config.geo_ip else {
        return Ok(Arc::new(DisabledLocationResolver));
    };

    Ok(Arc::new(MaxMindLocationResolver::open(
        &geo_ip.database_path,
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maxmind_location_resolver::tests::test_database_path;

    use myc_core::models::LoginTrackingGeoIpConfig;
    use std::path::PathBuf;

    fn config_with_database(database_path: PathBuf) -> LoginTrackingConfig {
        LoginTrackingConfig {
            geo_ip: Some(LoginTrackingGeoIpConfig {
                database_path,
                alert_on_country_change: true,
            }),
            ..LoginTrackingConfig::default()
        }
    }

    #[test]
    fn absent_geo_ip_builds_the_disabled_resolver() {
        let resolver =
            build_location_resolver(&LoginTrackingConfig::default()).unwrap();

        assert!(resolver.resolve("81.2.69.142".parse().unwrap()).is_none());
    }

    #[test]
    fn configured_database_builds_the_maxmind_resolver() {
        let config = config_with_database(test_database_path());

        let resolver = build_location_resolver(&config).unwrap();

        assert!(resolver.resolve("81.2.69.142".parse().unwrap()).is_some());
    }

    #[test]
    fn unreadable_database_fails_the_build() {
        let config = config_with_database("/nonexistent/db.mmdb".into());

        assert!(build_location_resolver(&config).is_err());
    }
}
