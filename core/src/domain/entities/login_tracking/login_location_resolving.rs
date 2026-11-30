use crate::domain::dtos::login_tracking::LoginLocation;

#[cfg(test)]
use mockall::automock;
use shaku::Interface;
use std::net::IpAddr;

/// Resolve where an IP is, from the optional GeoIP database
///
/// Synchronous: the database is a local file loaded at boot.
#[cfg_attr(test, automock)]
pub trait LoginLocationResolving: Interface + Send + Sync {
    /// `None` when GeoIP is disabled, the IP is private/loopback or the IP
    /// is not in the database
    fn resolve(&self, ip: IpAddr) -> Option<LoginLocation>;
}
