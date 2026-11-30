use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether the IP may have a location in a GeoIP database
///
/// Private, loopback, link-local and unspecified addresses never do, so they
/// are not looked up. An IPv4-mapped IPv6 address is classified as IPv4.
pub(crate) fn is_public_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ipv4) => is_public_ipv4(ipv4),
        IpAddr::V6(ipv6) => is_public_ipv6(ipv6),
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast())
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_unique_local()
        || ip.is_unicast_link_local())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn local_addresses_are_not_public() {
        for text in [
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.10",
            "127.0.0.1",
            "169.254.10.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "::",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:192.168.1.10",
            "::ffff:127.0.0.1",
        ] {
            assert!(!is_public_ip(ip(text)), "{text} must not be public");
        }
    }

    #[test]
    fn routable_addresses_are_public() {
        for text in [
            "81.2.69.142",
            "8.8.8.8",
            "2001:4860::8888",
            "::ffff:8.8.8.8",
        ] {
            assert!(is_public_ip(ip(text)), "{text} must be public");
        }
    }
}
