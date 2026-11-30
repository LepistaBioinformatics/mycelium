use crate::is_public_ip::is_public_ip;

use maxminddb::{geoip2, Reader};
use myc_core::domain::{
    dtos::login_tracking::LoginLocation, entities::LoginLocationResolving,
};
use mycelium_base::utils::errors::{creation_err, MappedErrors};
use std::{net::IpAddr, path::Path};
use tracing::warn;

/// Resolve login locations from a MaxMind City or Country `.mmdb` file
///
/// The whole file is read into memory once, at construction.
pub struct MaxMindLocationResolver {
    reader: Reader<Vec<u8>>,
}

impl MaxMindLocationResolver {
    pub fn open(database_path: &Path) -> Result<Self, MappedErrors> {
        let reader = Reader::open_readfile(database_path).map_err(|error| {
            creation_err(format!(
                "Failed to open the GeoIP database {}: {error}",
                database_path.display()
            ))
        })?;

        Ok(Self { reader })
    }

    fn lookup(&self, ip: IpAddr) -> Option<LoginLocation> {
        let record = self
            .reader
            .lookup(ip)
            .and_then(|result| result.decode::<geoip2::City>())
            .inspect_err(|error| warn!("GeoIP lookup failed: {error}"))
            .ok()??;

        Some(LoginLocation {
            country_code: record.country.iso_code?.to_owned(),
            city: record.city.names.english.map(str::to_owned),
        })
    }
}

impl LoginLocationResolving for MaxMindLocationResolver {
    fn resolve(&self, ip: IpAddr) -> Option<LoginLocation> {
        let ip = ip.to_canonical();

        if !is_public_ip(ip) {
            return None;
        }

        self.lookup(ip)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use std::path::PathBuf;

    /// MaxMind's synthetic test database (test-data/NOTICE)
    pub(crate) fn test_database_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("test-data")
            .join("GeoIP2-City-Test.mmdb")
    }

    fn resolver() -> MaxMindLocationResolver {
        MaxMindLocationResolver::open(&test_database_path()).unwrap()
    }

    #[test]
    fn known_test_ip_resolves_to_country_and_city() {
        let location = resolver().resolve("81.2.69.142".parse().unwrap());

        assert_eq!(
            location,
            Some(LoginLocation {
                country_code: "GB".into(),
                city: Some("London".into()),
            })
        );
    }

    #[test]
    fn ipv4_mapped_address_resolves_like_ipv4() {
        let location =
            resolver().resolve("::ffff:81.2.69.142".parse().unwrap());

        assert_eq!(location.unwrap().country_code, "GB");
    }

    #[test]
    fn private_and_unknown_ips_have_no_location() {
        let resolver = resolver();

        for text in ["10.0.0.1", "127.0.0.1", "::1", "8.8.8.8"] {
            assert!(resolver.resolve(text.parse().unwrap()).is_none());
        }
    }

    #[test]
    fn missing_file_is_an_error() {
        let result =
            MaxMindLocationResolver::open(Path::new("/nonexistent/db.mmdb"));

        assert!(result.is_err());
    }
}
