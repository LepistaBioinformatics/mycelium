use super::{
    mask_client_ip::mask_client_ip, mcp_loopback_proof::McpLoopbackProof,
};
use crate::{
    client_context::{
        resolve_trusted_client_ip, TrustedProxies, TrustedProxyHeader,
    },
    models::api_config::ApiConfig,
};

use actix_web::HttpRequest;
use myc_core::domain::dtos::rate_limit::ipv6_prefix_length::Ipv6PrefixLength;
use myc_http_tools::settings::{
    MCP_LOOPBACK_CLIENT_IP_KEY, MCP_LOOPBACK_PROOF_KEY,
};
use std::net::IpAddr;

/// What the client IP resolution needs from the configuration.
pub(crate) struct ClientIpPolicy<'a> {
    pub(crate) service_ip: &'a str,
    pub(crate) ipv6_prefix: Ipv6PrefixLength,
    pub(crate) trusted_proxies: &'a TrustedProxies,
    pub(crate) trusted_proxy_header: TrustedProxyHeader,
}

/// The client IP a rate limit counts, already masked.
///
/// A loopback call from this gateway's MCP handler carries the real IP and a
/// proof only this process knows; it is trusted when the proof matches.
/// Otherwise the IP comes from the trusted-proxy rules, so a forged
/// `X-Forwarded-For` from an untrusted peer is ignored.
pub(crate) fn resolve_rate_limit_client_ip(
    req: &HttpRequest,
    api_config: &ApiConfig,
    proof: &McpLoopbackProof,
) -> Option<IpAddr> {
    resolve_client_ip_with(
        req,
        &ClientIpPolicy {
            service_ip: &api_config.service_ip,
            ipv6_prefix: api_config.rate_limit.keying.ipv6_prefix_length,
            trusted_proxies: &api_config.trusted_proxies,
            trusted_proxy_header: api_config.trusted_proxy_header,
        },
        proof,
    )
}

pub(crate) fn resolve_client_ip_with(
    req: &HttpRequest,
    policy: &ClientIpPolicy,
    proof: &McpLoopbackProof,
) -> Option<IpAddr> {
    let peer = req.peer_addr().map(|addr| addr.ip());
    let ip = attested_loopback_ip(req, policy.service_ip, proof, peer)
        .or_else(|| {
            resolve_trusted_client_ip(
                peer,
                req.headers(),
                policy.trusted_proxies,
                policy.trusted_proxy_header,
            )
        })?;

    Some(mask_client_ip(ip, policy.ipv6_prefix))
}

fn attested_loopback_ip(
    req: &HttpRequest,
    service_ip: &str,
    proof: &McpLoopbackProof,
    peer: Option<IpAddr>,
) -> Option<IpAddr> {
    let peer = peer?;
    let from_this_gateway =
        peer.is_loopback() || service_ip.parse::<IpAddr>().ok() == Some(peer);
    let presented_proof =
        req.headers().get(MCP_LOOPBACK_PROOF_KEY)?.to_str().ok()?;
    let forwarded_ip = req
        .headers()
        .get(MCP_LOOPBACK_CLIENT_IP_KEY)?
        .to_str()
        .ok()?;

    match from_this_gateway && proof.matches(presented_proof) {
        true => forwarded_ip.parse().ok(),
        false => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::test::TestRequest;

    const FORGED: &str = "203.0.113.99";

    fn policy(proxies: &TrustedProxies) -> ClientIpPolicy<'_> {
        ClientIpPolicy {
            service_ip: "0.0.0.0",
            ipv6_prefix: Ipv6PrefixLength::default(),
            trusted_proxies: proxies,
            trusted_proxy_header: TrustedProxyHeader::XForwardedFor,
        }
    }

    fn untrusted() -> TrustedProxies {
        TrustedProxies::try_from(vec!["10.0.0.0/8".to_string()]).unwrap()
    }

    #[test]
    fn forwarded_for_from_an_untrusted_peer_is_ignored() {
        let proxies = untrusted();
        let req = TestRequest::default()
            .peer_addr("198.51.100.9:4000".parse().unwrap())
            .insert_header(("x-forwarded-for", FORGED))
            .to_http_request();

        let ip = resolve_client_ip_with(
            &req,
            &policy(&proxies),
            &McpLoopbackProof::generate(),
        );

        assert_eq!(ip, Some("198.51.100.9".parse().unwrap()));
    }

    #[test]
    fn a_valid_proof_from_loopback_is_trusted() {
        let proxies = untrusted();
        let proof = McpLoopbackProof::generate();
        let req = TestRequest::default()
            .peer_addr("127.0.0.1:4000".parse().unwrap())
            .insert_header((MCP_LOOPBACK_PROOF_KEY, proof.header_value()))
            .insert_header((MCP_LOOPBACK_CLIENT_IP_KEY, "203.0.113.7"))
            .to_http_request();

        let ip = resolve_client_ip_with(&req, &policy(&proxies), &proof);

        assert_eq!(ip, Some("203.0.113.7".parse().unwrap()));
    }

    #[test]
    fn a_wrong_proof_is_ignored() {
        let proxies = untrusted();
        let proof = McpLoopbackProof::generate();
        let req = TestRequest::default()
            .peer_addr("127.0.0.1:4000".parse().unwrap())
            .insert_header((
                MCP_LOOPBACK_PROOF_KEY,
                McpLoopbackProof::generate().header_value(),
            ))
            .insert_header((MCP_LOOPBACK_CLIENT_IP_KEY, FORGED))
            .to_http_request();

        let ip = resolve_client_ip_with(&req, &policy(&proxies), &proof);

        assert_eq!(ip, Some("127.0.0.1".parse().unwrap()));
    }

    #[test]
    fn a_proof_of_another_length_is_refused() {
        let proxies = untrusted();
        let proof = McpLoopbackProof::generate();
        let req = TestRequest::default()
            .peer_addr("127.0.0.1:4000".parse().unwrap())
            .insert_header((MCP_LOOPBACK_PROOF_KEY, "short"))
            .insert_header((MCP_LOOPBACK_CLIENT_IP_KEY, FORGED))
            .to_http_request();

        let ip = resolve_client_ip_with(&req, &policy(&proxies), &proof);

        assert_eq!(ip, Some("127.0.0.1".parse().unwrap()));
    }

    #[test]
    fn a_valid_proof_from_a_remote_peer_is_refused() {
        let proxies = untrusted();
        let proof = McpLoopbackProof::generate();
        let req = TestRequest::default()
            .peer_addr("198.51.100.9:4000".parse().unwrap())
            .insert_header((MCP_LOOPBACK_PROOF_KEY, proof.header_value()))
            .insert_header((MCP_LOOPBACK_CLIENT_IP_KEY, FORGED))
            .to_http_request();

        let ip = resolve_client_ip_with(&req, &policy(&proxies), &proof);

        assert_eq!(ip, Some("198.51.100.9".parse().unwrap()));
    }
}
