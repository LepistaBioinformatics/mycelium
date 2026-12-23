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
    profile_cache::ProfileCacheEviction,
};

use myc_core::domain::{
    dtos::{email::Email, profile::Owner},
    entities::ProfileSubjectsFetching,
};
use mycelium_base::utils::errors::MappedErrors;
use shaku::HasComponent;
use uuid::Uuid;

/// The emails whose profile a pending change affects
#[derive(Debug, Default, PartialEq)]
pub(crate) struct AffectedProfiles {
    emails: Vec<String>,
}

impl AffectedProfiles {
    /// One subject; the email is normalized as stored links hold it
    pub(crate) fn of_email(email: String) -> Self {
        Self {
            emails: vec![normalized(email)],
        }
    }

    /// The owners of the caller's profile
    pub(crate) fn of_owners(owners: &[Owner]) -> Self {
        Self {
            emails: owners
                .iter()
                .map(|owner| normalized(owner.email.to_owned()))
                .collect(),
        }
    }

    /// The account's own users and its guests
    pub(crate) async fn of_account(
        sql_module: &SqlAppModule,
        account_id: Uuid,
    ) -> Self {
        collected(subjects(sql_module).emails_of_account(account_id).await)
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
        )
    }

    /// The guest whose flags changed
    ///
    /// Without an email the role has a single guest on the account, whose
    /// email the request does not carry: the guests of the role are
    /// evicted instead, a superset that costs one counter each.
    pub(crate) async fn of_flags_update(
        sql_module: &SqlAppModule,
        guest_email: Option<String>,
        guest_role_id: Uuid,
    ) -> Self {
        let Some(guest_email) = guest_email else {
            return Self::of_guest_role(sql_module, guest_role_id).await;
        };

        Self::of_email(guest_email)
    }

    /// The user, if it exists
    pub(crate) async fn of_user(
        sql_module: &SqlAppModule,
        user_id: Uuid,
    ) -> Self {
        collected_user(subjects(sql_module).email_of_user(user_id).await)
    }

    /// Turn the subjects' cached profiles stale (PCE-03)
    ///
    /// A KV failure is logged by the eviction and never fails the change
    /// (PCE-07).
    pub(crate) async fn evict(&self, eviction: &ProfileCacheEviction) {
        eviction.evict(&self.emails).await;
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
fn collected(emails: Result<Vec<String>, MappedErrors>) -> AffectedProfiles {
    match emails {
        Ok(emails) => AffectedProfiles { emails },
        Err(err) => {
            tracing::error!(%err, "affected profiles not read");
            AffectedProfiles::default()
        }
    }
}

/// A user that no longer exists has no profile to affect
fn collected_user(
    email: Result<Option<String>, MappedErrors>,
) -> AffectedProfiles {
    collected(email.map(|email| email.into_iter().collect()))
}

#[cfg(feature = "federation")]
mod federated {
    use crate::models::active_backend_modules::SqlAppModule;

    use myc_core::{
        domain::dtos::federation::TombstoneReason,
        use_cases::federation::queue_revocations,
    };
    use shaku::HasComponent;

    pub(super) async fn queue(emails: Vec<String>, sql_module: &SqlAppModule) {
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

    #[test]
    fn of_email_normalizes_the_email() {
        let affected = AffectedProfiles::of_email("User@Example.COM".into());

        assert_eq!(affected.emails, vec!["user@example.com".to_string()]);
    }

    #[test]
    fn of_email_keeps_an_unparsable_email() {
        let affected = AffectedProfiles::of_email("not-an-email".into());

        assert_eq!(affected.emails, vec!["not-an-email".to_string()]);
    }

    #[test]
    fn collected_keeps_the_read_emails() {
        let emails = vec!["a@example.com".to_string()];

        assert_eq!(collected(Ok(emails.clone())).emails, emails);
    }

    #[test]
    fn collected_turns_a_lookup_failure_into_no_subjects() {
        let failure = execution_err("lookup failed").as_error::<Vec<String>>();

        assert_eq!(collected(failure), AffectedProfiles::default());
    }

    #[test]
    fn a_missing_user_gives_no_subjects() {
        assert_eq!(collected_user(Ok(None)), AffectedProfiles::default());
    }

    #[test]
    fn an_existing_user_gives_its_email() {
        let affected = collected_user(Ok(Some("a@example.com".into())));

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
    }
}
