use super::attach_secondary_user::attach_secondary_user;
use crate::{
    models::{
        config::DbPoolProvider,
        identity_provider::IdentityProvider as IdentityProviderModel,
        user::User as UserModel,
    },
    schema::{
        identity_provider as identity_provider_model, user as user_model,
    },
};

use async_trait::async_trait;
use chrono::Local;
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{
        email::Email,
        native_error_codes::NativeErrorCodes,
        secondary_user_attachment::SecondaryUserAttachment,
        user::{Provider, User},
    },
    entities::UserRegistration,
};
use mycelium_base::{
    dtos::Parent,
    entities::GetOrCreateResponseKind,
    utils::errors::{creation_err, MappedErrors},
};
use shaku::Component;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = UserRegistration)]
pub struct UserRegistrationSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
}

#[async_trait]
impl UserRegistration for UserRegistrationSqlDbRepository {
    #[tracing::instrument(name = "get_or_create_user", skip_all)]
    async fn get_or_create(
        &self,
        user: User,
    ) -> Result<GetOrCreateResponseKind<User>, MappedErrors> {
        let provider = user.provider().ok_or_else(|| {
            creation_err("Provider is required to create a user")
                .with_code(NativeErrorCodes::MYC00002)
        })?;

        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            creation_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        // Check if user exists
        let existing_user = user_model::table
            .filter(user_model::email.eq(user.email.email()))
            .order((user_model::account_id.is_null(), user_model::created))
            .select(UserModel::as_select())
            .first::<UserModel>(conn)
            .optional()
            .map_err(|e| {
                creation_err(format!("Failed to check user: {}", e))
            })?;

        if let Some(record) = existing_user {
            tracing::info!("User already exists: {record:?}");

            return Ok(GetOrCreateResponseKind::NotCreated(
                User::new(
                    Some(record.id),
                    record.username,
                    Email::from_string(record.email)?,
                    Some(record.first_name),
                    Some(record.last_name),
                    record.is_active,
                    record.created.and_local_timezone(Local).unwrap(),
                    record
                        .updated
                        .map(|dt| dt.and_local_timezone(Local).unwrap()),
                    record.account_id.map(|id| Parent::Id(id)),
                    None,
                )
                .with_principal(record.is_principal),
                "User created if not exists".to_string(),
            ));
        }

        // Create new user in transaction
        let result = conn.transaction(|conn| {
            // Create user
            let new_user = UserModel {
                id: Uuid::new_v4(),
                username: user.username.clone(),
                email: user.email.email(),
                first_name: user.first_name.clone().unwrap_or_default(),
                last_name: user.last_name.clone().unwrap_or_default(),
                account_id: None,
                is_active: user.is_active,
                is_principal: user.is_principal(),
                created: Local::now().naive_utc(),
                updated: None,
                mfa: None,
            };

            tracing::trace!("Inserting new user: {new_user:?}");

            let created_user = diesel::insert_into(user_model::table)
                .values(new_user)
                .returning(UserModel::as_returning())
                .get_result::<UserModel>(conn)?;

            tracing::trace!("Inserted new user: {created_user:?}");

            // Create identity provider
            let provider_params = IdentityProviderModel {
                user_id: created_user.id.clone(),
                name: match provider {
                    Provider::External(name) => Some(name),
                    Provider::Internal => None,
                },
            };

            tracing::trace!("Inserting provider");

            diesel::insert_into(identity_provider_model::table)
                .values(provider_params)
                .execute(conn)?;

            tracing::trace!("Inserted provider");

            Ok::<UserModel, diesel::result::Error>(created_user)
        });

        match result {
            Ok(record) => Ok(GetOrCreateResponseKind::Created(
                User::new(
                    Some(record.id),
                    record.username,
                    Email::from_string(record.email)?,
                    Some(record.first_name),
                    Some(record.last_name),
                    record.is_active,
                    record.created.and_local_timezone(Local).unwrap(),
                    record
                        .updated
                        .map(|dt| dt.and_local_timezone(Local).unwrap()),
                    record.account_id.map(|id| Parent::Id(id)),
                    None,
                )
                .with_principal(record.is_principal),
            )),
            Err(e) => creation_err(format!(
                "Unexpected error detected on create user: {e}"
            ))
            .as_error(),
        }
    }

    #[tracing::instrument(name = "attach_secondary_user", skip_all)]
    async fn attach_secondary_user(
        &self,
        account_id: Uuid,
        email: Email,
    ) -> Result<SecondaryUserAttachment, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            creation_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        attach_secondary_user(conn, account_id, &email)
    }
}
