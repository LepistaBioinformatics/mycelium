use crate::{
    models::{
        config::DbPoolProvider,
        guest_user_on_account::GuestUserOnAccount as GuestUserOnAccountModel,
    },
    schema::{guest_user as guest_user_model, guest_user_on_account},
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
    pub db_config: Arc<dyn DbPoolProvider>,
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
            .inner_join(guest_user_model::table)
            .filter(
                guest_user_model::guest_role_id
                    .eq(guest_role_id)
                    .and(guest_user_on_account::account_id.eq(account_id)),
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

        let dtos: Vec<GuestUserOnAccount> =
            records.into_iter().map(map_model_to_dto).collect();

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
            .inner_join(guest_user_model::table)
            .filter(guest_user_model::email.eq(email.email()))
            .filter(guest_user_model::guest_role_id.eq(guest_role_id))
            .filter(guest_user_on_account::account_id.eq(account_id))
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

        Ok(FetchResponseKind::Found(map_model_to_dto(record)))
    }
}

/// `created` keeps the naive-as-local reading of the other guest repositories;
/// a local time skipped by a DST change falls back to reading it as UTC.
fn map_model_to_dto(model: GuestUserOnAccountModel) -> GuestUserOnAccount {
    let created = model
        .created
        .and_local_timezone(Local)
        .earliest()
        .unwrap_or_else(|| Local.from_utc_datetime(&model.created));

    GuestUserOnAccount {
        guest_user_id: model.guest_user_id,
        account_id: model.account_id,
        created,
        permit_flags: model.permit_flags.unwrap_or_default(),
        deny_flags: model.deny_flags.unwrap_or_default(),
    }
}
