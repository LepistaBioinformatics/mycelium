use crate::domain::dtos::login_tracking::KnownDevice;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
#[cfg(test)]
use mockall::automock;
use mycelium_base::utils::errors::MappedErrors;
use shaku::Interface;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait KnownDeviceRegistration: Interface + Send + Sync {
    /// Insert the device, or refresh the existing one
    ///
    /// The existing row is the user's row with the same device cookie
    /// digest or, without a digest, the row `find_by_fingerprint` returns.
    /// A refresh keeps its `id` and `first_seen_at` and takes the
    /// fingerprint, `last_seen_at` and `last_country_code` of `device`.
    async fn upsert(
        &self,
        device: KnownDevice,
    ) -> Result<KnownDevice, MappedErrors>;

    /// Delete the devices last seen before `cutoff`, returning how many
    async fn purge_unseen_since(
        &self,
        cutoff: DateTime<Utc>,
    ) -> Result<u64, MappedErrors>;
}
