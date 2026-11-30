use super::{
    devices_without_cookie::devices_without_cookie,
    map_known_device_row::known_device_from_row,
};
use crate::{
    models::{config::DbPoolProvider, known_device::KnownDeviceRow},
    schema::known_device as known_device_model,
};

use async_trait::async_trait;
use diesel::prelude::*;
use myc_core::domain::{
    dtos::login_tracking::{
        DeviceFingerprint, DeviceIdDigest, KnownDevice, LoginChannel,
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
    pub db_config: Arc<dyn DbPoolProvider>,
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
        })?;

        known_device_model::table
            .filter(known_device_model::user_id.eq(user_id))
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
        })?;

        let count = known_device_model::table
            .filter(known_device_model::user_id.eq(user_id))
            .select(diesel::dsl::count_star())
            .first::<i64>(conn)
            .map_err(|error| {
                fetching_err(format!("Failed to count known devices: {error}"))
            })?;

        u64::try_from(count).map_err(fetching_err)
    }
}
