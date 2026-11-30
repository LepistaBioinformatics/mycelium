use super::{
    devices_without_cookie::devices_without_cookie,
    map_known_device_row::known_device_from_row,
};
use crate::{
    config::SqliteDbPoolProvider, models::known_device::KnownDeviceRow,
    schema::known_device as known_device_model, types::uuid_to_text,
};

use async_trait::async_trait;
use diesel::prelude::*;
use myc_core::domain::{
    dtos::{
        login_tracking::{
            DeviceFingerprint, DeviceIdDigest, KnownDevice, LoginChannel,
        },
        native_error_codes::NativeErrorCodes,
    },
    entities::KnownDeviceFetching,
};
use mycelium_base::utils::errors::{fetching_err, MappedErrors};
use shaku::Component;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Component)]
#[shaku(interface = KnownDeviceFetching)]
pub struct KnownDeviceFetchingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl KnownDeviceFetching for KnownDeviceFetchingSqlDbRepository {
    #[tracing::instrument(name = "find_known_device_by_digest", skip_all)]
    async fn find_by_device_digest(
        &self,
        user_id: Uuid,
        device_id_digest: &DeviceIdDigest,
    ) -> Result<Option<KnownDevice>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            fetching_err(format!("Failed to get DB connection: {error}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        known_device_model::table
            .filter(known_device_model::user_id.eq(uuid_to_text(&user_id)))
            .filter(
                known_device_model::device_id_digest
                    .eq(device_id_digest.as_str()),
            )
            .select(KnownDeviceRow::as_select())
            .first::<KnownDeviceRow>(conn)
            .optional()
            .map_err(|error| {
                fetching_err(format!("Failed to fetch known device: {error}"))
            })?
            .map(known_device_from_row)
            .transpose()
    }

    #[tracing::instrument(name = "find_known_device_by_fingerprint", skip_all)]
    async fn find_by_fingerprint(
        &self,
        user_id: Uuid,
        fingerprint: DeviceFingerprint,
        channel: LoginChannel,
    ) -> Result<Option<KnownDevice>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            fetching_err(format!("Failed to get DB connection: {error}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        devices_without_cookie(user_id, fingerprint, channel)
            .select(KnownDeviceRow::as_select())
            .first::<KnownDeviceRow>(conn)
            .optional()
            .map_err(|error| {
                fetching_err(format!("Failed to fetch known device: {error}"))
            })?
            .map(known_device_from_row)
            .transpose()
    }

    #[tracing::instrument(name = "count_known_devices_by_user", skip_all)]
    async fn count_by_user(&self, user_id: Uuid) -> Result<u64, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|error| {
            fetching_err(format!("Failed to get DB connection: {error}"))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let count = known_device_model::table
            .filter(known_device_model::user_id.eq(uuid_to_text(&user_id)))
            .select(diesel::dsl::count_star())
            .first::<i64>(conn)
            .map_err(|error| {
                fetching_err(format!("Failed to count known devices: {error}"))
            })?;

        u64::try_from(count).map_err(fetching_err)
    }
}

// ? ---------------------------------------------------------------------------
// ? TESTS
// ? ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::super::{
        login_tracking_fixtures::*, KnownDeviceRegistrationSqlDbRepository,
    };
    use super::*;
    use crate::test_support::setup_temp_db;

    use myc_core::domain::entities::KnownDeviceRegistration;

    #[tokio::test]
    async fn finds_by_digest_only_for_the_owner() -> Result<(), MappedErrors> {
        let db = setup_temp_db();
        let (owner, other) = {
            let mut conn = db.provider.get_pool().get().unwrap();
            (insert_user(&mut conn), insert_user(&mut conn))
        };
        let registration = KnownDeviceRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = KnownDeviceFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };

        registration
            .upsert(device(owner, Some("digest-01"), chrome_windows(), at(0)))
            .await?;

        let digest = DeviceIdDigest::from_stored("digest-01".into());
        let found = fetching.find_by_device_digest(owner, &digest).await?;

        assert_eq!(found.unwrap().fingerprint, chrome_windows());
        assert!(fetching
            .find_by_device_digest(other, &digest)
            .await?
            .is_none());

        Ok(())
    }

    #[tokio::test]
    async fn finds_the_latest_cookieless_device_by_fingerprint_and_channel(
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
            .upsert(device(user_id, Some("digest-01"), chrome_windows(), at(0)))
            .await?;

        assert!(fetching
            .find_by_fingerprint(
                user_id,
                chrome_windows(),
                LoginChannel::HostedLogin
            )
            .await?
            .is_none());

        registration
            .upsert(device(user_id, None, chrome_windows(), at(5)))
            .await?;

        let found = fetching
            .find_by_fingerprint(
                user_id,
                chrome_windows(),
                LoginChannel::HostedLogin,
            )
            .await?
            .unwrap();

        assert!(found.device_id_digest.is_none());
        assert_eq!(found.last_seen_at, at(5));
        assert!(fetching
            .find_by_fingerprint(
                user_id,
                chrome_windows(),
                LoginChannel::Telegram
            )
            .await?
            .is_none());
        assert_eq!(fetching.count_by_user(user_id).await?, 2);

        Ok(())
    }
}
