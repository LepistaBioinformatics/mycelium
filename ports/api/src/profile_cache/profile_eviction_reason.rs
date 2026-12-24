/// The kind of change that turned users' cached profiles stale
///
/// Carried as the `reason` label of the eviction counters; it names the
/// mutation group, never a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileEvictionReason {
    /// An account changed: its own users and its guests
    Account,
    /// A guest was invited, uninvited or accepted an invitation
    Guest,
    /// A guest's per-license flags changed
    GuestFlags,
    /// A guest role changed: the guests holding it
    GuestRole,
    /// A tenant changed: the users owning it
    Tenant,
    /// A tenant owner was added or removed
    TenantOwner,
    /// A user became the principal of its account
    PrincipalUpgrade,
    /// An address was added to, removed from or made the principal of an
    /// account: every address of that account
    AccountEmails,
}

impl ProfileEvictionReason {
    /// The value of the `reason` label
    pub(crate) fn as_label(&self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Guest => "guest",
            Self::GuestFlags => "guest_flags",
            Self::GuestRole => "guest_role",
            Self::Tenant => "tenant",
            Self::TenantOwner => "tenant_owner",
            Self::PrincipalUpgrade => "principal_upgrade",
            Self::AccountEmails => "account_emails",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_has_its_snake_case_label() {
        let labels = [
            (ProfileEvictionReason::Account, "account"),
            (ProfileEvictionReason::Guest, "guest"),
            (ProfileEvictionReason::GuestFlags, "guest_flags"),
            (ProfileEvictionReason::GuestRole, "guest_role"),
            (ProfileEvictionReason::Tenant, "tenant"),
            (ProfileEvictionReason::TenantOwner, "tenant_owner"),
            (ProfileEvictionReason::PrincipalUpgrade, "principal_upgrade"),
            (ProfileEvictionReason::AccountEmails, "account_emails"),
        ];

        for (reason, label) in labels {
            assert_eq!(reason.as_label(), label);
        }
    }
}
