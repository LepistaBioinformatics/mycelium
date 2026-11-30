use super::map_login_event_row::login_event_from_row;
use crate::{
    models::{config::DbPoolProvider, login_event::LoginEventRow},
    schema::login_event as login_event_model,
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use myc_core::domain::{
    dtos::login_tracking::{DeviceFingerprint, LoginEvent},
    entities::LoginEventFetching,
};
use mycelium_base::{
    entities::FetchManyResponseKind,
    utils::errors::{fetching_err, MappedErrors},
};
use shaku::Component;
use std::{net::IpAddr, sync::Arc};
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = LoginEventFetching)]
pub struct LoginEventFetchingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
}

#[async_trait]
impl LoginEventFetching for LoginEventFetchingSqlDbRepository {
    #[tracing::instrument(name = "list_login_events_by_user", skip_all)]
    async fn list_by_user(
        &self,
        user_id: Uuid,
        page_size: i32,
        skip: i32,
    ) -> Result<FetchManyResponseKind<LoginEvent>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            fetching_err(format!("Failed to get DB connection: {error}"))
        })?;

        let user_events = login_event_model::table
            .filter(login_event_model::user_id.eq(user_id));

        let total = user_events
            .select(diesel::dsl::count_star())
            .first::<i64>(conn)
            .map_err(|error| {
                fetching_err(format!("Failed to count login events: {error}"))
            })?;

        let records = user_events
            .order(login_event_model::created_at.desc())
            .limit(page_size as i64)
            .offset(skip as i64)
            .select(LoginEventRow::as_select())
            .load::<LoginEventRow>(conn)
            .map_err(|error| {
                fetching_err(format!("Failed to fetch login events: {error}"))
            })?;

        if records.is_empty() {
            return Ok(FetchManyResponseKind::NotFound);
        }

        Ok(FetchManyResponseKind::FoundPaginated {
            count: total,
            skip: Some(skip as i64),
            size: Some(page_size as i64),
            records: records
                .into_iter()
                .map(login_event_from_row)
                .collect::<Result<Vec<_>, _>>()?,
        })
    }

    #[tracing::instrument(name = "exists_sent_new_device_alert", skip_all)]
    async fn exists_sent_alert_since(
        &self,
        user_id: Uuid,
        fingerprint: DeviceFingerprint,
        ip: IpAddr,
        since: DateTime<Utc>,
    ) -> Result<bool, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            fetching_err(format!("Failed to get DB connection: {error}"))
        })?;

        diesel::select(diesel::dsl::exists(
            login_event_model::table
                .filter(login_event_model::user_id.eq(user_id))
                .filter(login_event_model::alert_sent.eq(true))
                .filter(
                    login_event_model::fingerprint.eq(fingerprint.to_string()),
                )
                .filter(login_event_model::ip.eq(ip.to_string()))
                .filter(login_event_model::created_at.ge(since)),
        ))
        .get_result::<bool>(conn)
        .map_err(|error| {
            fetching_err(format!("Failed to check sent alerts: {error}"))
        })
    }
}
