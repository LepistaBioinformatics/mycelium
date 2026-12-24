//! The users whose resolved profile a local change affects (PCE-06, FED-22)
//!
//! Collect the subjects *before* the change runs (a deletion takes them
//! away), run it, and act only when it succeeded: evict their cached
//! profiles and, at the sites that revoke access, queue a tombstone for the
//! linked federated peers. The federation dispatcher pushes the queued
//! tombstones. Without the `federation` feature the queue is a no-op; the
//! eviction runs in every build mode.

use crate::{
    models::active_backend_modules::SqlAppModule,
    profile_cache::{ProfileCacheEviction, ProfileEvictionReason},
};

use myc_core::domain::{
    dtos::{email::Email, profile::Owner},
    entities::ProfileSubjectsFetching,
};
use mycelium_base::utils::errors::MappedErrors;
use shaku::HasComponent;
use uuid::Uuid;

/// The emails whose profile a pending change affects, and the kind of
/// change, which labels the eviction counters
#[derive(Debug, PartialEq)]
pub(crate) struct AffectedProfiles {
    emails: Vec<String>,
    reason: ProfileEvictionReason,
}

impl AffectedProfiles {
    /// The user invited to, or uninvited from, an account
    pub(crate) fn of_guest(email: String) -> Self {
        Self::of_one(email, ProfileEvictionReason::Guest)
    }

    /// The guest whose per-license flags changed
    pub(crate) fn of_guest_flags(email: String) -> Self {
        Self::of_one(email, ProfileEvictionReason::GuestFlags)
    }

    /// The user made, or no longer, an owner of the tenant
    pub(crate) fn of_tenant_owner(email: String) -> Self {
        Self::of_one(email, ProfileEvictionReason::TenantOwner)
    }

    /// The user just made the active principal of its account
    pub(crate) fn of_principal_upgrade(email: String) -> Self {
        Self::of_one(email, ProfileEvictionReason::PrincipalUpgrade)
    }

    /// The owners of the caller's profile, after a guest change of their own
    pub(crate) fn of_owners(owners: &[Owner]) -> Self {
        Self {
            emails: owners
                .iter()
                .map(|owner| normalized(owner.email.to_owned()))
                .collect(),
            reason: ProfileEvictionReason::Guest,
        }
    }

    /// One subject; the email is normalized as stored links hold it
    fn of_one(email: String, reason: ProfileEvictionReason) -> Self {
        Self {
            emails: vec![normalized(email)],
            reason,
        }
    }

    /// The account's own users and its guests
    pub(crate) async fn of_account(
        sql_module: &SqlAppModule,
        account_id: Uuid,
    ) -> Self {
        collected(
            subjects(sql_module).emails_of_account(account_id).await,
            ProfileEvictionReason::Account,
        )
    }

    /// Every address of the account, before one is added, removed or made
    /// the principal; read before the change so a removed one is included
    pub(crate) async fn of_account_emails(
        sql_module: &SqlAppModule,
        account_id: Uuid,
    ) -> Self {
        collected(
            subjects(sql_module).emails_of_account(account_id).await,
            ProfileEvictionReason::AccountEmails,
        )
    }

    /// The guests holding the role
    pub(crate) async fn of_guest_role(
        sql_module: &SqlAppModule,
        guest_role_id: Uuid,
    ) -> Self {
        collected(
            subjects(sql_module)
                .emails_of_guest_role(guest_role_id)
                .await,
            ProfileEvictionReason::GuestRole,
        )
    }

    /// The users owning the tenant
    pub(crate) async fn of_tenant_owners(
        sql_module: &SqlAppModule,
        tenant_id: Uuid,
    ) -> Self {
        collected(
            subjects(sql_module)
                .emails_of_tenant_owners(tenant_id)
                .await,
            ProfileEvictionReason::Tenant,
        )
    }

    /// The user, if it exists
    pub(crate) async fn of_user(
        sql_module: &SqlAppModule,
        user_id: Uuid,
    ) -> Self {
        collected_user(
            subjects(sql_module).email_of_user(user_id).await,
            ProfileEvictionReason::TenantOwner,
        )
    }

    /// Turn the subjects' cached profiles stale (PCE-03)
    ///
    /// A KV failure is logged by the eviction and never fails the change
    /// (PCE-07).
    pub(crate) async fn evict(&self, eviction: &ProfileCacheEviction) {
        eviction.evict(&self.emails, self.reason).await;
    }

    /// Evict through the handle the caller found, if any
    ///
    /// A missing handle leaves the cached profiles to expire with
    /// `profileTtl`; the change itself already succeeded.
    pub(crate) async fn evict_if_registered(
        &self,
        eviction: Option<&ProfileCacheEviction>,
    ) {
        let Some(eviction) = eviction else {
            tracing::warn!(
                stage = "identity.profile.cache",
                outcome = "skipped",
                "No profile cache registered; cached profiles not evicted"
            );

            return;
        };

        self.evict(eviction).await;
    }

    /// Queue a tombstone for every peer linked with these subjects
    pub(crate) async fn queue_federated_revocation(
        self,
        sql_module: &SqlAppModule,
    ) {
        #[cfg(feature = "federation")]
        federated::queue(self.emails, sql_module).await;

        #[cfg(not(feature = "federation"))]
        let _ = sql_module;
    }
}

fn normalized(email: String) -> String {
    Email::from_string(email.clone())
        .map(|email| email.email())
        .unwrap_or(email)
}

fn subjects(sql_module: &SqlAppModule) -> &dyn ProfileSubjectsFetching {
    sql_module.resolve_ref()
}

/// A lookup failure only loses the follow-up actions, never the change
fn collected(
    emails: Result<Vec<String>, MappedErrors>,
    reason: ProfileEvictionReason,
) -> AffectedProfiles {
    let emails = emails.unwrap_or_else(|err| {
        tracing::error!(%err, "affected profiles not read");
        Vec::new()
    });

    AffectedProfiles { emails, reason }
}

/// A user that no longer exists has no profile to affect
fn collected_user(
    email: Result<Option<String>, MappedErrors>,
    reason: ProfileEvictionReason,
) -> AffectedProfiles {
    collected(email.map(|email| email.into_iter().collect()), reason)
}

#[cfg(feature = "federation")]
mod federated {
    use crate::{
        models::active_backend_modules::SqlAppModule,
        profile_cache::emails_sharing_account_with,
    };

    use myc_core::{
        domain::dtos::federation::TombstoneReason,
        use_cases::federation::queue_revocations,
    };
    use shaku::HasComponent;

    /// A grant change reaches every address of the affected accounts, as
    /// the profile of each address carries the grants of all of them
    pub(super) async fn queue(emails: Vec<String>, sql_module: &SqlAppModule) {
        if emails.is_empty() {
            return;
        }

        let emails =
            emails_sharing_account_with(sql_module.resolve_ref(), &emails)
                .await;

        if let Err(err) = queue_revocations(
            &emails,
            TombstoneReason::GrantsChanged,
            Box::new(sql_module.resolve_ref()),
            Box::new(sql_module.resolve_ref()),
        )
        .await
        {
            tracing::error!(%err, "revocations not queued");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mycelium_base::utils::errors::execution_err;

    const REASON: ProfileEvictionReason = ProfileEvictionReason::Account;

    fn nobody() -> AffectedProfiles {
        AffectedProfiles {
            emails: Vec::new(),
            reason: REASON,
        }
    }

    #[test]
    fn a_single_subject_is_normalized() {
        let affected = AffectedProfiles::of_guest("User@Example.COM".into());

        assert_eq!(affected.emails, vec!["user@example.com".to_string()]);
    }

    #[test]
    fn a_single_subject_keeps_an_unparsable_email() {
        let affected = AffectedProfiles::of_guest("not-an-email".into());

        assert_eq!(affected.emails, vec!["not-an-email".to_string()]);
    }

    #[test]
    fn every_single_subject_constructor_names_its_reason() {
        let email = || "a@example.com".to_string();

        assert_eq!(
            AffectedProfiles::of_guest(email()).reason,
            ProfileEvictionReason::Guest
        );
        assert_eq!(
            AffectedProfiles::of_guest_flags(email()).reason,
            ProfileEvictionReason::GuestFlags
        );
        assert_eq!(
            AffectedProfiles::of_tenant_owner(email()).reason,
            ProfileEvictionReason::TenantOwner
        );
        assert_eq!(
            AffectedProfiles::of_principal_upgrade(email()).reason,
            ProfileEvictionReason::PrincipalUpgrade
        );
    }

    #[test]
    fn collected_keeps_the_read_emails_and_the_reason() {
        let emails = vec!["a@example.com".to_string()];

        let affected = collected(Ok(emails.clone()), REASON);

        assert_eq!(affected.emails, emails);
        assert_eq!(affected.reason, REASON);
    }

    #[test]
    fn collected_turns_a_lookup_failure_into_no_subjects() {
        let failure = execution_err("lookup failed").as_error::<Vec<String>>();

        assert_eq!(collected(failure, REASON), nobody());
    }

    #[test]
    fn a_missing_user_gives_no_subjects() {
        assert_eq!(collected_user(Ok(None), REASON), nobody());
    }

    #[test]
    fn an_existing_user_gives_its_email() {
        let affected = collected_user(Ok(Some("a@example.com".into())), REASON);

        assert_eq!(affected.emails, vec!["a@example.com".to_string()]);
    }

    fn owner(email: &str) -> Owner {
        Owner {
            id: Uuid::nil(),
            email: email.to_string(),
            first_name: None,
            last_name: None,
            username: None,
            is_principal: true,
        }
    }

    #[test]
    fn of_owners_normalizes_every_owner_email() {
        let owners = vec![owner("First@Example.com"), owner("b@example.com")];

        let affected = AffectedProfiles::of_owners(&owners);

        assert_eq!(
            affected.emails,
            vec!["first@example.com".to_string(), "b@example.com".to_string()]
        );
        assert_eq!(affected.reason, ProfileEvictionReason::Guest);
    }
}
