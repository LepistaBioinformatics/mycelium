use std::net::{IpAddr, Ipv6Addr, SocketAddr};

/// Parse one forwarded hop into an IP address
///
/// Accepts a bare IPv4/IPv6 address, an address with a port
/// (`192.0.2.1:4711`, `[2001:db8::1]:4711`) and a bracketed IPv6 address
/// (`[2001:db8::1]`). Obfuscated identifiers (`unknown`, `_hidden`) and
/// anything else yield `None`. IPv4-mapped IPv6 addresses are returned in
/// their IPv4 form.
///
pub(super) fn parse_hop_address(raw: &str) -> Option<IpAddr> {
    let candidate = raw.trim();

    if let Ok(ip) = candidate.parse::<IpAddr>() {
        return Some(ip.to_canonical());
    }

    if let Ok(socket) = candidate.parse::<SocketAddr>() {
        return Some(socket.ip().to_canonical());
    }

    let inner = candidate.strip_prefix('[')?.strip_suffix(']')?;
    let ip = inner.parse::<Ipv6Addr>().ok()?;
    Some(IpAddr::V6(ip).to_canonical())
}

// ? ---------------------------------------------------------------------------
// ? Tests
// ? ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(value: &str) -> Option<IpAddr> {
        Some(value.parse().unwrap())
    }

    #[test]
    fn parses_bare_addresses() {
        assert_eq!(parse_hop_address(" 192.0.2.1 "), ip("192.0.2.1"));
        assert_eq!(parse_hop_address("2001:db8::1"), ip("2001:db8::1"));
    }

    #[test]
    fn strips_ports_and_brackets() {
        assert_eq!(parse_hop_address("192.0.2.1:4711"), ip("192.0.2.1"));
        assert_eq!(parse_hop_address("[2001:db8::1]:4711"), ip("2001:db8::1"));
        assert_eq!(parse_hop_address("[2001:db8::1]"), ip("2001:db8::1"));
    }

    #[test]
    fn maps_ipv4_mapped_ipv6_to_ipv4() {
        assert_eq!(parse_hop_address("::ffff:192.0.2.1"), ip("192.0.2.1"));
    }

    #[test]
    fn rejects_obfuscated_and_garbage_hops() {
        assert_eq!(parse_hop_address("unknown"), None);
        assert_eq!(parse_hop_address("_hidden"), None);
        assert_eq!(parse_hop_address(""), None);
        assert_eq!(parse_hop_address("[192.0.2.1]"), None);
        assert_eq!(parse_hop_address("300.0.0.1"), None);
    }
}
