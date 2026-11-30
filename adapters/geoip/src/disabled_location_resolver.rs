use myc_core::domain::{
    dtos::login_tracking::LoginLocation, entities::LoginLocationResolving,
};
use std::net::IpAddr;

/// The resolver used when `[core.loginTracking.geoIp]` is absent: logins are
/// recorded without a location
pub struct DisabledLocationResolver;

impl LoginLocationResolving for DisabledLocationResolver {
    fn resolve(&self, _ip: IpAddr) -> Option<LoginLocation> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_resolves_a_location() {
        let resolver = DisabledLocationResolver;

        assert!(resolver.resolve("81.2.69.142".parse().unwrap()).is_none());
    }
}
