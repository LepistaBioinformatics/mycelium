const DEFAULT: u32 = 512 * 1024;
const CEILING: u32 = 4 * 1024 * 1024;

/// The largest body a JSON-RPC route reads: 1 byte to 4 MiB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxBodyBytes(u32);

impl MaxBodyBytes {
    pub fn value(&self) -> usize {
        self.0 as usize
    }
}

impl Default for MaxBodyBytes {
    fn default() -> Self {
        Self(DEFAULT)
    }
}

impl TryFrom<u32> for MaxBodyBytes {
    type Error = String;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        if value == 0 || value > CEILING {
            return Err(format!(
                "`maxBodyBytes` must be between 1 and {CEILING}"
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
        assert_eq!(MaxBodyBytes::default().value(), 524_288);
        assert!(MaxBodyBytes::try_from(0).is_err());
        assert!(MaxBodyBytes::try_from(1).is_ok());
        assert!(MaxBodyBytes::try_from(CEILING).is_ok());
        assert!(MaxBodyBytes::try_from(CEILING + 1).is_err());
    }
}
