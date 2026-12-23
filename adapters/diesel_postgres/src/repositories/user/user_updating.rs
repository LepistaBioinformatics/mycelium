use super::transfer_principal::transfer_principal;
use crate::{
    models::{config::DbPoolProvider, user::User as UserModel},
    schema::user as user_model,
};

use serde_json::{from_value, to_value, Value};

use async_trait::async_trait;
use chrono::Local;
use diesel::prelude::*;
use diesel::PgConnection;
use myc_core::domain::{
    dtos::{
        email::Email,
        native_error_codes::NativeErrorCodes,
        user::{MultiFactorAuthentication, User},
    },
    entities::UserUpdating,
};
use mycelium_base::utils::errors::MappedErrors;
use mycelium_base::{
    dtos::Parent, entities::UpdatingResponseKind, utils::errors::updating_err,
};
use shaku::Component;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = UserUpdating)]
pub struct UserUpdatingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
}

#[async_trait]
impl UserUpdating for UserUpdatingSqlDbRepository {
    #[tracing::instrument(name = "update_user", skip_all)]
    async fn update(
        &self,
        user: User,
    ) -> Result<UpdatingResponseKind<User>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            updating_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let user_id = user.id.ok_or_else(|| {
            updating_err("Unable to update user. Invalid record ID")
        })?;

        let is_principal = user.is_principal();
        let updated = diesel::update(user_model::table.find(user_id))
            .set((
                user_model::username.eq(user.username),
                user_model::first_name.eq(user.first_name.unwrap()),
                user_model::last_name.eq(user.last_name.unwrap()),
                user_model::is_active.eq(user.is_active),
                user_model::is_principal.eq(is_principal),
                user_model::updated.eq(Some(Local::now().naive_utc())),
            ))
            .returning(UserModel::as_returning())
            .get_result::<UserModel>(conn)
            .map_err(|e| {
                if e == diesel::result::Error::NotFound {
                    updating_err(format!("Invalid primary key: {:?}", user_id))
                } else {
                    updating_err(format!("Failed to update user: {}", e))
                }
            })?;

        Ok(UpdatingResponseKind::Updated(
            User::new(
                Some(updated.id),
                updated.username,
                Email::from_string(updated.email)?,
                Some(updated.first_name),
                Some(updated.last_name),
                updated.is_active,
                updated.created.and_local_timezone(Local).unwrap(),
                updated
                    .updated
                    .map(|dt| dt.and_local_timezone(Local).unwrap()),
                updated.account_id.map(|id| Parent::Id(id)),
                None,
            )
            .with_principal(updated.is_principal),
        ))
    }

    #[tracing::instrument(name = "update_mfa", skip_all)]
    async fn update_mfa(
        &self,
        user_id: Uuid,
        mfa: MultiFactorAuthentication,
    ) -> Result<UpdatingResponseKind<bool>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            updating_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        match diesel::update(user_model::table.find(user_id))
            .set(user_model::mfa.eq(Some(to_value(&mfa).unwrap())))
            .execute(conn)
        {
            Ok(_) => Ok(UpdatingResponseKind::Updated(true)),
            Err(e) => if e == diesel::result::Error::NotFound {
                updating_err(format!("Invalid user type: {:?}", user_id))
            } else {
                updating_err(format!("Failed to update MFA: {}", e))
            }
            .as_error(),
        }
    }

    #[tracing::instrument(name = "compare_and_update_mfa", skip_all)]
    async fn compare_and_update_mfa(
        &self,
        user_id: Uuid,
        expected: MultiFactorAuthentication,
        mfa: MultiFactorAuthentication,
    ) -> Result<bool, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            updating_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let mfa_value = to_value(&mfa).map_err(|e| {
            updating_err(format!("Failed to serialize MFA: {}", e))
        })?;

        conn.transaction(|conn| {
            compare_and_set_mfa(conn, user_id, &expected, mfa_value)
        })
        .or_else(|e| {
            updating_err(format!("Failed to update MFA: {}", e)).as_error()
        })
    }

    #[tracing::instrument(name = "transfer_principal", skip_all)]
    async fn transfer_principal(
        &self,
        account_id: Uuid,
        new_principal_id: Uuid,
    ) -> Result<bool, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            updating_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        transfer_principal(conn, account_id, new_principal_id).or_else(|e| {
            updating_err(format!("Failed to transfer the principal: {}", e))
                .as_error()
        })
    }
}

/// The stored value is locked, parsed and compared structurally, so a value
/// with keys the DTO ignores still matches (same rule as the SQLite
/// adapter).
fn compare_and_set_mfa(
    conn: &mut PgConnection,
    user_id: Uuid,
    expected: &MultiFactorAuthentication,
    mfa_value: Value,
) -> Result<bool, diesel::result::Error> {
    let stored: Option<Value> = user_model::table
        .find(user_id)
        .select(user_model::mfa)
        .for_update()
        .first(conn)
        .optional()?
        .flatten();

    let matches = stored
        .and_then(|value| from_value::<MultiFactorAuthentication>(value).ok())
        .is_some_and(|stored| stored == *expected);

    if !matches {
        return Ok(false);
    }

    diesel::update(user_model::table.find(user_id))
        .set(user_model::mfa.eq(Some(mfa_value)))
        .execute(conn)
        .map(|rows| rows == 1)
}
