use crate::{
    models::config::DbPoolProvider,
    schema::{
        guest_user as guest_model, guest_user_on_account as guest_on_model,
        owner_on_tenant as owner_model, user as user_model,
    },
};

use async_trait::async_trait;
use diesel::{
    prelude::*,
    r2d2::{ConnectionManager, PooledConnection},
};
use myc_core::domain::entities::ProfileSubjectsFetching;
use mycelium_base::utils::errors::{fetching_err, MappedErrors};
use shaku::Component;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = ProfileSubjectsFetching)]
pub struct ProfileSubjectsFetchingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
}

impl ProfileSubjectsFetchingSqlDbRepository {
    fn connection(
        &self,
    ) -> Result<PooledConnection<ConnectionManager<PgConnection>>, MappedErrors>
    {
        self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {e}"))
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
        let mut emails = user_model::table
            .filter(user_model::account_id.eq(account_id))
            .select(user_model::email)
            .load::<String>(conn)
            .map_err(read_err)?;

        emails.extend(
            guest_on_model::table
                .inner_join(guest_model::table)
                .filter(guest_on_model::account_id.eq(account_id))
                .select(guest_model::email)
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
        guest_model::table
            .filter(guest_model::guest_role_id.eq(guest_role_id))
            .select(guest_model::email)
            .distinct()
            .load::<String>(&mut *self.connection()?)
            .map_err(read_err)
    }

    #[tracing::instrument(name = "profile_subjects_of_tenant_owners", skip_all)]
    async fn emails_of_tenant_owners(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<String>, MappedErrors> {
        owner_model::table
            .inner_join(user_model::table)
            .filter(owner_model::tenant_id.eq(tenant_id))
            .select(user_model::email)
            .distinct()
            .order_by(user_model::email)
            .load::<String>(&mut *self.connection()?)
            .map_err(read_err)
    }

    #[tracing::instrument(name = "profile_subject_of_user", skip_all)]
    async fn email_of_user(
        &self,
        user_id: Uuid,
    ) -> Result<Option<String>, MappedErrors> {
        user_model::table
            .filter(user_model::id.eq(user_id))
            .select(user_model::email)
            .first::<String>(&mut *self.connection()?)
            .optional()
            .map_err(read_err)
    }

    #[tracing::instrument(name = "profile_subject_of_guest_user", skip_all)]
    async fn email_of_guest_user(
        &self,
        guest_user_id: Uuid,
    ) -> Result<Option<String>, MappedErrors> {
        guest_model::table
            .filter(guest_model::id.eq(guest_user_id))
            .select(guest_model::email)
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
        let account_ids = user_model::table
            .filter(user_model::email.eq_any(emails))
            .filter(user_model::account_id.is_not_null())
            .select(user_model::account_id.assume_not_null())
            .distinct()
            .load::<Uuid>(conn)
            .map_err(read_err)?;

        let mut sharing = user_model::table
            .filter(user_model::account_id.eq_any(account_ids))
            .select(user_model::email)
            .load::<String>(conn)
            .map_err(read_err)?;

        sharing.extend_from_slice(emails);
        sharing.sort();
        sharing.dedup();

        Ok(sharing)
    }
}
