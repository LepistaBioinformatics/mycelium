/// Key used to HMAC rate limit subjects. Its material is never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct SubjectHashingKey {
    version: u32,
    bytes: [u8; 32],
}

impl SubjectHashingKey {
    pub fn new(version: u32, bytes: [u8; 32]) -> Self {
        Self { version, bytes }
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn bytes(&self) -> &[u8; 32] {
        &self.bytes
    }
}

impl std::fmt::Debug for SubjectHashingKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubjectHashingKey")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}
