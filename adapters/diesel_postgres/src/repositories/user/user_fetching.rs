use super::map_user_row_to_dto::map_user_row_to_dto;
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
        user::{MultiFactorAuthentication, Provider, User},
    },
    entities::UserFetching,
};
use mycelium_base::{
    dtos::Parent,
    entities::FetchResponseKind,
    utils::errors::{fetching_err, MappedErrors},
};
use serde_json::from_value;
use shaku::Component;
use std::sync::Arc;
use tracing::error;
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = UserFetching)]
pub struct UserFetchingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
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

        let result = user_model::table
            .filter(user_model::email.eq(email.email()))
            .order((user_model::account_id.is_null(), user_model::created))
            .inner_join(identity_provider_model::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .first::<(UserModel, IdentityProviderModel)>(conn)
            .optional()
            .map_err(|e| {
                fetching_err(format!("Failed to fetch user: {}", e))
            })?;

        match result {
            None => Ok(FetchResponseKind::NotFound(None)),
            Some((user_record, provider_record)) => {
                let provider = match provider_record.name {
                    Some(name) => Provider::External(name),
                    None => Provider::Internal,
                };

                let mut user = User::new(
                    Some(user_record.id),
                    user_record.username,
                    Email::from_string(user_record.email)?,
                    Some(user_record.first_name),
                    Some(user_record.last_name),
                    user_record.is_active,
                    user_record.created.and_local_timezone(Local).unwrap(),
                    user_record
                        .updated
                        .map(|dt| dt.and_local_timezone(Local).unwrap()),
                    user_record.account_id.map(|id| Parent::Id(id)),
                    Some(provider),
                )
                .with_principal(user_record.is_principal);

                if let Some(mfa) = user_record.mfa {
                    match from_value::<MultiFactorAuthentication>(mfa) {
                        Ok(mut mfa) => {
                            mfa.redact_secrets();
                            user = user.with_mfa(mfa);
                        }
                        Err(err) => {
                            error!("Failed to parse MFA data: {}", err);
                            return fetching_err("Failed to parse MFA data")
                                .as_error();
                        }
                    }
                }

                Ok(FetchResponseKind::Found(user))
            }
        }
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

        let result = user_model::table
            .find(id)
            .inner_join(identity_provider_model::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .first::<(UserModel, IdentityProviderModel)>(conn)
            .optional()
            .map_err(|e| {
                fetching_err(format!("Failed to fetch user: {}", e))
            })?;

        match result {
            None => Ok(FetchResponseKind::NotFound(None)),
            Some((user_record, provider_record)) => {
                let provider = match provider_record.name {
                    Some(name) => Provider::External(name),
                    None => Provider::Internal,
                };

                let mut user = User::new(
                    Some(user_record.id),
                    user_record.username,
                    Email::from_string(user_record.email)?,
                    Some(user_record.first_name),
                    Some(user_record.last_name),
                    user_record.is_active,
                    user_record.created.and_local_timezone(Local).unwrap(),
                    user_record
                        .updated
                        .map(|dt| dt.and_local_timezone(Local).unwrap()),
                    user_record.account_id.map(|id| Parent::Id(id)),
                    Some(provider),
                )
                .with_principal(user_record.is_principal);

                if let Some(mfa) = user_record.mfa {
                    match from_value::<MultiFactorAuthentication>(mfa) {
                        Ok(mut mfa) => {
                            mfa.redact_secrets();
                            user = user.with_mfa(mfa);
                        }
                        Err(err) => {
                            error!("Failed to parse MFA data: {}", err);
                            return fetching_err("Failed to parse MFA data")
                                .as_error();
                        }
                    }
                }

                Ok(FetchResponseKind::Found(user))
            }
        }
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

        let result = user_model::table
            .filter(user_model::email.eq(email.email()))
            .order((user_model::account_id.is_null(), user_model::created))
            .inner_join(identity_provider_model::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .first::<(UserModel, IdentityProviderModel)>(conn)
            .optional()
            .map_err(|e| {
                error!("Eror: {}", e);
                fetching_err(format!("Failed to fetch user: {}", e)).as_error()
            });

        match result {
            Err(err) => err?,
            Ok(res) => {
                let (user_record, provider_record) = if let Some(res) = res {
                    res
                } else {
                    return Ok(FetchResponseKind::NotFound(None));
                };

                let provider = match provider_record.name {
                    Some(name) => Provider::External(name),
                    None => Provider::Internal,
                };

                let mut user = User::new(
                    Some(user_record.id),
                    user_record.username,
                    Email::from_string(user_record.email)?,
                    Some(user_record.first_name),
                    Some(user_record.last_name),
                    user_record.is_active,
                    user_record.created.and_local_timezone(Local).unwrap(),
                    user_record
                        .updated
                        .map(|dt| dt.and_local_timezone(Local).unwrap()),
                    user_record.account_id.map(|id| Parent::Id(id)),
                    Some(provider),
                )
                .with_principal(user_record.is_principal);

                if let Some(mfa) = user_record.mfa {
                    let mfa = match from_value(mfa) {
                        Ok(mfa) => mfa,
                        Err(err) => {
                            error!("Failed to parse MFA data: {}", err);
                            return fetching_err("Failed to parse MFA data")
                                .as_error();
                        }
                    };
                    user = user.with_mfa(mfa);
                }

                Ok(FetchResponseKind::Found(user))
            }
        }
    }

    #[tracing::instrument(name = "list_account_users", skip_all)]
    async fn list_account_users(
        &self,
        account_id: Uuid,
    ) -> Result<Vec<User>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let records = user_model::table
            .filter(user_model::account_id.eq(account_id))
            .order((user_model::is_principal.desc(), user_model::created))
            .inner_join(identity_provider_model::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .load::<(UserModel, IdentityProviderModel)>(conn)
            .map_err(|e| {
                fetching_err(format!("Failed to list account users: {}", e))
            })?;

        records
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
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let record = user_model::table
            .filter(user_model::account_id.eq(account_id))
            .filter(user_model::is_principal.eq(true))
            .order(user_model::created)
            .inner_join(identity_provider_model::table)
            .select((
                UserModel::as_select(),
                IdentityProviderModel::as_select(),
            ))
            .first::<(UserModel, IdentityProviderModel)>(conn)
            .optional()
            .map_err(|e| {
                fetching_err(format!("Failed to fetch the principal: {}", e))
            })?;

        let Some((user, provider)) = record else {
            return Ok(FetchResponseKind::NotFound(None));
        };

        Ok(FetchResponseKind::Found(map_user_row_to_dto(
            user, provider, false,
        )?))
    }
}
