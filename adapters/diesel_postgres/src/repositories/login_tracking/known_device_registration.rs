use super::{
    map_known_device_row::{known_device_from_row, known_device_to_row},
    refresh_device_by_digest::refresh_device_by_digest,
    refresh_device_by_fingerprint::refresh_device_by_fingerprint,
};
use crate::{
    models::config::DbPoolProvider, schema::known_device as known_device_model,
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use myc_core::domain::{
    dtos::login_tracking::KnownDevice, entities::KnownDeviceRegistration,
};
use mycelium_base::utils::errors::{creation_err, deletion_err, MappedErrors};
use shaku::Component;
use std::sync::Arc;

#[derive(Component)]
#[shaku(interface = KnownDeviceRegistration)]
pub struct KnownDeviceRegistrationSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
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
        })?;

        let row = known_device_to_row(&device);

        let stored = match device.device_id_digest {
            Some(_) => refresh_device_by_digest(conn, &row),
            None => refresh_device_by_fingerprint(conn, &device, &row),
        }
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
        })?;

        let deleted = diesel::delete(
            known_device_model::table
                .filter(known_device_model::last_seen_at.lt(cutoff)),
        )
        .execute(conn)
        .map_err(|error| {
            deletion_err(format!("Failed to purge known devices: {error}"))
        })?;

        Ok(deleted as u64)
    }
}
