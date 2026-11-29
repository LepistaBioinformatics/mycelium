use ipnet::IpNet;
use serde::Deserialize;
use std::net::IpAddr;

/// `[api] trustedProxies` — the networks whose forwarded headers are
/// trusted
///
/// Entries are CIDRs (`10.0.0.0/8`, `fd00::/8`) or single addresses
/// (`10.0.0.5`, read as `/32` or `/128`). Any invalid entry fails config
/// loading. Empty (the default) means no proxy is trusted.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(try_from = "Vec<String>")]
pub(crate) struct TrustedProxies(Vec<IpNet>);

impl TrustedProxies {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn contains(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        self.0.iter().any(|network| network.contains(&ip))
    }
}

impl TryFrom<Vec<String>> for TrustedProxies {
    type Error = String;

    fn try_from(entries: Vec<String>) -> Result<Self, Self::Error> {
        entries
            .iter()
            .map(|entry| parse_trusted_network(entry))
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
    }
}

fn parse_trusted_network(entry: &str) -> Result<IpNet, String> {
    let entry = entry.trim();

    if let Ok(network) = entry.parse::<IpNet>() {
        return Ok(network);
    }

    entry.parse::<IpAddr>().map(IpNet::from).map_err(|_| {
        format!("invalid trustedProxies entry {entry:?}: expected a CIDR")
    })
}

// ? ---------------------------------------------------------------------------
// ? Tests
// ? ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Wrapper {
        #[serde(default)]
        trusted_proxies: TrustedProxies,
    }

    fn parse(toml_content: &str) -> Result<TrustedProxies, String> {
        toml::from_str::<Wrapper>(toml_content)
            .map(|wrapper| wrapper.trusted_proxies)
            .map_err(|error| error.to_string())
    }

    fn ip(value: &str) -> IpAddr {
        value.parse().unwrap()
    }

    #[test]
    fn absent_list_trusts_nothing() {
        let proxies = parse("").unwrap();

        assert!(proxies.is_empty());
        assert!(!proxies.contains(ip("10.0.0.1")));
    }

    #[test]
    fn cidrs_and_single_addresses_are_matched() {
        let proxies = parse(
            r#"trustedProxies = ["10.0.0.0/8", "fd00::/8", "192.0.2.7"]"#,
        )
        .unwrap();

        assert!(proxies.contains(ip("10.42.0.3")));
        assert!(proxies.contains(ip("fd12::1")));
        assert!(proxies.contains(ip("192.0.2.7")));
        assert!(!proxies.contains(ip("192.0.2.8")));
        assert!(!proxies.contains(ip("2001:db8::1")));
    }

    #[test]
    fn ipv4_mapped_peer_matches_ipv4_network() {
        let proxies = parse(r#"trustedProxies = ["10.0.0.0/8"]"#).unwrap();

        assert!(proxies.contains(ip("::ffff:10.1.2.3")));
    }

    #[test]
    fn invalid_cidr_fails_parsing() {
        let error = parse(r#"trustedProxies = ["10.0.0.0/33"]"#).unwrap_err();

        assert!(error.contains("10.0.0.0/33"), "{error}");
        assert!(parse(r#"trustedProxies = ["not-a-network"]"#).is_err());
    }
}
