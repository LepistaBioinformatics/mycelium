use super::applicable_limit::ApplicableLimit;

/// The limits that apply to one request (zero to two in practice).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplicableLimits(Vec<ApplicableLimit>);

impl ApplicableLimits {
    pub fn new(limits: Vec<ApplicableLimit>) -> Self {
        Self(limits)
    }

    pub fn iter(&self) -> impl Iterator<Item = &ApplicableLimit> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
