use super::lock_request::LockRequest;

/// All limits of one request, evaluated together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsumeRequest(Vec<LockRequest>);

impl ConsumeRequest {
    pub fn new(locks: Vec<LockRequest>) -> Self {
        Self(locks)
    }

    pub fn locks(&self) -> &[LockRequest] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
