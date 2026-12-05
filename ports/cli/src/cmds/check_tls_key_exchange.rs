use crate::functions::{
    probe_tls_handshake, TlsProbeOutcome, HYBRID_KEY_EXCHANGE_GROUP,
};

use clap::Parser;
use url::Url;

#[derive(Parser, Debug)]
pub(crate) struct Arguments {
    #[clap(subcommand)]
    pub cmd: Commands,
}

#[derive(Parser, Debug)]
pub(crate) enum Commands {
    /// Report whether a TLS endpoint negotiates the hybrid post-quantum
    /// key exchange (X25519MLKEM768)
    ///
    /// Probes the endpoint from this machine, so it answers for whatever
    /// terminates TLS there: the gateway itself, an ingress controller, a
    /// reverse proxy or a load balancer. The certificate is not validated.
    /// Exits with status 0 only when the hybrid key exchange is negotiated.
    CheckKeyExchange(CheckKeyExchangeArguments),
}

#[derive(Parser, Debug)]
pub(crate) struct CheckKeyExchangeArguments {
    /// `https://host[:port]` or `host[:port]` (port 443 when omitted)
    pub target: String,
}

/// The host and port a probe connects to
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TlsTarget {
    pub host: String,
    pub port: u16,
}

impl TlsTarget {
    /// Read `https://host[:port]` or `host[:port]`; only `https` is a TLS
    /// endpoint this command can probe
    pub(crate) fn parse(target: &str) -> Result<Self, String> {
        let with_scheme = match target.contains("://") {
            true => target.to_string(),
            false => format!("https://{target}"),
        };

        let url = Url::parse(&with_scheme)
            .map_err(|error| format!("invalid target {target:?}: {error}"))?;
        if url.scheme() != "https" {
            return Err(format!("target {target:?} is not an https endpoint"));
        }

        let host = url
            .host_str()
            .ok_or_else(|| format!("target {target:?} has no host"))?
            .trim_matches(|bracket| bracket == '[' || bracket == ']')
            .to_string();

        Ok(Self {
            host,
            port: url.port().unwrap_or(443),
        })
    }
}

/// What the two probes say about an endpoint's key exchange
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeyExchangeVerdict {
    /// A client offering only the hybrid group completed the handshake
    Hybrid(String),
    /// TLS works, but not with the hybrid group
    ClassicalOnly(String),
    /// TLS does not complete even with default settings
    HandshakeFailed,
    Unreachable,
    /// This binary's OpenSSL cannot offer the hybrid group (needs >= 3.5)
    LocalLibraryTooOld,
}

impl KeyExchangeVerdict {
    /// `hybrid_only` offered only the hybrid group; `default` offered this
    /// machine's default groups
    pub(crate) fn from_probes(
        hybrid_only: TlsProbeOutcome,
        default: TlsProbeOutcome,
    ) -> Self {
        match (hybrid_only, default) {
            (TlsProbeOutcome::Completed(version), _) => Self::Hybrid(version),
            (TlsProbeOutcome::GroupUnknownLocally, _) => {
                Self::LocalLibraryTooOld
            }
            (TlsProbeOutcome::Unreachable, _)
            | (_, TlsProbeOutcome::Unreachable) => Self::Unreachable,
            (TlsProbeOutcome::Refused, TlsProbeOutcome::Completed(version)) => {
                Self::ClassicalOnly(version)
            }
            (TlsProbeOutcome::Refused, _) => Self::HandshakeFailed,
        }
    }

    pub(crate) fn is_hybrid(&self) -> bool {
        matches!(self, Self::Hybrid(_))
    }

    pub(crate) fn describe(&self, target: &TlsTarget) -> String {
        let endpoint = format!("{}:{}", target.host, target.port);

        match self {
            Self::Hybrid(version) => format!(
                "{endpoint}: hybrid post-quantum key exchange \
                 ({HYBRID_KEY_EXCHANGE_GROUP}) negotiated over {version}"
            ),
            Self::ClassicalOnly(version) => format!(
                "{endpoint}: classical key exchange only ({version}); \
                 {HYBRID_KEY_EXCHANGE_GROUP} was refused"
            ),
            Self::HandshakeFailed => {
                format!("{endpoint}: TLS handshake failed")
            }
            Self::Unreachable => format!("{endpoint}: unreachable"),
            Self::LocalLibraryTooOld => format!(
                "cannot probe: the OpenSSL linked into this binary does not \
                 know {HYBRID_KEY_EXCHANGE_GROUP} (OpenSSL >= 3.5 required)"
            ),
        }
    }
}

pub(crate) fn check_key_exchange_cmd(args: CheckKeyExchangeArguments) {
    let target = match TlsTarget::parse(&args.target) {
        Ok(target) => target,
        Err(problem) => {
            eprintln!("{problem}");
            std::process::exit(2);
        }
    };

    let verdict = KeyExchangeVerdict::from_probes(
        probe_tls_handshake(
            &target.host,
            target.port,
            Some(HYBRID_KEY_EXCHANGE_GROUP),
        ),
        probe_tls_handshake(&target.host, target.port, None),
    );

    println!("{}", verdict.describe(&target));
    if !verdict.is_hybrid() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TlsProbeOutcome::*;

    fn target(host: &str, port: u16) -> TlsTarget {
        TlsTarget {
            host: host.to_string(),
            port,
        }
    }

    #[test]
    fn reads_urls_and_bare_hosts() {
        let cases = [
            (
                "https://myc-01.example.com",
                target("myc-01.example.com", 443),
            ),
            (
                "https://myc-01.example.com:8443/_adm/rpc",
                target("myc-01.example.com", 8443),
            ),
            ("myc-01.example.com", target("myc-01.example.com", 443)),
            ("localhost:8080", target("localhost", 8080)),
            ("https://[::1]:8443", target("::1", 8443)),
        ];

        for (input, expected) in cases {
            assert_eq!(TlsTarget::parse(input), Ok(expected), "{input}");
        }
    }

    #[test]
    fn refuses_targets_that_are_not_https_endpoints() {
        for input in ["http://myc-01.example.com", "ftp://x", "https://", ""] {
            assert!(TlsTarget::parse(input).is_err(), "{input:?}");
        }
    }

    #[test]
    fn verdict_follows_the_hybrid_only_probe_first() {
        let tls13 = || Completed("TLSv1.3".to_string());
        let cases = [
            (
                tls13(),
                tls13(),
                KeyExchangeVerdict::Hybrid("TLSv1.3".into()),
            ),
            (
                tls13(),
                Refused,
                KeyExchangeVerdict::Hybrid("TLSv1.3".into()),
            ),
            (
                Refused,
                Completed("TLSv1.2".to_string()),
                KeyExchangeVerdict::ClassicalOnly("TLSv1.2".into()),
            ),
            (Refused, Refused, KeyExchangeVerdict::HandshakeFailed),
            (Unreachable, Unreachable, KeyExchangeVerdict::Unreachable),
            (Refused, Unreachable, KeyExchangeVerdict::Unreachable),
            (
                GroupUnknownLocally,
                tls13(),
                KeyExchangeVerdict::LocalLibraryTooOld,
            ),
        ];

        for (hybrid_only, default, expected) in cases {
            assert_eq!(
                KeyExchangeVerdict::from_probes(hybrid_only, default),
                expected
            );
        }
    }

    #[test]
    fn only_the_hybrid_verdict_succeeds() {
        assert!(KeyExchangeVerdict::Hybrid("TLSv1.3".into()).is_hybrid());

        for verdict in [
            KeyExchangeVerdict::ClassicalOnly("TLSv1.3".into()),
            KeyExchangeVerdict::HandshakeFailed,
            KeyExchangeVerdict::Unreachable,
            KeyExchangeVerdict::LocalLibraryTooOld,
        ] {
            assert!(!verdict.is_hybrid());
        }
    }
}
