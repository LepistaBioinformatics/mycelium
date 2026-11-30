use super::{resolve_trusted_client_ip, TrustedProxies, TrustedProxyHeader};

use actix_web::{http::header::USER_AGENT, HttpRequest};
use myc_core::domain::dtos::login_tracking::{
    DeviceId, LoginClientContext, UserAgentText,
};

/// The device, client IP and user agent of a login request
///
/// The IP trusts forwarded headers only from `trusted` proxies; a
/// non-UTF-8 user agent is dropped.
pub(crate) fn build_login_client_context(
    req: &HttpRequest,
    device_id: Option<&DeviceId>,
    trusted: &TrustedProxies,
    header: TrustedProxyHeader,
) -> LoginClientContext {
    let peer = req.peer_addr().map(|address| address.ip());

    LoginClientContext {
        device_id_digest: device_id.map(DeviceId::digest),
        ip: resolve_trusted_client_ip(peer, req.headers(), trusted, header),
        user_agent: req
            .headers()
            .get(USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .map(UserAgentText::new),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use actix_web::test::TestRequest;
    use std::net::SocketAddr;

    fn trusted(networks: &[&str]) -> TrustedProxies {
        TrustedProxies::try_from(
            networks
                .iter()
                .map(|network| network.to_string())
                .collect::<Vec<_>>(),
        )
        .unwrap()
    }

    fn peer(address: &str) -> SocketAddr {
        format!("{address}:443").parse().unwrap()
    }

    #[test]
    fn captures_device_digest_peer_ip_and_user_agent() {
        let device_id = DeviceId::generate();
        let req = TestRequest::default()
            .peer_addr(peer("203.0.113.7"))
            .insert_header((USER_AGENT, "Mozilla/5.0 Firefox/130.0"))
            .insert_header(("x-forwarded-for", "198.51.100.1"))
            .to_http_request();

        let context = build_login_client_context(
            &req,
            Some(&device_id),
            &TrustedProxies::default(),
            TrustedProxyHeader::XForwardedFor,
        );

        assert_eq!(context.device_id_digest, Some(device_id.digest()));
        assert_eq!(context.ip, Some("203.0.113.7".parse().unwrap()));
        assert_eq!(
            context.user_agent,
            Some(UserAgentText::new("Mozilla/5.0 Firefox/130.0"))
        );
    }

    #[test]
    fn trusted_proxy_forwards_the_client_ip() {
        let req = TestRequest::default()
            .peer_addr(peer("10.0.0.2"))
            .insert_header(("x-forwarded-for", "198.51.100.1"))
            .to_http_request();

        let context = build_login_client_context(
            &req,
            None,
            &trusted(&["10.0.0.0/8"]),
            TrustedProxyHeader::XForwardedFor,
        );

        assert_eq!(context.ip, Some("198.51.100.1".parse().unwrap()));
        assert_eq!(context.device_id_digest, None);
        assert_eq!(context.user_agent, None);
    }
}
