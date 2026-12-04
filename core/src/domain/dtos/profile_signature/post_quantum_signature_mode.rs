use serde::{Deserialize, Serialize};

/// Whether the gateway adds post-quantum signatures to what it signs
///
/// `Off` keeps the wire exactly as before: Ed25519 only. `Dual` signs every
/// profile and federation message twice -- Ed25519 and ML-DSA-65 -- and
/// publishes both public keys; a verifier that requires both stays safe as
/// long as either scheme holds. The default is `Off` so that a gateway can
/// be upgraded before its verifiers are.
///
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum PostQuantumSignatureMode {
    #[default]
    Off,
    Dual,
}

impl PostQuantumSignatureMode {
    pub fn is_dual(&self) -> bool {
        matches!(self, Self::Dual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn reads_the_two_modes_and_defaults_to_off() {
        let read = |raw: &str| {
            from_value::<PostQuantumSignatureMode>(json!(raw)).unwrap()
        };

        assert_eq!(read("off"), PostQuantumSignatureMode::Off);
        assert_eq!(read("dual"), PostQuantumSignatureMode::Dual);
        assert_eq!(
            PostQuantumSignatureMode::default(),
            PostQuantumSignatureMode::Off
        );
        assert!(read("dual").is_dual());
        assert!(!read("off").is_dual());
    }

    #[test]
    fn refuses_any_other_value() {
        for raw in ["", "on", "Dual", "DUAL", "pq", "true"] {
            assert!(
                from_value::<PostQuantumSignatureMode>(json!(raw)).is_err(),
                "{raw}"
            );
        }
    }
}
