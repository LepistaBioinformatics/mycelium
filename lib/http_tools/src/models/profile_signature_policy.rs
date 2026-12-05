use super::invalid_verification_setting;
use crate::settings::PROFILE_SIGNATURE_POLICY_ENV;

use mycelium_base::utils::errors::MappedErrors;

/// Which signatures a downstream requires on a profile
///
/// `Classical` requires the Ed25519 signature and ignores a post-quantum
/// one. `Dual` requires both, each valid on its own: the profile stays
/// authentic as long as either scheme holds. The default is `Classical` so
/// a service can be upgraded before its gateway signs twice; a value that
/// is neither is a configuration error, never the default.
///
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileSignaturePolicy {
    #[default]
    Classical,
    Dual,
}

impl ProfileSignaturePolicy {
    /// Parse `MYC_PROFILE_SIGNATURE_POLICY`, or use the default
    pub fn from_variable(raw: Option<&String>) -> Result<Self, MappedErrors> {
        match raw.map(|value| value.trim()) {
            None | Some("classical") => Ok(Self::Classical),
            Some("dual") => Ok(Self::Dual),
            Some(_) => Err(invalid_verification_setting(
                PROFILE_SIGNATURE_POLICY_ENV,
                "must be classical or dual",
            )),
        }
    }

    pub fn requires_post_quantum(&self) -> bool {
        matches!(self, Self::Dual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(raw: &str) -> Result<ProfileSignaturePolicy, MappedErrors> {
        ProfileSignaturePolicy::from_variable(Some(&raw.to_string()))
    }

    #[test]
    fn absent_variable_keeps_the_classical_policy() {
        let policy = ProfileSignaturePolicy::from_variable(None).unwrap();

        assert_eq!(policy, ProfileSignaturePolicy::Classical);
        assert!(!policy.requires_post_quantum());
    }

    #[test]
    fn reads_the_two_policies() {
        assert_eq!(
            parse("classical").unwrap(),
            ProfileSignaturePolicy::Classical
        );
        assert_eq!(parse(" dual ").unwrap(), ProfileSignaturePolicy::Dual);
        assert!(parse("dual").unwrap().requires_post_quantum());
    }

    #[test]
    fn any_other_value_is_a_configuration_error() {
        for raw in ["", "Dual", "pq", "post-quantum", "off", "true"] {
            let error = parse(raw).unwrap_err();
            assert!(error.has_str_code("MYC00043"), "{raw}");
        }
    }
}
