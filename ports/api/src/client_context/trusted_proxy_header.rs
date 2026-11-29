use myc_http_tools::settings::{FORWARD_FOR_KEY, RFC7239_FORWARDED_KEY};
use serde::Deserialize;

/// `[api] trustedProxyHeader` — the only forwarded header read when the
/// peer is a trusted proxy
///
/// The header is chosen explicitly rather than by presence: most ingresses
/// pass a client-supplied header they do not manage through untouched.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub(crate) enum TrustedProxyHeader {
    /// `X-Forwarded-For: <client>, <proxy1>, ...`
    #[default]
    #[serde(rename = "x-forwarded-for")]
    XForwardedFor,

    /// RFC 7239 `Forwarded: for=<client>, for=<proxy1>, ...`
    #[serde(rename = "forwarded")]
    Forwarded,
}

impl TrustedProxyHeader {
    pub(crate) fn header_name(self) -> &'static str {
        match self {
            Self::XForwardedFor => FORWARD_FOR_KEY,
            Self::Forwarded => RFC7239_FORWARDED_KEY,
        }
    }
}

// ? ---------------------------------------------------------------------------
// ? Tests
// ? ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Wrapper {
        header: TrustedProxyHeader,
    }

    fn parse(value: &str) -> Result<TrustedProxyHeader, toml::de::Error> {
        toml::from_str::<Wrapper>(&format!("header = {value:?}"))
            .map(|wrapper| wrapper.header)
    }

    #[test]
    fn parses_both_header_names() {
        assert_eq!(
            parse("x-forwarded-for").unwrap(),
            TrustedProxyHeader::XForwardedFor
        );
        assert_eq!(parse("forwarded").unwrap(), TrustedProxyHeader::Forwarded);
        assert_eq!(
            TrustedProxyHeader::default(),
            TrustedProxyHeader::XForwardedFor
        );
    }

    #[test]
    fn rejects_unknown_header_name() {
        assert!(parse("x-real-ip").is_err());
    }
}
