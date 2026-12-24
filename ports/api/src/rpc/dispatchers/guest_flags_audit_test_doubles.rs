//! In-process doubles of the storage ports a guest flags update resolves
//! from the app module, so the dispatcher tests see the audit events it
//! records without a database, in every build mode. The pool provider is
//! replaced by one that fails the test if anything asks it for a connection.

use crate::models::active_backend_modules::SqlAppModule;

use async_trait::async_trait;
use myc_core::domain::{
    dtos::{
        account::{Account, VerboseStatus},
        account_type::AccountType,
        email::Email,
        guest_flags_change::{GuestFlags, GuestFlagsChange},
        guest_flags_etag::GuestFlagsEtag,
        guest_flags_transition::GuestFlagsTransition,
        guest_user_on_account::GuestUserOnAccount,
        related_accounts::RelatedAccounts,
        resource_audit_log::NewResourceAuditLogEvent,
        telegram::TelegramUserId,
    },
    entities::{
        AccountFetching, GuestUserOnAccountFetching,
        GuestUserOnAccountUpdating, ResourceAuditLogRegistration,
    },
};
use mycelium_base::{
    entities::{
        FetchManyResponseKind, FetchResponseKind, UpdatingResponseKind,
    },
    utils::errors::MappedErrors,
};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// One verified subscription account with one guest, and the audit events
/// recorded while it is changed
#[derive(Clone)]
pub(super) struct StoredGuest {
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub guest_user_id: Uuid,
    pub flags: GuestFlags,
    pub audit_events: Arc<Mutex<Vec<NewResourceAuditLogEvent>>>,
}

impl StoredGuest {
    pub(super) fn with_flags(flags: GuestFlags) -> Self {
        Self {
            tenant_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            guest_user_id: Uuid::new_v4(),
            flags,
            audit_events: Arc::new(Mutex::new(vec![])),
        }
    }

    pub(super) fn audit_events(&self) -> Vec<NewResourceAuditLogEvent> {
        self.audit_events.lock().unwrap().clone()
    }

    fn guest(&self, flags: &GuestFlags) -> GuestUserOnAccount {
        GuestUserOnAccount {
            guest_user_id: self.guest_user_id,
            account_id: self.account_id,
            created: chrono::Local::now(),
            permit_flags: flags.permit.to_owned(),
            deny_flags: flags.deny.to_owned(),
        }
    }
}

// ? ---------------------------------------------------------------------------
// ? Module
// ? ---------------------------------------------------------------------------

pub(super) fn sql_module(stored: StoredGuest) -> SqlAppModule {
    let builder = with_unused_pool(SqlAppModule::builder())
        .with_component_override::<dyn AccountFetching>(Box::new(
            stored.clone(),
        ))
        .with_component_override::<dyn GuestUserOnAccountFetching>(Box::new(
            stored.clone(),
        ))
        .with_component_override::<dyn GuestUserOnAccountUpdating>(Box::new(
            stored.clone(),
        ));

    with_federation_links(builder)
        .with_component_override::<dyn ResourceAuditLogRegistration>(Box::new(
            stored,
        ))
        .build()
}

#[cfg(any(feature = "full", feature = "postgres-only"))]
mod pool {
    use myc_diesel::models::config::{DbPool, DbPoolProvider};

    pub(super) struct UnusedPool;

    impl DbPoolProvider for UnusedPool {
        fn get_pool(&self) -> DbPool {
            unreachable!("the guest flags tests never open a connection")
        }
    }
}

#[cfg(any(feature = "full", feature = "postgres-only"))]
fn with_unused_pool(
    builder: shaku::ModuleBuilder<SqlAppModule>,
) -> shaku::ModuleBuilder<SqlAppModule> {
    builder.with_component_override::<dyn myc_diesel::models::config::DbPoolProvider>(
        Box::new(pool::UnusedPool),
    )
}

#[cfg(feature = "standalone")]
mod pool {
    use myc_diesel_sqlite::config::{SqliteDbPool, SqliteDbPoolProvider};

    pub(super) struct UnusedPool;

    impl SqliteDbPoolProvider for UnusedPool {
        fn get_pool(&self) -> SqliteDbPool {
            unreachable!("the guest flags tests never open a connection")
        }
    }
}

#[cfg(feature = "standalone")]
fn with_unused_pool(
    builder: shaku::ModuleBuilder<SqlAppModule>,
) -> shaku::ModuleBuilder<SqlAppModule> {
    builder.with_component_override::<dyn myc_diesel_sqlite::config::SqliteDbPoolProvider>(
        Box::new(pool::UnusedPool),
    )
}

/// The guest has no federated links, so no revocation is queued; the guest's
/// address shares no account
#[cfg(feature = "federation")]
fn with_federation_links(
    builder: shaku::ModuleBuilder<SqlAppModule>,
) -> shaku::ModuleBuilder<SqlAppModule> {
    builder
        .with_component_override::<dyn myc_core::domain::entities::IdentityLinkRead>(
            Box::new(federation::NoLinks),
        )
        .with_component_override::<
            dyn myc_core::domain::entities::ProfileSubjectsFetching,
        >(Box::new(federation::NoSharedAccount))
}

#[cfg(not(feature = "federation"))]
fn with_federation_links(
    builder: shaku::ModuleBuilder<SqlAppModule>,
) -> shaku::ModuleBuilder<SqlAppModule> {
    builder
}

#[cfg(feature = "federation")]
mod federation {
    use async_trait::async_trait;
    use myc_core::domain::{
        dtos::federation::{IdentityLink, SubjectRef},
        entities::{IdentityLinkRead, ProfileSubjectsFetching},
    };
    use mycelium_base::{
        entities::FetchResponseKind, utils::errors::MappedErrors,
    };
    use uuid::Uuid;

    pub(super) struct NoLinks;

    #[async_trait]
    impl IdentityLinkRead for NoLinks {
        async fn get(
            &self,
            _: Uuid,
        ) -> Result<FetchResponseKind<IdentityLink, Uuid>, MappedErrors>
        {
            unreachable!()
        }

        async fn find_live(
            &self,
            _: Uuid,
            _: Uuid,
        ) -> Result<FetchResponseKind<IdentityLink, Uuid>, MappedErrors>
        {
            unreachable!()
        }

        async fn find_by_local_ref(
            &self,
            _: Uuid,
            _: SubjectRef,
        ) -> Result<FetchResponseKind<IdentityLink, SubjectRef>, MappedErrors>
        {
            unreachable!()
        }

        async fn list(
            &self,
            _: Option<Uuid>,
        ) -> Result<Vec<IdentityLink>, MappedErrors> {
            unreachable!()
        }

        async fn list_active_by_emails(
            &self,
            _: &[String],
        ) -> Result<Vec<IdentityLink>, MappedErrors> {
            Ok(vec![])
        }
    }

    pub(super) struct NoSharedAccount;

    #[async_trait]
    impl ProfileSubjectsFetching for NoSharedAccount {
        async fn emails_of_account(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            unreachable!()
        }

        async fn emails_of_guest_role(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            unreachable!()
        }

        async fn emails_of_tenant_owners(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            unreachable!()
        }

        async fn email_of_user(
            &self,
            _: Uuid,
        ) -> Result<Option<String>, MappedErrors> {
            unreachable!()
        }

        async fn email_of_guest_user(
            &self,
            _: Uuid,
        ) -> Result<Option<String>, MappedErrors> {
            unreachable!()
        }

        async fn emails_sharing_account_with(
            &self,
            emails: &[String],
        ) -> Result<Vec<String>, MappedErrors> {
            Ok(emails.to_vec())
        }
    }
}

// ? ---------------------------------------------------------------------------
// ? Ports
// ? ---------------------------------------------------------------------------

#[async_trait]
impl AccountFetching for StoredGuest {
    async fn get(
        &self,
        _: Uuid,
        _: RelatedAccounts,
    ) -> Result<FetchResponseKind<Account, Uuid>, MappedErrors> {
        let mut account = Account::new_subscription_account(
            "Subscription Account".to_string(),
            self.tenant_id,
            None,
        );
        account.id = Some(self.account_id);
        account.verbose_status = Some(VerboseStatus::Verified);

        Ok(FetchResponseKind::Found(account))
    }

    async fn list(
        &self,
        _: RelatedAccounts,
        _: Option<String>,
        _: Option<bool>,
        _: Option<bool>,
        _: Option<bool>,
        _: Option<bool>,
        _: Option<bool>,
        _: Option<Uuid>,
        _: Option<String>,
        _: Option<Uuid>,
        _: AccountType,
        _: Option<i32>,
        _: Option<i32>,
    ) -> Result<FetchManyResponseKind<Account>, MappedErrors> {
        unreachable!()
    }

    async fn get_by_telegram_id(
        &self,
        _: TelegramUserId,
    ) -> Result<FetchResponseKind<Account, i64>, MappedErrors> {
        unreachable!()
    }
}

#[async_trait]
impl GuestUserOnAccountFetching for StoredGuest {
    async fn list_by_guest_role_id(
        &self,
        _: Uuid,
        _: Uuid,
    ) -> Result<FetchManyResponseKind<GuestUserOnAccount>, MappedErrors> {
        unreachable!()
    }

    async fn get_by_guest_email(
        &self,
        _: Email,
        _: Uuid,
        _: Uuid,
    ) -> Result<FetchResponseKind<GuestUserOnAccount, String>, MappedErrors>
    {
        Ok(FetchResponseKind::Found(self.guest(&self.flags)))
    }
}

#[async_trait]
impl GuestUserOnAccountUpdating for StoredGuest {
    async fn accept_invitation(
        &self,
        _: Vec<Email>,
        _: Uuid,
        _: Uuid,
    ) -> Result<UpdatingResponseKind<Uuid>, MappedErrors> {
        unreachable!()
    }

    async fn update(
        &self,
        _: GuestUserOnAccount,
    ) -> Result<UpdatingResponseKind<GuestUserOnAccount>, MappedErrors> {
        unreachable!()
    }

    async fn change_flags(
        &self,
        _: Uuid,
        _: Uuid,
        change: GuestFlagsChange,
        expected_etag: Option<GuestFlagsEtag>,
    ) -> Result<UpdatingResponseKind<GuestFlagsTransition>, MappedErrors> {
        if !GuestFlagsEtag::admits(expected_etag.as_ref(), &self.flags) {
            return Err(GuestFlagsEtag::stale_error());
        }

        let changed = change.apply_to(&self.flags);

        if changed == self.flags {
            return Ok(UpdatingResponseKind::NotUpdated(
                GuestFlagsTransition::unchanged(self.guest(&self.flags)),
                "Guest flags unchanged".to_string(),
            ));
        }

        Ok(UpdatingResponseKind::Updated(GuestFlagsTransition {
            previous: self.flags.to_owned(),
            guest: self.guest(&changed),
        }))
    }
}

#[async_trait]
impl ResourceAuditLogRegistration for StoredGuest {
    async fn create(
        &self,
        event: NewResourceAuditLogEvent,
    ) -> Result<(), MappedErrors> {
        self.audit_events.lock().unwrap().push(event);

        Ok(())
    }
}
