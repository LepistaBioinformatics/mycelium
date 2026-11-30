//! Resolve the location of a login IP from an optional MaxMind GeoIP database
//!
//! Implements the core `LoginLocationResolving` port for the new-device login
//! alert. `[core.loginTracking.geoIp]` absent → `DisabledLocationResolver`;
//! present → `MaxMindLocationResolver` over the operator's `.mmdb` file
//! (GeoLite2/GeoIP2 City or Country), loaded once at boot.
//!
//! Dependency: `maxminddb` (ISC, pure Rust, no native code and no network
//! access; the de facto Rust reader, maintained by a MaxMind engineer). It is
//! not gated by a cargo feature: it is small and inert unless configured. The
//! operator downloads the database and accepts MaxMind's license.

mod build_location_resolver;
mod disabled_location_resolver;
mod is_public_ip;
mod maxmind_location_resolver;

pub use build_location_resolver::*;
pub use disabled_location_resolver::*;
pub use maxmind_location_resolver::*;
