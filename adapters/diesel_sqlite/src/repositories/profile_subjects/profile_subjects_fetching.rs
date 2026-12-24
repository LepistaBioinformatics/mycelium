use crate::{
    config::SqliteDbPoolProvider,
    schema::{guest_user, guest_user_on_account, owner_on_tenant, user},
    types::uuid_to_text,
};

use async_trait::async_trait;
use diesel::{
    prelude::*,
    r2d2::{ConnectionManager, PooledConnection},
};
use myc_core::domain::{
    dtos::native_error_codes::NativeErrorCodes,
    entities::ProfileSubjectsFetching,
};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};
use shaku::Component;
use std::sync::Arc;
use uuid::Uuid;

type SqlitePooledConnection =
    PooledConnection<ConnectionManager<SqliteConnection>>;

#[derive(Component)]
#[shaku(interface = ProfileSubjectsFetching)]
pub struct ProfileSubjectsFetchingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

impl ProfileSubjectsFetchingSqlDbRepository {
    fn connection(&self) -> Result<SqlitePooledConnection, MappedErrors> {
        self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {e}"))
                .with_code(NativeErrorCodes::MYC00001)
        })
    }
}

fn read_err(e: diesel::result::Error) -> MappedErrors {
    fetching_err(format!("Failed to read profile subjects: {e}"))
}

#[async_trait]
impl ProfileSubjectsFetching for ProfileSubjectsFetchingSqlDbRepository {
    #[tracing::instrument(name = "profile_subjects_of_account", skip_all)]
    async fn emails_of_account(
        &self,
        account_id: Uuid,
    ) -> Result<Vec<String>, MappedErrors> {
        let conn = &mut *self.connection()?;
        let account_id = uuid_to_text(&account_id);
        let mut emails = user::table
            .filter(user::account_id.eq(&account_id))
            .select(user::email)
            .load::<String>(conn)
            .map_err(read_err)?;

        emails.extend(
            guest_user_on_account::table
                .inner_join(guest_user::table)
                .filter(guest_user_on_account::account_id.eq(&account_id))
                .select(guest_user::email)
                .load::<String>(conn)
                .map_err(read_err)?,
        );
        emails.sort();
        emails.dedup();

        Ok(emails)
    }

    #[tracing::instrument(name = "profile_subjects_of_guest_role", skip_all)]
    async fn emails_of_guest_role(
        &self,
        guest_role_id: Uuid,
    ) -> Result<Vec<String>, MappedErrors> {
        guest_user::table
            .filter(guest_user::guest_role_id.eq(uuid_to_text(&guest_role_id)))
            .select(guest_user::email)
            .distinct()
            .order_by(guest_user::email)
            .load::<String>(&mut *self.connection()?)
            .map_err(read_err)
    }

    #[tracing::instrument(name = "profile_subjects_of_tenant_owners", skip_all)]
    async fn emails_of_tenant_owners(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<String>, MappedErrors> {
        owner_on_tenant::table
            .inner_join(user::table)
            .filter(owner_on_tenant::tenant_id.eq(uuid_to_text(&tenant_id)))
            .select(user::email)
            .distinct()
            .order_by(user::email)
            .load::<String>(&mut *self.connection()?)
            .map_err(read_err)
    }

    #[tracing::instrument(name = "profile_subject_of_user", skip_all)]
    async fn email_of_user(
        &self,
        user_id: Uuid,
    ) -> Result<Option<String>, MappedErrors> {
        user::table
            .filter(user::id.eq(uuid_to_text(&user_id)))
            .select(user::email)
            .first::<String>(&mut *self.connection()?)
            .optional()
            .map_err(read_err)
    }

    #[tracing::instrument(name = "profile_subject_of_guest_user", skip_all)]
    async fn email_of_guest_user(
        &self,
        guest_user_id: Uuid,
    ) -> Result<Option<String>, MappedErrors> {
        guest_user::table
            .filter(guest_user::id.eq(uuid_to_text(&guest_user_id)))
            .select(guest_user::email)
            .first::<String>(&mut *self.connection()?)
            .optional()
            .map_err(read_err)
    }

    #[tracing::instrument(name = "profile_subjects_sharing_account", skip_all)]
    async fn emails_sharing_account_with(
        &self,
        emails: &[String],
    ) -> Result<Vec<String>, MappedErrors> {
        let conn = &mut *self.connection()?;
        let account_ids = user::table
            .filter(user::email.eq_any(emails))
            .filter(user::account_id.is_not_null())
            .select(user::account_id.assume_not_null())
            .distinct()
            .load::<String>(conn)
            .map_err(read_err)?;

        let mut sharing = user::table
            .filter(user::account_id.eq_any(account_ids))
            .select(user::email)
            .load::<String>(conn)
            .map_err(read_err)?;

        sharing.extend_from_slice(emails);
        sharing.sort();
        sharing.dedup();

        Ok(sharing)
    }
}
