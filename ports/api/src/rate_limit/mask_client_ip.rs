use myc_core::domain::dtos::rate_limit::ipv6_prefix_length::Ipv6PrefixLength;

use std::net::IpAddr;

/// The address a rate limit counts. IPv4 is kept whole; IPv6 keeps only its
/// first `ipv6PrefixLength` bits, because one customer usually owns a /64.
pub(crate) fn mask_client_ip(ip: IpAddr, prefix: Ipv6PrefixLength) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => ipnet::Ipv6Net::new(v6, prefix.value())
            .map_or(IpAddr::V6(v6), |net| IpAddr::V6(net.network())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn prefix(length: u8) -> Ipv6PrefixLength {
        Ipv6PrefixLength::try_from(length).unwrap()
    }

    #[test]
    fn slash_64_groups_one_subnet() {
        assert_eq!(
            mask_client_ip(ip("2001:db8::1"), prefix(64)),
            mask_client_ip(ip("2001:db8::ffff"), prefix(64)),
        );
    }

    #[test]
    fn slash_128_keeps_each_address_apart() {
        assert_ne!(
            mask_client_ip(ip("2001:db8::1"), prefix(128)),
            mask_client_ip(ip("2001:db8::ffff"), prefix(128)),
        );
    }

    #[test]
    fn ipv4_is_unchanged_and_mapped_ipv6_is_canonical() {
        assert_eq!(mask_client_ip(ip("1.2.3.4"), prefix(64)), ip("1.2.3.4"));
        assert_eq!(
            mask_client_ip(ip("::ffff:1.2.3.4"), prefix(64)),
            ip("1.2.3.4")
        );
    }
}
