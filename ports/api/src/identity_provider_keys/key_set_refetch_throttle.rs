use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

/// At most one early key-set refetch per provider per window, in this
/// process
///
/// A token naming a `kid` the cached key set does not have may mean the
/// provider rotated its keys, so the set is fetched again before the token
/// is refused. Without a limit, anyone could make the gateway call the
/// provider on every request by sending tokens with random `kid`s.
///
#[derive(Default)]
pub(crate) struct KeySetRefetchThrottle(Mutex<HashMap<String, Instant>>);

impl KeySetRefetchThrottle {
    /// Whether a refetch of this key set may start now; if so, it counts
    pub(crate) fn admit(&self, jwks_uri: &str, window: Duration) -> bool {
        let Ok(mut last) = self.0.lock() else {
            return false;
        };
        let now = Instant::now();
        last.retain(|_, at| now.duration_since(*at) < window);

        if last.contains_key(jwks_uri) {
            return false;
        }

        last.insert(jwks_uri.to_string(), now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Duration = Duration::from_secs(60);

    #[test]
    fn admits_one_refetch_per_provider_per_window() {
        let throttle = KeySetRefetchThrottle::default();

        assert!(throttle.admit("https://idp-01.example.com/jwks", WINDOW));
        assert!(!throttle.admit("https://idp-01.example.com/jwks", WINDOW));
        assert!(throttle.admit("https://idp-02.example.com/jwks", WINDOW));
    }

    #[test]
    fn admits_again_once_the_window_has_passed() {
        let throttle = KeySetRefetchThrottle::default();

        assert!(throttle.admit("https://idp-01.example.com/jwks", WINDOW));
        assert!(
            throttle.admit("https://idp-01.example.com/jwks", Duration::ZERO)
        );
    }
}
