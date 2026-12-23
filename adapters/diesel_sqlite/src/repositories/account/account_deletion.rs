use crate::{
    config::SqliteDbPoolProvider,
    repositories::internal_error::InternalError,
    schema::{
        account as account_model, account_tag as account_tag_model,
        guest_user_on_account as guest_user_on_account_model,
        login_event as login_event_model,
        manager_account_on_tenant as manager_account_on_tenant_model,
        user as user_model,
    },
    types::{naive_timestamp_to_text, uuid_to_text},
};

use async_trait::async_trait;
use chrono::Local;
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{
        account::AccountMetaKey, account_type::AccountType,
        native_error_codes::NativeErrorCodes,
        related_accounts::RelatedAccounts,
    },
    entities::AccountDeletion,
};
use mycelium_base::{
    entities::DeletionResponseKind,
    utils::errors::{deletion_err, MappedErrors},
};
use shaku::Component;
use std::{collections::HashMap, sync::Arc};
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = AccountDeletion)]
pub struct AccountDeletionSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl AccountDeletion for AccountDeletionSqlDbRepository {
    #[tracing::instrument(name = "soft_delete_account", skip_all)]
    async fn soft_delete_account(
        &self,
        account_id: Uuid,
        account_type: AccountType,
        related_accounts: RelatedAccounts,
    ) -> Result<DeletionResponseKind<Uuid>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            deletion_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let account_id_text = uuid_to_text(&account_id);

        let account_type_json =
            serde_json::to_string(&account_type).map_err(|e| {
                deletion_err(format!("Failed to serialize account type: {e}"))
            })?;

        let mut query = account_model::table.into_boxed();

        // Apply related accounts filter if provided
        if let RelatedAccounts::AllowedAccounts(ids) = related_accounts {
            let ids: Vec<String> = ids.iter().map(uuid_to_text).collect();
            query = query.filter(account_model::id.eq_any(ids));
        }

        // Check if account exists and is allowed
        let account_exists = query
            .filter(
                account_model::id
                    .eq(&account_id_text)
                    .and(account_model::account_type.eq(&account_type_json)),
            )
            .select(account_model::id)
            .first::<String>(conn)
            .optional()
            .map_err(|e| {
                deletion_err(format!("Failed to check account: {}", e))
            })?;

        let Some(_) = account_exists else {
            return Ok(DeletionResponseKind::NotDeleted(
                account_id,
                "Account not found".to_string(),
            ));
        };

        let account_id_string = format!("{}-deleted", account_id);

        let transaction_result: Result<(), _> = conn.transaction(|conn| {
            //
            // Soft delete account by updating its fields
            //
            let _ =
                diesel::update(account_model::table.find(&account_id_text))
                    .set((
                        account_model::name.eq(account_id_string.to_owned()),
                        account_model::slug.eq(account_id_string),
                        account_model::is_active.eq(false),
                        account_model::is_deleted.eq(true),
                        account_model::updated.eq(Some(
                            naive_timestamp_to_text(&Local::now().naive_utc()),
                        )),
                        account_model::meta.eq(serde_json::to_string(
                            &HashMap::<String, String>::new(),
                        )
                        .unwrap()),
                    ))
                    .execute(conn)
                    .map_err(InternalError::from);

            anonymize_users(conn, &account_id_text)?;

            //
            // Remove all associated tags
            //
            let _ = diesel::delete(account_tag_model::table)
                .filter(account_tag_model::account_id.eq(&account_id_text))
                .execute(conn)
                .map_err(InternalError::from);

            //
            // Remove all associated guest users
            //
            let _ = diesel::delete(guest_user_on_account_model::table)
                .filter(
                    guest_user_on_account_model::account_id
                        .eq(&account_id_text),
                )
                .execute(conn)
                .map_err(InternalError::from);

            //
            // Remove all associated manager accounts on tenant
            //
            let _ = diesel::delete(manager_account_on_tenant_model::table)
                .filter(
                    manager_account_on_tenant_model::account_id
                        .eq(&account_id_text),
                )
                .execute(conn)
                .map_err(InternalError::from);

            Ok::<(), InternalError>(())
        });

        match transaction_result {
            Ok(_) => Ok(DeletionResponseKind::Deleted),
            Err(InternalError::Database(e)) => {
                deletion_err(format!("Database error: {e}")).as_error()
            }
            _ => deletion_err("Failed to soft delete account").as_error(),
        }
    }

    #[tracing::instrument(name = "hard_delete_account", skip_all)]
    async fn hard_delete_account(
        &self,
        account_id: Uuid,
        account_type: AccountType,
        related_accounts: RelatedAccounts,
    ) -> Result<DeletionResponseKind<Uuid>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            deletion_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let account_id_text = uuid_to_text(&account_id);

        let account_type_json =
            serde_json::to_string(&account_type).map_err(|e| {
                deletion_err(format!("Failed to serialize account type: {e}"))
            })?;

        let mut query = account_model::table.into_boxed();

        // Apply related accounts filter if provided
        if let RelatedAccounts::AllowedAccounts(ids) = related_accounts {
            let ids: Vec<String> = ids.iter().map(uuid_to_text).collect();
            query = query.filter(account_model::id.eq_any(ids));
        }

        // Check if account exists and is allowed
        let account_exists = query
            .filter(
                account_model::id
                    .eq(&account_id_text)
                    .and(account_model::account_type.eq(&account_type_json)),
            )
            .select(account_model::id)
            .first::<String>(conn)
            .optional()
            .map_err(|e| {
                deletion_err(format!("Failed to check account: {}", e))
            })?;

        match account_exists {
            Some(_) => {
                // Delete account
                diesel::delete(account_model::table.find(&account_id_text))
                    .execute(conn)
                    .map_err(|e| {
                        deletion_err(format!(
                            "Failed to hard delete account: {e}"
                        ))
                    })?;

                Ok(DeletionResponseKind::Deleted)
            }
            None => Ok(DeletionResponseKind::NotDeleted(
                account_id,
                "Account not found".to_string(),
            )),
        }
    }

    #[tracing::instrument(name = "delete_account_meta", skip_all)]
    async fn delete_account_meta(
        &self,
        account_id: Uuid,
        key: AccountMetaKey,
    ) -> Result<DeletionResponseKind<Uuid>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            deletion_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let account_id_text = uuid_to_text(&account_id);

        let transaction_result = conn.transaction(|conn| {
            // Get current account and its meta
            let meta = account_model::table
                .find(&account_id_text)
                .select(account_model::meta)
                .first::<Option<String>>(conn)?;

            let mut meta_map: HashMap<String, String> = match meta {
                Some(meta) => serde_json::from_str(&meta).unwrap_or_default(),
                None => HashMap::new(),
            };

            // Remove key if exists
            meta_map.remove(&key.to_string());

            // Update account meta
            diesel::update(account_model::table)
                .filter(account_model::id.eq(&account_id_text))
                .set(
                    account_model::meta
                        .eq(serde_json::to_string(&meta_map).unwrap()),
                )
                .execute(conn)?;

            Ok::<(), diesel::result::Error>(())
        });

        match transaction_result {
            Ok(_) => Ok(DeletionResponseKind::Deleted),
            Err(e) => {
                deletion_err(format!("Failed to delete account meta: {}", e))
                    .as_error()
            }
        }
    }
}

/// Anonymizes every user of the account (one per address of the account),
/// each as `{user_id}-deleted`, which stays unique per user
fn anonymize_users(
    conn: &mut SqliteConnection,
    account_id_text: &str,
) -> Result<(), InternalError> {
    let user_ids = user_model::table
        .filter(user_model::account_id.eq(account_id_text))
        .select(user_model::id)
        .load::<String>(conn)?;

    for user_id in &user_ids {
        anonymize_user(conn, user_id)?;
    }

    forget_login_event_addresses(conn, &user_ids)
}

/// Login events of the account stay as anonymous history: the address used
/// to sign in is cleared with the users
fn forget_login_event_addresses(
    conn: &mut SqliteConnection,
    user_ids: &[String],
) -> Result<(), InternalError> {
    diesel::update(
        login_event_model::table
            .filter(login_event_model::user_id.eq_any(user_ids)),
    )
    .set(login_event_model::email.eq(None::<String>))
    .execute(conn)?;

    Ok(())
}

fn anonymize_user(
    conn: &mut SqliteConnection,
    user_id: &str,
) -> Result<(), InternalError> {
    let deleted_id = format!("{user_id}-deleted");

    diesel::update(user_model::table.find(user_id))
        .set((
            user_model::username.eq(deleted_id.to_owned()),
            user_model::email.eq(deleted_id),
            user_model::first_name.eq(""),
            user_model::last_name.eq(""),
            user_model::is_active.eq(false),
            user_model::is_principal.eq(false),
            user_model::updated
                .eq(Some(naive_timestamp_to_text(&Local::now().naive_utc()))),
        ))
        .execute(conn)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{schema::user, test_support::setup_temp_db};

    use mycelium_base::utils::errors::MappedErrors;

    fn seed_user(
        conn: &mut SqliteConnection,
        email: &str,
        account_id: &str,
    ) -> String {
        let user_id = uuid_to_text(&Uuid::new_v4());

        diesel::insert_into(user::table)
            .values((
                user::id.eq(&user_id),
                user::username.eq("user-01"),
                user::email.eq(email),
                user::first_name.eq("User"),
                user::last_name.eq("One"),
                user::created
                    .eq(naive_timestamp_to_text(&Local::now().naive_utc())),
                user::account_id.eq(account_id),
            ))
            .execute(conn)
            .unwrap();

        user_id
    }

    #[tokio::test]
    async fn soft_delete_anonymizes_every_user_of_the_account(
    ) -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let conn = &mut db.provider.get_pool().get().unwrap();
        let account_id = Uuid::new_v4();
        let account_id_text = uuid_to_text(&account_id);

        diesel::insert_into(account_model::table)
            .values((
                account_model::id.eq(&account_id_text),
                account_model::name.eq("account-01"),
                account_model::slug.eq("account-01"),
                account_model::created
                    .eq(naive_timestamp_to_text(&Local::now().naive_utc())),
                account_model::account_type
                    .eq(serde_json::to_string(&AccountType::User).unwrap()),
            ))
            .execute(conn)
            .unwrap();

        let user_ids = [
            seed_user(conn, "user-01@example.com", &account_id_text),
            seed_user(conn, "user-02@example.com", &account_id_text),
        ];

        for user_id in &user_ids {
            diesel::insert_into(login_event_model::table)
                .values((
                    login_event_model::id.eq(Uuid::new_v4().to_string()),
                    login_event_model::user_id.eq(user_id),
                    login_event_model::fingerprint.eq("fingerprint-01"),
                    login_event_model::channel.eq("hosted_login"),
                    login_event_model::is_new_device.eq(false),
                    login_event_model::alert_sent.eq(false),
                    login_event_model::created_at.eq("2026-12-23T00:00:00"),
                    login_event_model::email.eq("user-01@example.com"),
                ))
                .execute(conn)
                .unwrap();
        }

        let response = AccountDeletionSqlDbRepository {
            db_config: db.provider.clone(),
        }
        .soft_delete_account(
            account_id,
            AccountType::User,
            RelatedAccounts::AllowedAccounts(vec![account_id]),
        )
        .await?;

        assert!(matches!(response, DeletionResponseKind::Deleted));

        let addresses_left = login_event_model::table
            .filter(login_event_model::email.is_not_null())
            .count()
            .get_result::<i64>(conn)
            .unwrap();

        assert_eq!(addresses_left, 0);

        for user_id in user_ids {
            let (email, is_active) = user::table
                .find(&user_id)
                .select((user::email, user::is_active))
                .first::<(String, bool)>(conn)
                .unwrap();

            assert_eq!(email, format!("{user_id}-deleted"));
            assert!(!is_active);
        }

        Ok(())
    }
}
