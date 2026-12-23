use super::transfer_principal::transfer_principal;
use crate::{
    config::SqliteDbPoolProvider,
    models::user::User as UserModel,
    repositories::account::created_at_from_text,
    schema::user,
    types::{naive_timestamp_to_text, uuid_from_text, uuid_to_text},
};

use async_trait::async_trait;
use chrono::Local;
use diesel::prelude::*;
use diesel::SqliteConnection;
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
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl UserUpdating for UserUpdatingSqlDbRepository {
    #[tracing::instrument(name = "update_user", skip_all)]
    async fn update(
        &self,
        user_dto: User,
    ) -> Result<UpdatingResponseKind<User>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            updating_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let user_id = user_dto.id.ok_or_else(|| {
            updating_err("Unable to update user. Invalid record ID")
        })?;

        let is_principal = user_dto.is_principal();
        let updated = diesel::update(user::table.find(uuid_to_text(&user_id)))
            .set((
                user::username.eq(user_dto.username),
                user::first_name.eq(user_dto.first_name.unwrap()),
                user::last_name.eq(user_dto.last_name.unwrap()),
                user::is_active.eq(user_dto.is_active),
                user::is_principal.eq(is_principal),
                user::updated.eq(Some(naive_timestamp_to_text(
                    &Local::now().naive_utc(),
                ))),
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
                Some(uuid_from_text(&updated.id).unwrap()),
                updated.username,
                Email::from_string(updated.email)?,
                Some(updated.first_name),
                Some(updated.last_name),
                updated.is_active,
                created_at_from_text(&updated.created),
                updated.updated.map(|dt| created_at_from_text(&dt)),
                updated
                    .account_id
                    .map(|id| Parent::Id(uuid_from_text(&id).unwrap())),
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

        let mfa_text =
            serde_json::to_string(&mfa).expect("MFA is always serializable");

        match diesel::update(user::table.find(uuid_to_text(&user_id)))
            .set(user::mfa.eq(Some(mfa_text)))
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

        let mfa_text = serde_json::to_string(&mfa).map_err(|e| {
            updating_err(format!("Failed to serialize MFA: {}", e))
        })?;

        // IMMEDIATE so the read and the write are one atomic step.
        conn.immediate_transaction(|conn| {
            compare_and_set_mfa(conn, &user_id, &expected, mfa_text)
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

/// The stored text is parsed and compared structurally, so a value written
/// with another key order or formatting still matches.
fn compare_and_set_mfa(
    conn: &mut SqliteConnection,
    user_id: &Uuid,
    expected: &MultiFactorAuthentication,
    mfa_text: String,
) -> Result<bool, diesel::result::Error> {
    let id = uuid_to_text(user_id);

    let stored: Option<String> = user::table
        .find(&id)
        .select(user::mfa)
        .first(conn)
        .optional()?
        .flatten();

    let matches = stored
        .and_then(|text| {
            serde_json::from_str::<MultiFactorAuthentication>(&text).ok()
        })
        .is_some_and(|stored| stored == *expected);

    if !matches {
        return Ok(false);
    }

    diesel::update(user::table.find(&id))
        .set(user::mfa.eq(Some(mfa_text)))
        .execute(conn)
        .map(|rows| rows == 1)
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        repositories::user::UserRegistrationSqlDbRepository,
        test_support::setup_temp_db,
    };
    use myc_core::domain::{
        dtos::user::{Provider, Totp},
        entities::UserRegistration,
    };
    use mycelium_base::entities::GetOrCreateResponseKind;

    fn totp(verified: bool, step: Option<u64>) -> MultiFactorAuthentication {
        MultiFactorAuthentication {
            totp: Totp::Enabled {
                verified,
                issuer: "Mycelium".to_string(),
                secret: Some("v2:encrypted".to_string()),
                last_verified_step: step,
            },
        }
    }

    #[tokio::test]
    async fn compare_and_update_mfa_writes_only_over_the_expected_value(
    ) -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let registration = UserRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let updating = UserUpdatingSqlDbRepository {
            db_config: db.provider.clone(),
        };

        let user = User::new(
            None,
            "owner".into(),
            Email::from_string("owner@acme.test".into())?,
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            Some(Provider::Internal),
        );
        let GetOrCreateResponseKind::Created(created) =
            registration.get_or_create(user).await?
        else {
            panic!("expected the user to be created");
        };
        let user_id = created.id.expect("created user must have an id");

        updating.update_mfa(user_id, totp(false, None)).await?;

        // The stored value matches: written
        assert!(
            updating
                .compare_and_update_mfa(
                    user_id,
                    totp(false, None),
                    totp(true, Some(10)),
                )
                .await?
        );

        // A second writer holding the old snapshot loses
        assert!(
            !updating
                .compare_and_update_mfa(
                    user_id,
                    totp(false, None),
                    totp(true, Some(10)),
                )
                .await?
        );

        // The newer snapshot still wins
        assert!(
            updating
                .compare_and_update_mfa(
                    user_id,
                    totp(true, Some(10)),
                    totp(true, Some(11)),
                )
                .await?
        );

        Ok(())
    }
}
