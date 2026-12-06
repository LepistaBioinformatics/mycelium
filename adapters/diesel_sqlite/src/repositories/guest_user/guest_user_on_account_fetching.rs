use crate::{
    config::SqliteDbPoolProvider,
    models::guest_user_on_account::GuestUserOnAccount as GuestUserOnAccountModel,
    schema::{guest_user, guest_user_on_account},
    types::{
        naive_timestamp_from_text, string_array_from_text, uuid_from_text,
        uuid_to_text,
    },
};

use async_trait::async_trait;
use chrono::{Local, TimeZone};
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{
        email::Email, guest_user_on_account::GuestUserOnAccount,
        native_error_codes::NativeErrorCodes,
    },
    entities::GuestUserOnAccountFetching,
};
use mycelium_base::{
    entities::{FetchManyResponseKind, FetchResponseKind},
    utils::errors::{fetching_err, MappedErrors},
};
use shaku::Component;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = GuestUserOnAccountFetching)]
pub struct GuestUserOnAccountFetchingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl GuestUserOnAccountFetching for GuestUserOnAccountFetchingSqlDbRepository {
    #[tracing::instrument(name = "list_by_guest_role_id", skip_all)]
    async fn list_by_guest_role_id(
        &self,
        guest_role_id: Uuid,
        account_id: Uuid,
    ) -> Result<FetchManyResponseKind<GuestUserOnAccount>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        // Query guest_user_on_account with join to guest_user
        // Filter by guest_role_id (through guest_user) and account_id
        let records = guest_user_on_account::table
            .inner_join(guest_user::table)
            .filter(
                guest_user::guest_role_id
                    .eq(uuid_to_text(&guest_role_id))
                    .and(
                        guest_user_on_account::account_id
                            .eq(uuid_to_text(&account_id)),
                    ),
            )
            .select(GuestUserOnAccountModel::as_select())
            .load::<GuestUserOnAccountModel>(conn)
            .map_err(|e| {
                fetching_err(format!(
                    "Failed to fetch guest user on account: {}",
                    e
                ))
            })?;

        if records.is_empty() {
            return Ok(FetchManyResponseKind::NotFound);
        }

        let dtos = records
            .into_iter()
            .map(map_model_to_dto)
            .collect::<Result<Vec<GuestUserOnAccount>, MappedErrors>>()?;

        Ok(FetchManyResponseKind::Found(dtos))
    }

    #[tracing::instrument(
        name = "get_guest_user_on_account_by_email",
        skip_all
    )]
    async fn get_by_guest_email(
        &self,
        email: Email,
        guest_role_id: Uuid,
        account_id: Uuid,
    ) -> Result<FetchResponseKind<GuestUserOnAccount, String>, MappedErrors>
    {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let record = guest_user_on_account::table
            .inner_join(guest_user::table)
            .filter(guest_user::email.eq(email.email()))
            .filter(guest_user::guest_role_id.eq(uuid_to_text(&guest_role_id)))
            .filter(
                guest_user_on_account::account_id.eq(uuid_to_text(&account_id)),
            )
            .select(GuestUserOnAccountModel::as_select())
            .first::<GuestUserOnAccountModel>(conn)
            .optional()
            .map_err(|e| {
                fetching_err(format!(
                    "Failed to fetch guest user on account: {}",
                    e
                ))
            })?;

        let Some(record) = record else {
            return Ok(FetchResponseKind::NotFound(Some(
                email.redacted_email(),
            )));
        };

        Ok(FetchResponseKind::Found(map_model_to_dto(record)?))
    }
}

/// `created` keeps the naive-as-local reading of the other guest repositories;
/// a local time skipped by a DST change falls back to reading it as UTC.
fn map_model_to_dto(
    model: GuestUserOnAccountModel,
) -> Result<GuestUserOnAccount, MappedErrors> {
    let created = naive_timestamp_from_text(&model.created)?;

    Ok(GuestUserOnAccount {
        guest_user_id: uuid_from_text(&model.guest_user_id)?,
        account_id: uuid_from_text(&model.account_id)?,
        created: created
            .and_local_timezone(Local)
            .earliest()
            .unwrap_or_else(|| Local.from_utc_datetime(&created)),
        permit_flags: decode_flags(model.permit_flags)?,
        deny_flags: decode_flags(model.deny_flags)?,
    })
}

/// Flags are stored as a JSON array string; NULL means no flags
pub(super) fn decode_flags(
    value: Option<String>,
) -> Result<Vec<String>, MappedErrors> {
    value
        .map(|flags| string_array_from_text(&flags))
        .transpose()
        .map(Option::unwrap_or_default)
}
