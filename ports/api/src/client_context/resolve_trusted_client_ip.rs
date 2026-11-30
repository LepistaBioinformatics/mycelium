use super::{
    parse_forwarded_for::parse_forwarded_for_chain,
    parse_hop_address::parse_hop_address, TrustedProxies, TrustedProxyHeader,
};

use actix_web::http::header::{HeaderMap, HeaderValue};
use std::{net::IpAddr, ops::ControlFlow};

/// Resolve the client IP, trusting forwarded headers only from trusted
/// proxies
///
/// - No trusted proxy, or an untrusted peer → the peer address.
/// - Trusted peer → the right-most hop of the configured header that is not
///   a trusted proxy; every hop trusted → the left-most hop; a malformed hop
///   stops the walk at the last valid hop seen (or the peer).
///
/// Only `header` is read; the other forwarded header is ignored.
///
pub(crate) fn resolve_trusted_client_ip(
    peer: Option<IpAddr>,
    headers: &HeaderMap,
    trusted: &TrustedProxies,
    header: TrustedProxyHeader,
) -> Option<IpAddr> {
    let peer = peer?.to_canonical();

    if !trusted.contains(peer) {
        return Some(peer);
    }

    let hops = forwarded_hops(headers, header);
    Some(select_client_hop(peer, &hops, trusted))
}

/// Every hop of the configured header, left (client) to right (nearest
/// proxy), across all its header lines; `None` marks a malformed hop.
fn forwarded_hops(
    headers: &HeaderMap,
    header: TrustedProxyHeader,
) -> Vec<Option<IpAddr>> {
    headers
        .get_all(header.header_name())
        .flat_map(|value| header_line_hops(value, header))
        .collect()
}

fn header_line_hops(
    value: &HeaderValue,
    header: TrustedProxyHeader,
) -> Vec<Option<IpAddr>> {
    let Ok(text) = value.to_str() else {
        return vec![None];
    };

    match header {
        TrustedProxyHeader::XForwardedFor => {
            text.split(',').map(parse_hop_address).collect()
        }
        TrustedProxyHeader::Forwarded => parse_forwarded_for_chain(text)
            .into_iter()
            .map(|hop| hop.and_then(parse_hop_address))
            .collect(),
    }
}

fn select_client_hop(
    peer: IpAddr,
    hops: &[Option<IpAddr>],
    trusted: &TrustedProxies,
) -> IpAddr {
    let walk = hops
        .iter()
        .rev()
        .try_fold(peer, |last_valid, hop| match hop {
            None => ControlFlow::Break(last_valid),
            Some(ip) if trusted.contains(*ip) => ControlFlow::Continue(*ip),
            Some(ip) => ControlFlow::Break(*ip),
        });

    match walk {
        ControlFlow::Continue(ip) | ControlFlow::Break(ip) => ip,
    }
}

// ? ---------------------------------------------------------------------------
// ? Tests
// ? ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::http::header::HeaderName;

    const CLIENT: &str = "203.0.113.9";
    const INGRESS: &str = "10.0.0.2";

    fn ip(value: &str) -> IpAddr {
        value.parse().unwrap()
    }

    fn trusted(networks: &[&str]) -> TrustedProxies {
        TrustedProxies::try_from(
            networks
                .iter()
                .map(|network| network.to_string())
                .collect::<Vec<_>>(),
        )
        .unwrap()
    }

    fn headers(lines: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in lines {
            map.append(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        map
    }

    fn resolve_xff(
        peer: &str,
        lines: &[(&'static str, &'static str)],
        networks: &[&str],
    ) -> Option<IpAddr> {
        resolve_trusted_client_ip(
            Some(ip(peer)),
            &headers(lines),
            &trusted(networks),
            TrustedProxyHeader::XForwardedFor,
        )
    }

    #[test]
    fn empty_trusted_list_uses_peer() {
        let resolved =
            resolve_xff(INGRESS, &[("x-forwarded-for", "198.51.100.1")], &[]);

        assert_eq!(resolved, Some(ip(INGRESS)));
    }

    #[test]
    fn untrusted_peer_spoofing_xff_uses_peer() {
        let resolved = resolve_xff(
            CLIENT,
            &[("x-forwarded-for", "1.2.3.4")],
            &["10.0.0.0/8"],
        );

        assert_eq!(resolved, Some(ip(CLIENT)));
    }

    #[test]
    fn missing_peer_resolves_to_none() {
        let resolved = resolve_trusted_client_ip(
            None,
            &headers(&[("x-forwarded-for", CLIENT)]),
            &trusted(&["10.0.0.0/8"]),
            TrustedProxyHeader::XForwardedFor,
        );

        assert_eq!(resolved, None);
    }

    #[test]
    fn trusted_peer_uses_right_most_untrusted_hop() {
        let resolved = resolve_xff(
            INGRESS,
            &[("x-forwarded-for", "1.2.3.4, 203.0.113.9, 10.0.0.7")],
            &["10.0.0.0/8"],
        );

        assert_eq!(resolved, Some(ip(CLIENT)));
    }

    #[test]
    fn trusted_peer_without_header_uses_peer() {
        let resolved = resolve_xff(INGRESS, &[], &["10.0.0.0/8"]);

        assert_eq!(resolved, Some(ip(INGRESS)));
    }

    #[test]
    fn all_hops_trusted_uses_left_most() {
        let resolved = resolve_xff(
            INGRESS,
            &[("x-forwarded-for", "10.0.0.5, 10.0.0.6")],
            &["10.0.0.0/8"],
        );

        assert_eq!(resolved, Some(ip("10.0.0.5")));
    }

    #[test]
    fn malformed_hop_stops_at_last_valid_hop() {
        let resolved = resolve_xff(
            INGRESS,
            &[("x-forwarded-for", "203.0.113.9, garbage, 10.0.0.7")],
            &["10.0.0.0/8"],
        );

        assert_eq!(resolved, Some(ip("10.0.0.7")));
    }

    #[test]
    fn malformed_right_most_hop_uses_peer() {
        let resolved = resolve_xff(
            INGRESS,
            &[("x-forwarded-for", "203.0.113.9, unknown")],
            &["10.0.0.0/8"],
        );

        assert_eq!(resolved, Some(ip(INGRESS)));
    }

    #[test]
    fn multiple_xff_lines_concatenate_in_order() {
        let resolved = resolve_xff(
            INGRESS,
            &[
                ("x-forwarded-for", "203.0.113.9"),
                ("x-forwarded-for", "10.0.0.7:8080"),
            ],
            &["10.0.0.0/8"],
        );

        assert_eq!(resolved, Some(ip(CLIENT)));
    }

    #[test]
    fn resolves_ipv6_hops_and_peers() {
        let resolved = resolve_xff(
            "fd00::2",
            &[("x-forwarded-for", "2001:db8::9, [fd00::7]:443")],
            &["fd00::/8"],
        );

        assert_eq!(resolved, Some(ip("2001:db8::9")));
    }

    #[test]
    fn ipv4_mapped_peer_is_canonicalized() {
        let resolved = resolve_xff(
            "::ffff:10.0.0.2",
            &[("x-forwarded-for", CLIENT)],
            &["10.0.0.0/8"],
        );

        assert_eq!(resolved, Some(ip(CLIENT)));
    }

    #[test]
    fn forwarded_header_is_used_when_configured() {
        let resolved = resolve_trusted_client_ip(
            Some(ip(INGRESS)),
            &headers(&[
                ("x-forwarded-for", "1.2.3.4"),
                (
                    "forwarded",
                    "for=203.0.113.9;proto=https, for=\"10.0.0.7:8080\"",
                ),
            ]),
            &trusted(&["10.0.0.0/8"]),
            TrustedProxyHeader::Forwarded,
        );

        assert_eq!(resolved, Some(ip(CLIENT)));
    }

    #[test]
    fn forwarded_element_without_for_is_malformed() {
        let resolved = resolve_trusted_client_ip(
            Some(ip(INGRESS)),
            &headers(&[("forwarded", "for=203.0.113.9, by=10.0.0.1")]),
            &trusted(&["10.0.0.0/8"]),
            TrustedProxyHeader::Forwarded,
        );

        assert_eq!(resolved, Some(ip(INGRESS)));
    }

    #[test]
    fn attacker_supplied_forwarded_is_ignored_when_xff_configured() {
        let resolved = resolve_xff(
            INGRESS,
            &[
                ("forwarded", "for=1.2.3.4"),
                ("x-forwarded-for", "203.0.113.9"),
            ],
            &["10.0.0.0/8"],
        );

        assert_eq!(resolved, Some(ip(CLIENT)));
    }
}
