const DEFAULT: u32 = 50;
const CEILING: u32 = 1000;

/// The most calls one batch may carry: 1 to 1000.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxBatchSize(u32);

impl MaxBatchSize {
    pub fn value(&self) -> u32 {
        self.0
    }
}

impl Default for MaxBatchSize {
    fn default() -> Self {
        Self(DEFAULT)
    }
}

impl TryFrom<u32> for MaxBatchSize {
    type Error = String;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        if value == 0 || value > CEILING {
            return Err(format!(
                "`maxBatchSize` must be between 1 and {CEILING}"
            ));
        }

        Ok(Self(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_range_and_nothing_else() {
        assert_eq!(MaxBatchSize::default().value(), 50);
        assert!(MaxBatchSize::try_from(0).is_err());
        assert!(MaxBatchSize::try_from(1).is_ok());
        assert!(MaxBatchSize::try_from(CEILING).is_ok());
        assert!(MaxBatchSize::try_from(CEILING + 1).is_err());
    }
}
