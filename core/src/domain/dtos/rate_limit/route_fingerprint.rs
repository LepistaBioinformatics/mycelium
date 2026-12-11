use crate::domain::dtos::http::HttpMethod;

use sha2::{Digest, Sha256};

const FINGERPRINT_BYTES: usize = 8;

/// Stable identity of a route inside its service: SHA-256 of the service
/// name, path and sorted methods, shown as 16 hex characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteFingerprint(String);

impl RouteFingerprint {
    pub fn new(service_name: &str, path: &str, methods: &[HttpMethod]) -> Self {
        let mut names: Vec<String> =
            methods.iter().map(|method| method.to_string()).collect();
        names.sort();

        let material = format!("{service_name}|{path}|{}", names.join(","));
        let digest = Sha256::digest(material.as_bytes());

        Self(hex::encode(&digest[..FINGERPRINT_BYTES]))
    }

    pub fn value(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_for_the_same_route() {
        let first = RouteFingerprint::new("svc", "/a", &[HttpMethod::Get]);
        let again = RouteFingerprint::new("svc", "/a", &[HttpMethod::Get]);

        assert_eq!(first, again);
        assert_eq!(first.value().len(), 16);
    }

    #[test]
    fn differs_for_the_same_path_with_other_methods() {
        let get = RouteFingerprint::new("svc", "/a", &[HttpMethod::Get]);
        let post = RouteFingerprint::new("svc", "/a", &[HttpMethod::Post]);

        assert_ne!(get, post);
    }

    #[test]
    fn method_order_does_not_matter() {
        let one = RouteFingerprint::new(
            "svc",
            "/a",
            &[HttpMethod::Get, HttpMethod::Post],
        );
        let two = RouteFingerprint::new(
            "svc",
            "/a",
            &[HttpMethod::Post, HttpMethod::Get],
        );

        assert_eq!(one, two);
    }
}
