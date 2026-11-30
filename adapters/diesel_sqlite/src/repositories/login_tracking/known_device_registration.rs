use super::{
    login_timestamp_to_text::login_timestamp_to_text,
    map_known_device_row::{known_device_from_row, known_device_to_row},
    refresh_known_device::refresh_known_device,
};
use crate::{
    config::SqliteDbPoolProvider, schema::known_device as known_device_model,
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{login_tracking::KnownDevice, native_error_codes::NativeErrorCodes},
    entities::KnownDeviceRegistration,
};
use mycelium_base::utils::errors::{creation_err, deletion_err, MappedErrors};
use shaku::Component;
use std::sync::Arc;

#[derive(Component)]
#[shaku(interface = KnownDeviceRegistration)]
pub struct KnownDeviceRegistrationSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl KnownDeviceRegistration for KnownDeviceRegistrationSqlDbRepository {
    #[tracing::instrument(name = "upsert_known_device", skip_all)]
    async fn upsert(
        &self,
        device: KnownDevice,
    ) -> Result<KnownDevice, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            creation_err(format!("Failed to get DB connection: {error}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let row = known_device_to_row(&device);

        let stored = conn
            .immediate_transaction(|conn| {
                refresh_known_device(conn, &device, &row)
            })
            .map_err(|error| {
                creation_err(format!("Failed to upsert known device: {error}"))
            })?;

        known_device_from_row(stored)
    }

    #[tracing::instrument(name = "purge_unseen_known_devices", skip_all)]
    async fn purge_unseen_since(
        &self,
        cutoff: DateTime<Utc>,
    ) -> Result<u64, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            deletion_err(format!("Failed to get DB connection: {error}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let deleted = diesel::delete(
            known_device_model::table.filter(
                known_device_model::last_seen_at
                    .lt(login_timestamp_to_text(&cutoff)),
            ),
        )
        .execute(conn)
        .map_err(|error| {
            deletion_err(format!("Failed to purge known devices: {error}"))
        })?;

        Ok(deleted as u64)
    }
}

// ? ---------------------------------------------------------------------------
// ? TESTS
// ? ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::super::{
        login_tracking_fixtures::*, KnownDeviceFetchingSqlDbRepository,
    };
    use super::*;
    use crate::test_support::setup_temp_db;

    use myc_core::domain::{
        dtos::login_tracking::LoginChannel, entities::KnownDeviceFetching,
    };

    #[tokio::test]
    async fn upsert_by_digest_refreshes_and_keeps_identity(
    ) -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let user_id = {
            let mut conn = db.provider.get_pool().get().unwrap();
            insert_user(&mut conn)
        };
        let registration = KnownDeviceRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };

        let first = registration
            .upsert(device(user_id, Some("digest-01"), chrome_windows(), at(0)))
            .await?;

        let mut later =
            device(user_id, Some("digest-01"), firefox_linux(), at(9));
        later.last_country_code = Some("BR".into());

        let refreshed = registration.upsert(later).await?;

        assert_eq!(refreshed.id, first.id);
        assert_eq!(refreshed.first_seen_at, at(0));
        assert_eq!(refreshed.last_seen_at, at(9));
        assert_eq!(refreshed.fingerprint, firefox_linux());
        assert_eq!(refreshed.last_country_code.as_deref(), Some("BR"));

        Ok(())
    }

    #[tokio::test]
    async fn upsert_without_digest_refreshes_the_fingerprint_row(
    ) -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let user_id = {
            let mut conn = db.provider.get_pool().get().unwrap();
            insert_user(&mut conn)
        };
        let registration = KnownDeviceRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = KnownDeviceFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };

        let first = registration
            .upsert(device(user_id, None, chrome_windows(), at(0)))
            .await?;
        let refreshed = registration
            .upsert(device(user_id, None, chrome_windows(), at(3)))
            .await?;
        let mut telegram = device(user_id, None, chrome_windows(), at(4));
        telegram.channel = LoginChannel::Telegram;
        registration.upsert(telegram).await?;

        assert_eq!(refreshed.id, first.id);
        assert_eq!(refreshed.first_seen_at, at(0));
        assert_eq!(refreshed.last_seen_at, at(3));
        assert_eq!(fetching.count_by_user(user_id).await?, 2);

        Ok(())
    }

    #[tokio::test]
    async fn purge_deletes_devices_unseen_since_the_cutoff(
    ) -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let user_id = {
            let mut conn = db.provider.get_pool().get().unwrap();
            insert_user(&mut conn)
        };
        let registration = KnownDeviceRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = KnownDeviceFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };

        registration
            .upsert(device(user_id, Some("old"), chrome_windows(), at(0)))
            .await?;
        registration
            .upsert(device(user_id, Some("new"), chrome_windows(), at(60)))
            .await?;

        assert_eq!(registration.purge_unseen_since(at(30)).await?, 1);
        assert_eq!(fetching.count_by_user(user_id).await?, 1);

        Ok(())
    }

    #[tokio::test]
    async fn devices_cascade_on_user_delete() -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let mut conn = db.provider.get_pool().get().unwrap();
        let user_id = insert_user(&mut conn);
        let registration = KnownDeviceRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = KnownDeviceFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };

        registration
            .upsert(device(user_id, Some("digest-01"), chrome_windows(), at(0)))
            .await?;
        delete_user(&mut conn, user_id);

        assert_eq!(fetching.count_by_user(user_id).await?, 0);

        Ok(())
    }
}
