use crate::domain::dtos::account_type::AccountType;

use serde::{Deserialize, Serialize};

/// `[auth.totp]` — which account types must hold a verified TOTP to log in.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TotpPolicyConfig {
    #[serde(default)]
    pub required_for: TotpRequiredAccountTypes,
}

impl TotpPolicyConfig {
    /// True when an account of `account_type` must use TOTP.
    pub fn covers(&self, account_type: &AccountType) -> bool {
        self.required_for.covers(account_type)
    }

    /// True when no account type is subject to the policy.
    pub fn is_empty(&self) -> bool {
        self.required_for.0.is_empty()
    }
}

/// Account types listed in `requiredFor`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TotpRequiredAccountTypes(pub Vec<TotpRequiredAccountType>);

impl TotpRequiredAccountTypes {
    fn covers(&self, account_type: &AccountType) -> bool {
        self.0.iter().any(|required| required.covers(account_type))
    }
}

/// `"manager"` also covers staff: staff accounts hold manager privileges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TotpRequiredAccountType {
    Staff,
    Manager,
}

impl TotpRequiredAccountType {
    fn covers(&self, account_type: &AccountType) -> bool {
        match self {
            Self::Staff => matches!(account_type, AccountType::Staff),
            Self::Manager => matches!(
                account_type,
                AccountType::Manager | AccountType::Staff
            ),
        }
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn policy(toml_source: &str) -> TotpPolicyConfig {
        toml::from_str(toml_source).unwrap()
    }

    fn tenant_manager() -> AccountType {
        AccountType::TenantManager {
            tenant_id: Uuid::new_v4(),
        }
    }

    #[test]
    fn totp_policy_absent_required_for_is_empty() {
        let config = policy("");

        assert!(config.is_empty());
        assert!(!config.covers(&AccountType::Staff));
        assert!(!config.covers(&AccountType::Manager));
    }

    #[test]
    fn totp_policy_staff_covers_staff_only() {
        let config = policy(r#"requiredFor = ["staff"]"#);

        assert!(config.covers(&AccountType::Staff));
        assert!(!config.covers(&AccountType::Manager));
        assert!(!config.covers(&AccountType::User));
        assert!(!config.covers(&tenant_manager()));
    }

    #[test]
    fn totp_policy_manager_covers_manager_and_staff() {
        let config = policy(r#"requiredFor = ["manager"]"#);

        assert!(config.covers(&AccountType::Manager));
        assert!(config.covers(&AccountType::Staff));
        assert!(!config.covers(&AccountType::User));
    }

    #[test]
    fn totp_policy_never_covers_tenant_manager() {
        let config = policy(r#"requiredFor = ["staff", "manager"]"#);

        assert!(!config.covers(&tenant_manager()));
    }

    #[test]
    fn totp_policy_rejects_unknown_account_type() {
        let parsed =
            toml::from_str::<TotpPolicyConfig>(r#"requiredFor = ["user"]"#);

        assert!(parsed.is_err());
    }

    #[test]
    fn totp_policy_rejects_unknown_field() {
        let parsed = toml::from_str::<TotpPolicyConfig>(r#"requiredFr = []"#);

        assert!(parsed.is_err());
    }
}
