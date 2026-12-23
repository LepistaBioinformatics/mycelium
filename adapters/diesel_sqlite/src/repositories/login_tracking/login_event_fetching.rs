use super::{
    login_timestamp_to_text::login_timestamp_to_text,
    map_login_event_row::login_event_from_row,
};
use crate::{
    config::SqliteDbPoolProvider, models::login_event::LoginEventRow,
    schema::login_event as login_event_model, types::uuid_to_text,
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{
        login_tracking::{DeviceFingerprint, LoginEvent},
        native_error_codes::NativeErrorCodes,
    },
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
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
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
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let user_events = login_event_model::table
            .filter(login_event_model::user_id.eq(uuid_to_text(&user_id)));

        let total = user_events
            .clone()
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
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        diesel::select(diesel::dsl::exists(
            login_event_model::table
                .filter(login_event_model::user_id.eq(uuid_to_text(&user_id)))
                .filter(login_event_model::alert_sent.eq(true))
                .filter(
                    login_event_model::fingerprint.eq(fingerprint.to_string()),
                )
                .filter(login_event_model::ip.eq(ip.to_string()))
                .filter(
                    login_event_model::created_at
                        .ge(login_timestamp_to_text(&since)),
                ),
        ))
        .get_result::<bool>(conn)
        .map_err(|error| {
            fetching_err(format!("Failed to check sent alerts: {error}"))
        })
    }
}

// ? ---------------------------------------------------------------------------
// ? TESTS
// ? ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::super::{
        login_tracking_fixtures::*, LoginEventRegistrationSqlDbRepository,
    };
    use super::*;
    use crate::test_support::setup_temp_db;

    use myc_core::domain::{
        dtos::login_tracking::LoginLocation, entities::LoginEventRegistration,
    };

    #[tokio::test]
    async fn lists_the_users_events_newest_first_paginated(
    ) -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let (user_id, other) = {
            let mut conn = db.provider.get_pool().get().unwrap();
            (insert_user(&mut conn), insert_user(&mut conn))
        };
        let registration = LoginEventRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = LoginEventFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };

        for minute in [0, 20, 10] {
            let mut login = event(
                user_id,
                chrome_windows(),
                "203.0.113.9",
                false,
                at(minute),
            );
            login.location = Some(LoginLocation {
                country_code: "BR".into(),
                city: Some("Recife".into()),
            });
            registration.create(login).await?;
        }
        registration
            .create(event(
                other,
                chrome_windows(),
                "203.0.113.9",
                false,
                at(30),
            ))
            .await?;

        let FetchManyResponseKind::FoundPaginated { count, records, .. } =
            fetching.list_by_user(user_id, 2, 0).await?
        else {
            panic!("expected a paginated response");
        };

        assert_eq!(count, 3);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].created_at, at(20));
        assert_eq!(records[1].created_at, at(10));
        assert_eq!(records[0].ip, Some("203.0.113.9".parse().unwrap()));
        assert_eq!(
            records[0].location.as_ref().unwrap().city.as_deref(),
            Some("Recife")
        );

        let FetchManyResponseKind::FoundPaginated { records, .. } =
            fetching.list_by_user(user_id, 2, 2).await?
        else {
            panic!("expected a paginated response");
        };

        assert_eq!(records.len(), 1);
        assert_eq!(records[0].created_at, at(0));

        Ok(())
    }

    #[tokio::test]
    async fn dedup_matches_only_sent_alerts_with_same_fingerprint_and_ip(
    ) -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let user_id = {
            let mut conn = db.provider.get_pool().get().unwrap();
            insert_user(&mut conn)
        };
        let registration = LoginEventRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = LoginEventFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let ip: IpAddr = "203.0.113.9".parse().unwrap();

        registration
            .create(event(
                user_id,
                chrome_windows(),
                "203.0.113.9",
                false,
                at(50),
            ))
            .await?;

        assert!(
            !fetching
                .exists_sent_alert_since(user_id, chrome_windows(), ip, at(0))
                .await?
        );

        registration
            .create(event(
                user_id,
                chrome_windows(),
                "203.0.113.9",
                true,
                at(10),
            ))
            .await?;

        let other_ip: IpAddr = "198.51.100.7".parse().unwrap();

        assert!(
            fetching
                .exists_sent_alert_since(user_id, chrome_windows(), ip, at(0))
                .await?
        );
        assert!(
            !fetching
                .exists_sent_alert_since(user_id, chrome_windows(), ip, at(11))
                .await?
        );
        assert!(
            !fetching
                .exists_sent_alert_since(user_id, firefox_linux(), ip, at(0))
                .await?
        );
        assert!(
            !fetching
                .exists_sent_alert_since(
                    user_id,
                    chrome_windows(),
                    other_ip,
                    at(0)
                )
                .await?
        );

        Ok(())
    }

    #[tokio::test]
    async fn purge_and_cascade_delete_events() -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let mut conn = db.provider.get_pool().get().unwrap();
        let user_id = insert_user(&mut conn);
        let registration = LoginEventRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = LoginEventFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };

        for minute in [0, 60] {
            registration
                .create(event(
                    user_id,
                    chrome_windows(),
                    "::1",
                    false,
                    at(minute),
                ))
                .await?;
        }

        assert_eq!(registration.purge_older_than(at(30)).await?, 1);

        delete_user(&mut conn, user_id);

        assert!(matches!(
            fetching.list_by_user(user_id, 10, 0).await?,
            FetchManyResponseKind::NotFound
        ));

        Ok(())
    }

    #[tokio::test]
    async fn round_trips_the_address_used() -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let user_id = {
            let mut conn = db.provider.get_pool().get().unwrap();
            insert_user(&mut conn)
        };
        let registration = LoginEventRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = LoginEventFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let mut with_email =
            event(user_id, chrome_windows(), "203.0.113.9", false, at(10));
        with_email.email =
            Some(myc_core::domain::dtos::email::Email::from_string(
                "user-02@example.com".to_string(),
            )?);
        let without_email =
            event(user_id, chrome_windows(), "203.0.113.9", false, at(0));

        registration.create(with_email.clone()).await?;
        registration.create(without_email.clone()).await?;

        let FetchManyResponseKind::FoundPaginated { records, .. } =
            fetching.list_by_user(user_id, 10, 0).await?
        else {
            panic!("expected a paginated result");
        };

        assert_eq!(records, vec![with_email, without_email]);

        Ok(())
    }
}
