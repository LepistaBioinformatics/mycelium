// ? ---------------------------------------------------------------------------
// ? RFC 7239 `Forwarded` header parsing
// ? ---------------------------------------------------------------------------

/// Extract the first client IP from a RFC 7239 `Forwarded` header value.
///
/// Handles the following `for=` token forms (RFC 7239 §6):
/// - Bare IPv4: `for=192.0.2.1`
/// - Quoted with port: `for="192.0.2.1:4711"`
/// - Quoted IPv6 with port: `for="[2001:db8::1]:4711"`
/// - Multiple directives separated by `,` (leftmost = closest to client)
/// - Parameters after `;` are ignored
///
pub(crate) fn parse_forwarded_for(value: &str) -> Option<String> {
    // Take the first comma-separated entry (closest to the client).
    let first_entry = value.split(',').next()?;

    let candidate = forwarded_element_for(first_entry)?;

    // IPv6 literal in brackets: `[2001:db8::1]` or `[2001:db8::1]:port`.
    if let Some(inner) = candidate.strip_prefix('[') {
        return inner.split(']').next().map(str::to_owned);
    }

    // Bare IPv4 or `192.0.2.1:port` — strip trailing port if present.
    let ip = candidate.splitn(2, ':').next()?;
    Some(ip.to_owned())
}

/// The unquoted `for=` value of every element of a RFC 7239 `Forwarded`
/// header value, left (client) to right (nearest proxy)
///
/// An element without a `for=` parameter yields `None`.
///
pub(crate) fn parse_forwarded_for_chain(value: &str) -> Vec<Option<&str>> {
    value.split(',').map(forwarded_element_for).collect()
}

/// The unquoted `for=` value of one `Forwarded` element.
fn forwarded_element_for(element: &str) -> Option<&str> {
    // Find a `for=` token (case-insensitive) among `;`-separated params.
    let for_token = element
        .split(';')
        .find(|part| part.trim().to_lowercase().starts_with("for="))?;

    let raw = for_token.trim().splitn(2, '=').nth(1)?.trim();

    // Strip surrounding quotes if present.
    let unquoted = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
    Some(unquoted.unwrap_or(raw))
}

// ? ---------------------------------------------------------------------------
// ? Tests
// ? ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::{parse_forwarded_for, parse_forwarded_for_chain};

    #[test]
    fn bare_ipv4() {
        let result = parse_forwarded_for("for=192.0.2.60");
        assert_eq!(result, Some("192.0.2.60".to_owned()));
    }

    #[test]
    fn quoted_ipv4_with_port() {
        let result = parse_forwarded_for("for=\"192.0.2.43:47011\"");
        assert_eq!(result, Some("192.0.2.43".to_owned()));
    }

    #[test]
    fn quoted_ipv6_with_port() {
        let result = parse_forwarded_for("for=\"[2001:db8::1]:4711\"");
        assert_eq!(result, Some("2001:db8::1".to_owned()));
    }

    #[test]
    fn multiple_values_takes_leftmost() {
        let result = parse_forwarded_for("for=192.0.2.60, for=198.51.100.17");
        assert_eq!(result, Some("192.0.2.60".to_owned()));
    }

    #[test]
    fn semicolon_separated_params_ignored() {
        let result =
            parse_forwarded_for("for=192.0.2.60;proto=http;by=10.0.0.1");
        assert_eq!(result, Some("192.0.2.60".to_owned()));
    }

    #[test]
    fn case_insensitive_for_key() {
        let result = parse_forwarded_for("For=192.0.2.60");
        assert_eq!(result, Some("192.0.2.60".to_owned()));
    }

    #[test]
    fn missing_for_key_returns_none() {
        let result = parse_forwarded_for("proto=https;by=10.0.0.1");
        assert_eq!(result, None);
    }

    #[test]
    fn empty_string_returns_none() {
        let result = parse_forwarded_for("");
        assert_eq!(result, None);
    }

    #[test]
    fn chain_keeps_every_element_in_order() {
        let chain = parse_forwarded_for_chain(
            "for=192.0.2.60;proto=http, For=\"[2001:db8::1]:4711\", \
             by=10.0.0.1",
        );

        assert_eq!(
            chain,
            vec![Some("192.0.2.60"), Some("[2001:db8::1]:4711"), None]
        );
    }
}
