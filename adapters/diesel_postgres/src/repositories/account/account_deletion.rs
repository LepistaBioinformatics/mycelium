use super::account_type_containment::account_type_containment;
use crate::{
    models::{config::DbPoolProvider, internal_error::InternalError},
    schema::{
        account as account_model, account_tag as account_tag_model,
        guest_user_on_account as guest_user_on_account_model,
        login_event as login_event_model,
        manager_account_on_tenant as manager_account_on_tenant_model,
        user as user_model,
    },
};

use async_trait::async_trait;
use chrono::{Local, NaiveDateTime};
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
use serde_json::Value as JsonValue;
use shaku::Component;
use std::{collections::HashMap, str::FromStr, sync::Arc};
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = AccountDeletion)]
pub struct AccountDeletionSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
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

        let mut query = account_model::table.into_boxed();

        // Apply related accounts filter if provided
        if let RelatedAccounts::AllowedAccounts(ids) = related_accounts {
            let ids = ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
            query = query.filter(
                account_model::id.eq_any(
                    ids.iter()
                        .map(|id| Uuid::from_str(id).unwrap())
                        .collect::<Vec<_>>(),
                ),
            );
        }

        // Check if account exists and is allowed
        let account_exists = query
            .filter(account_model::id.eq(account_id).and(
                account_type_containment(&account_type).map_err(|e| {
                    deletion_err(format!(
                        "Failed to serialize account type: {e}"
                    ))
                })?,
            ))
            .select(account_model::id)
            .first::<Uuid>(conn)
            .optional()
            .map_err(|e| {
                deletion_err(format!("Failed to check account: {}", e))
            })?;

        match account_exists {
            Some(_) => {
                let transaction_result = conn.transaction(|conn| {
                    soft_delete_in_transaction(conn, account_id)
                });

                match transaction_result {
                    Ok(0) => Ok(DeletionResponseKind::NotDeleted(
                        account_id,
                        "Account not found".to_string(),
                    )),
                    Ok(_) => Ok(DeletionResponseKind::Deleted),
                    Err(InternalError::Database(e)) => {
                        deletion_err(format!("Database error: {e}")).as_error()
                    }
                    _ => {
                        deletion_err("Failed to soft delete account").as_error()
                    }
                }
            }
            None => Ok(DeletionResponseKind::NotDeleted(
                account_id,
                "Account not found".to_string(),
            )),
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

        let mut query = account_model::table.into_boxed();

        // Apply related accounts filter if provided
        if let RelatedAccounts::AllowedAccounts(ids) = related_accounts {
            let ids = ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
            query = query.filter(
                account_model::id.eq_any(
                    ids.iter()
                        .map(|id| Uuid::from_str(id).unwrap())
                        .collect::<Vec<_>>(),
                ),
            );
        }

        // Check if account exists and is allowed
        let account_exists = query
            .filter(account_model::id.eq(account_id).and(
                account_type_containment(&account_type).map_err(|e| {
                    deletion_err(format!(
                        "Failed to serialize account type: {e}"
                    ))
                })?,
            ))
            .select(account_model::id)
            .first::<Uuid>(conn)
            .optional()
            .map_err(|e| {
                deletion_err(format!("Failed to check account: {}", e))
            })?;

        match account_exists {
            Some(_) => {
                // Delete account
                diesel::delete(account_model::table.find(account_id))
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

        let transaction_result = conn.transaction(|conn| {
            // Get current account and its meta
            let account = account_model::table
                .find(account_id)
                .select(account_model::meta)
                .first::<Option<JsonValue>>(conn)?;

            let mut meta_map: HashMap<String, String> = match account {
                Some(meta) => serde_json::from_value(meta).unwrap_or_default(),
                None => HashMap::new(),
            };

            // Remove key if exists
            meta_map.remove(&key.to_string());

            // Update account meta
            diesel::update(account_model::table)
                .filter(account_model::id.eq(account_id))
                .set(
                    account_model::meta
                        .eq(serde_json::to_value(meta_map).unwrap()),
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

/// Anonymizes the account and its user and drops its tags, guests and tenant
/// management links; the number of account rows updated
///
/// Every statement propagates its error: Postgres aborts the transaction on
/// the first failure, so a swallowed error ends in a silent rollback that was
/// reported as a deletion (#246).
///
fn soft_delete_in_transaction(
    conn: &mut PgConnection,
    account_id: Uuid,
) -> Result<usize, InternalError> {
    let deleted_name = format!("{}-deleted", account_id);
    let now = Some(Local::now().naive_utc());

    let updated = diesel::update(account_model::table.find(account_id))
        .set((
            account_model::name.eq(deleted_name.to_owned()),
            account_model::slug.eq(deleted_name),
            account_model::is_active.eq(false),
            account_model::is_deleted.eq(true),
            account_model::updated.eq(now),
            account_model::meta.eq(serde_json::to_value(HashMap::<
                String,
                String,
            >::new())
            .unwrap()),
        ))
        .execute(conn)?;

    anonymize_users(conn, account_id, now)?;

    diesel::delete(account_tag_model::table)
        .filter(account_tag_model::account_id.eq(account_id))
        .execute(conn)?;

    diesel::delete(guest_user_on_account_model::table)
        .filter(guest_user_on_account_model::account_id.eq(account_id))
        .execute(conn)?;

    diesel::delete(manager_account_on_tenant_model::table)
        .filter(manager_account_on_tenant_model::account_id.eq(account_id))
        .execute(conn)?;

    Ok(updated)
}

/// Anonymizes every user of the account (one per address of the account),
/// each as `{user_id}-deleted`, which stays unique per user
fn anonymize_users(
    conn: &mut PgConnection,
    account_id: Uuid,
    now: Option<NaiveDateTime>,
) -> Result<(), InternalError> {
    let user_ids = user_model::table
        .filter(user_model::account_id.eq(account_id))
        .select(user_model::id)
        .load::<Uuid>(conn)?;

    for user_id in &user_ids {
        anonymize_user(conn, *user_id, now)?;
    }

    forget_login_event_addresses(conn, &user_ids)
}

/// Login events of the account stay as anonymous history: the address used
/// to sign in is cleared with the users
fn forget_login_event_addresses(
    conn: &mut PgConnection,
    user_ids: &[Uuid],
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
    conn: &mut PgConnection,
    user_id: Uuid,
    now: Option<NaiveDateTime>,
) -> Result<(), InternalError> {
    let deleted_id = format!("{}-deleted", user_id);

    diesel::update(user_model::table.find(user_id))
        .set((
            user_model::username.eq(deleted_id.to_owned()),
            user_model::email.eq(deleted_id),
            user_model::first_name.eq(""),
            user_model::last_name.eq(""),
            user_model::is_active.eq(false),
            user_model::is_principal.eq(false),
            user_model::updated.eq(now),
        ))
        .execute(conn)?;

    Ok(())
}
