use rand::{rngs::OsRng, RngCore};
use std::fmt;
use subtle::ConstantTimeEq;

const PROOF_BYTES: usize = 32;

/// Per-boot secret that tells the gateway's own MCP handler apart from a
/// client forging the loopback headers. Valid only in this process.
#[derive(Clone)]
pub(crate) struct McpLoopbackProof([u8; PROOF_BYTES]);

impl McpLoopbackProof {
    pub(crate) fn generate() -> Self {
        let mut bytes = [0u8; PROOF_BYTES];
        OsRng.fill_bytes(&mut bytes);

        Self(bytes)
    }

    pub(crate) fn header_value(&self) -> String {
        hex::encode(self.0)
    }

    /// Compares in constant time, so a wrong proof leaks no prefix.
    pub(crate) fn matches(&self, presented: &str) -> bool {
        let expected = self.header_value();

        expected.as_bytes().ct_eq(presented.as_bytes()).into()
    }
}

impl fmt::Debug for McpLoopbackProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("McpLoopbackProof(<redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_its_own_value() {
        let proof = McpLoopbackProof::generate();
        let other = McpLoopbackProof::generate();

        assert!(proof.matches(&proof.header_value()));
        assert!(!proof.matches(&other.header_value()));
        assert!(!proof.matches("short"));
        assert!(!proof.matches(""));
    }

    #[test]
    fn debug_never_prints_the_secret() {
        let proof = McpLoopbackProof::generate();

        assert!(!format!("{proof:?}").contains(&proof.header_value()));
    }
}
