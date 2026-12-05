use myc_http_tools::models::TokenSignatureAlgorithm;
use std::{collections::HashMap, sync::Mutex};

/// The signature algorithms each provider's accepted tokens have used, in
/// this process
///
/// Lets the gateway announce the first token of an algorithm a provider had
/// not used before: the visible trace of a provider migrating (or of
/// something unexpected), without logging on every request.
///
#[derive(Default)]
pub(crate) struct SeenProviderAlgorithms(
    Mutex<HashMap<String, Vec<TokenSignatureAlgorithm>>>,
);

impl SeenProviderAlgorithms {
    /// Record an accepted token. Returns the algorithms seen before for the
    /// provider when this one is new, `None` when it was already known.
    pub(crate) fn first_use(
        &self,
        issuer: &str,
        algorithm: TokenSignatureAlgorithm,
    ) -> Option<Vec<TokenSignatureAlgorithm>> {
        let mut seen = self.0.lock().ok()?;
        let known = seen.entry(issuer.to_string()).or_default();

        if known.contains(&algorithm) {
            return None;
        }

        let before = known.clone();
        known.push(algorithm);
        Some(before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenSignatureAlgorithm::*;

    #[test]
    fn reports_each_algorithm_of_a_provider_once() {
        let seen = SeenProviderAlgorithms::default();
        let issuer = "https://idp-01.example.com";

        assert_eq!(seen.first_use(issuer, Rs256), Some(vec![]));
        assert_eq!(seen.first_use(issuer, Rs256), None);
        assert_eq!(seen.first_use(issuer, MlDsa65), Some(vec![Rs256]));
        assert_eq!(seen.first_use(issuer, MlDsa65), None);
        assert_eq!(seen.first_use(issuer, Rs256), None);
    }

    #[test]
    fn providers_are_tracked_apart() {
        let seen = SeenProviderAlgorithms::default();

        assert_eq!(
            seen.first_use("https://idp-01.example.com", Rs256),
            Some(vec![])
        );
        assert_eq!(
            seen.first_use("https://idp-02.example.com", Rs256),
            Some(vec![])
        );
    }
}
