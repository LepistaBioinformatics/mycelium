use super::{
    login_timestamp_to_text::login_timestamp_to_text,
    map_login_event_row::login_event_to_row,
};
use crate::{
    config::SqliteDbPoolProvider, schema::login_event as login_event_model,
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{login_tracking::LoginEvent, native_error_codes::NativeErrorCodes},
    entities::LoginEventRegistration,
};
use mycelium_base::utils::errors::{creation_err, deletion_err, MappedErrors};
use shaku::Component;
use std::sync::Arc;

#[derive(Component)]
#[shaku(interface = LoginEventRegistration)]
pub struct LoginEventRegistrationSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl LoginEventRegistration for LoginEventRegistrationSqlDbRepository {
    #[tracing::instrument(name = "create_login_event", skip_all)]
    async fn create(&self, event: LoginEvent) -> Result<(), MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            creation_err(format!("Failed to get DB connection: {error}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        diesel::insert_into(login_event_model::table)
            .values(login_event_to_row(event))
            .execute(conn)
            .map_err(|error| {
                creation_err(format!("Failed to insert login event: {error}"))
            })?;

        Ok(())
    }

    #[tracing::instrument(name = "purge_old_login_events", skip_all)]
    async fn purge_older_than(
        &self,
        cutoff: DateTime<Utc>,
    ) -> Result<u64, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            deletion_err(format!("Failed to get DB connection: {error}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let deleted = diesel::delete(login_event_model::table.filter(
            login_event_model::created_at.lt(login_timestamp_to_text(&cutoff)),
        ))
        .execute(conn)
        .map_err(|error| {
            deletion_err(format!("Failed to purge login events: {error}"))
        })?;

        Ok(deleted as u64)
    }
}
