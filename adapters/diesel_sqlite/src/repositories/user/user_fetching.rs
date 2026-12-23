use super::map_user_row_to_dto;
use crate::{
    config::SqliteDbPoolProvider,
    models::{
        identity_provider::IdentityProvider as IdentityProviderModel,
        user::User as UserModel,
    },
    schema::{identity_provider, user},
    types::uuid_to_text,
};

use async_trait::async_trait;
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{email::Email, native_error_codes::NativeErrorCodes, user::User},
    entities::UserFetching,
};
use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{fetching_err, MappedErrors},
};
use shaku::Component;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = UserFetching)]
pub struct UserFetchingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl UserFetching for UserFetchingSqlDbRepository {
    #[tracing::instrument(name = "get_user_by_email", skip_all)]
    async fn get_user_by_email(
        &self,
        email: Email,
    ) -> Result<FetchResponseKind<User, String>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let result = self.find_by_email(conn, &email)?;

        let Some((user_record, provider_record)) = result else {
            return Ok(FetchResponseKind::NotFound(None));
        };

        Ok(FetchResponseKind::Found(map_user_row_to_dto(
            user_record,
            provider_record,
            true,
        )?))
    }

    #[tracing::instrument(name = "get_user_by_id", skip_all)]
    async fn get_user_by_id(
        &self,
        id: Uuid,
    ) -> Result<FetchResponseKind<User, String>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let result = user::table
            .find(uuid_to_text(&id))
            .inner_join(identity_provider::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .first::<(UserModel, IdentityProviderModel)>(conn)
            .optional()
            .map_err(|e| {
                fetching_err(format!("Failed to fetch user: {}", e))
            })?;

        let Some((user_record, provider_record)) = result else {
            return Ok(FetchResponseKind::NotFound(None));
        };

        Ok(FetchResponseKind::Found(map_user_row_to_dto(
            user_record,
            provider_record,
            true,
        )?))
    }

    #[tracing::instrument(name = "get_not_redacted_user_by_email", skip_all)]
    async fn get_not_redacted_user_by_email(
        &self,
        email: Email,
    ) -> Result<FetchResponseKind<User, String>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let result = self.find_by_email(conn, &email)?;

        let Some((user_record, provider_record)) = result else {
            return Ok(FetchResponseKind::NotFound(None));
        };

        Ok(FetchResponseKind::Found(map_user_row_to_dto(
            user_record,
            provider_record,
            false,
        )?))
    }

    #[tracing::instrument(name = "list_account_users", skip_all)]
    async fn list_account_users(
        &self,
        account_id: Uuid,
    ) -> Result<Vec<User>, MappedErrors> {
        self.account_users(account_id, false)?
            .into_iter()
            .map(|(user, provider)| map_user_row_to_dto(user, provider, true))
            .collect()
    }

    #[tracing::instrument(
        name = "get_not_redacted_principal_of_account",
        skip_all
    )]
    async fn get_not_redacted_principal_of_account(
        &self,
        account_id: Uuid,
    ) -> Result<FetchResponseKind<User, String>, MappedErrors> {
        let Some((user, provider)) =
            self.account_users(account_id, true)?.into_iter().next()
        else {
            return Ok(FetchResponseKind::NotFound(None));
        };

        Ok(FetchResponseKind::Found(map_user_row_to_dto(
            user, provider, false,
        )?))
    }
}

impl UserFetchingSqlDbRepository {
    fn account_users(
        &self,
        account_id: Uuid,
        principal_only: bool,
    ) -> Result<Vec<(UserModel, IdentityProviderModel)>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let mut query = user::table
            .filter(user::account_id.eq(uuid_to_text(&account_id)))
            .order((user::is_principal.desc(), user::created))
            .inner_join(identity_provider::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .into_boxed();

        if principal_only {
            query = query.filter(user::is_principal.eq(true));
        }

        query
            .load::<(UserModel, IdentityProviderModel)>(conn)
            .map_err(|e| {
                fetching_err(format!("Failed to list account users: {}", e))
            })
    }

    fn find_by_email(
        &self,
        conn: &mut diesel::SqliteConnection,
        email: &Email,
    ) -> Result<Option<(UserModel, IdentityProviderModel)>, MappedErrors> {
        user::table
            .filter(user::email.eq(email.email()))
            .order((user::account_id.is_null(), user::created))
            .inner_join(identity_provider::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .first::<(UserModel, IdentityProviderModel)>(conn)
            .optional()
            .map_err(|e| fetching_err(format!("Failed to fetch user: {}", e)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        schema::account, test_support::setup_temp_db,
        types::naive_timestamp_to_text,
    };

    use chrono::{Duration, Utc};

    fn seed_account(conn: &mut SqliteConnection) -> String {
        let account_id = uuid_to_text(&Uuid::new_v4());

        diesel::insert_into(account::table)
            .values((
                account::id.eq(&account_id),
                account::name.eq(&account_id),
                account::slug.eq(&account_id),
                account::created
                    .eq(naive_timestamp_to_text(&Utc::now().naive_utc())),
            ))
            .execute(conn)
            .unwrap();

        account_id
    }

    /// Inserts a user (and its identity provider row) created `age` ago
    fn seed_user(
        conn: &mut SqliteConnection,
        email: &str,
        account_id: Option<&str>,
        age: Duration,
    ) -> QueryResult<String> {
        let user_id = uuid_to_text(&Uuid::new_v4());
        let created = naive_timestamp_to_text(&(Utc::now() - age).naive_utc());

        diesel::insert_into(user::table)
            .values((
                user::id.eq(&user_id),
                user::username.eq("user-01"),
                user::email.eq(email),
                user::first_name.eq("User"),
                user::last_name.eq("One"),
                user::created.eq(created),
                user::account_id.eq(account_id),
            ))
            .execute(conn)?;

        diesel::insert_into(identity_provider::table)
            .values(identity_provider::user_id.eq(&user_id))
            .execute(conn)?;

        Ok(user_id)
    }

    #[test]
    fn an_email_belongs_to_at_most_one_account() {
        let db = setup_temp_db();
        let conn = &mut db.provider.get_pool().get().unwrap();
        let (account_01, account_02) = (seed_account(conn), seed_account(conn));
        let email = "user-01@example.com";

        seed_user(conn, email, None, Duration::zero()).unwrap();
        seed_user(conn, email, None, Duration::zero()).unwrap();
        seed_user(conn, email, Some(&account_01), Duration::zero()).unwrap();

        let error = seed_user(conn, email, Some(&account_02), Duration::zero())
            .unwrap_err()
            .to_string();

        assert!(error.contains("UNIQUE"), "unexpected error: {error}");
    }

    #[tokio::test]
    async fn lookups_by_email_prefer_the_row_with_an_account(
    ) -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let conn = &mut db.provider.get_pool().get().unwrap();
        let account_id = seed_account(conn);
        let email = "user-01@example.com";

        seed_user(conn, email, None, Duration::days(1)).unwrap();
        let user_id =
            seed_user(conn, email, Some(&account_id), Duration::zero())
                .unwrap();

        let fetching = UserFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let email = Email::from_string(email.into())?;

        for response in [
            fetching.get_user_by_email(email.clone()).await?,
            fetching.get_not_redacted_user_by_email(email).await?,
        ] {
            let FetchResponseKind::Found(user) = response else {
                panic!("expected the user to be found");
            };

            assert_eq!(
                user.id.map(|id| uuid_to_text(&id)),
                Some(user_id.clone())
            );
        }

        Ok(())
    }
}
