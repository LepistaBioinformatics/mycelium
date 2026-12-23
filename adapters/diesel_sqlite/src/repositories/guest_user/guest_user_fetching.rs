use super::{guest_user_on_account_fetching::decode_flags, map_model_to_dto};
use crate::{
    config::SqliteDbPoolProvider,
    models::{
        guest_role::GuestRole as GuestRoleModel,
        guest_user::GuestUser as GuestUserModel,
    },
    schema::{guest_role, guest_user, guest_user_on_account},
    types::uuid_to_text,
};

use async_trait::async_trait;
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{guest_user::GuestUser, native_error_codes::NativeErrorCodes},
    entities::GuestUserFetching,
};
use mycelium_base::{
    entities::FetchManyResponseKind,
    utils::errors::{fetching_err, MappedErrors},
};
use shaku::Component;
use std::sync::Arc;
use uuid::Uuid;

/// A listed guest with its flags on the listed account, as JSON array text
type GuestUserWithFlags = (
    GuestUserModel,
    GuestRoleModel,
    Option<String>,
    Option<String>,
);

#[derive(Component)]
#[shaku(interface = GuestUserFetching)]
pub struct GuestUserFetchingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl GuestUserFetching for GuestUserFetchingSqlDbRepository {
    #[tracing::instrument(name = "list_guest_users", skip_all)]
    async fn list(
        &self,
        account_id: Uuid,
        page_size: Option<i32>,
        skip: Option<i32>,
    ) -> Result<FetchManyResponseKind<GuestUser>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let base_query = guest_user::table
            .inner_join(guest_user_on_account::table)
            .inner_join(guest_role::table)
            .filter(
                guest_user_on_account::account_id.eq(uuid_to_text(&account_id)),
            );

        let count_query = base_query.clone();
        let records_query = base_query.clone();

        let page_size = page_size.unwrap_or(10) as i64;
        let skip = skip.unwrap_or(0) as i64;

        let records = records_query
            .select((
                GuestUserModel::as_select(),
                GuestRoleModel::as_select(),
                guest_user_on_account::permit_flags,
                guest_user_on_account::deny_flags,
            ))
            .limit(page_size)
            .offset(skip)
            .order(guest_user::created.desc())
            .load::<GuestUserWithFlags>(conn)
            .map_err(|e| {
                fetching_err(format!("Failed to fetch guest users: {}", e))
            })?;

        let count = count_query.count().first::<i64>(conn).map_err(|e| {
            fetching_err(format!("Failed to count guest users: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        Ok(FetchManyResponseKind::FoundPaginated {
            count,
            skip: Some(skip),
            size: Some(page_size),
            records: records
                .into_iter()
                .map(map_listed_guest)
                .collect::<Result<Vec<GuestUser>, MappedErrors>>()?,
        })
    }
}

/// The guest with its flags on the listed account (empty lists when none)
fn map_listed_guest(
    (user, role, permit_flags, deny_flags): GuestUserWithFlags,
) -> Result<GuestUser, MappedErrors> {
    Ok(GuestUser {
        permit_flags: Some(decode_flags(permit_flags)?),
        deny_flags: Some(decode_flags(deny_flags)?),
        ..map_model_to_dto(user, Some(role))
    })
}
