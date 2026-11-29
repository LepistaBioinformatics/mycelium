use crate::domain::dtos::login_tracking::{
    DeviceFingerprint, DeviceIdDigest, KnownDevice, LoginChannel,
};

use async_trait::async_trait;
#[cfg(test)]
use mockall::automock;
use mycelium_base::utils::errors::MappedErrors;
use shaku::Interface;
use uuid::Uuid;

#[cfg_attr(test, automock)]
#[async_trait]
pub trait KnownDeviceFetching: Interface + Send + Sync {
    /// The user's device carrying this device cookie digest
    async fn find_by_device_digest(
        &self,
        user_id: Uuid,
        device_id_digest: &DeviceIdDigest,
    ) -> Result<Option<KnownDevice>, MappedErrors>;

    /// The user's device without a cookie digest seen with this fingerprint
    /// on this channel (logins without a device cookie), the most recently
    /// seen one when several match
    ///
    /// Devices with a digest never match: a login that drops the cookie must
    /// not pass for the cookie-bearing device of the same browser family.
    async fn find_by_fingerprint(
        &self,
        user_id: Uuid,
        fingerprint: DeviceFingerprint,
        channel: LoginChannel,
    ) -> Result<Option<KnownDevice>, MappedErrors>;

    /// How many devices are recorded for the user
    async fn count_by_user(&self, user_id: Uuid) -> Result<u64, MappedErrors>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_matches_the_device_digest() -> Result<(), MappedErrors> {
        let digest = DeviceIdDigest::from_stored("digest-01".into());
        let mut repository = MockKnownDeviceFetching::new();

        repository
            .expect_find_by_device_digest()
            .withf(|_, device_id_digest| {
                device_id_digest.as_str() == "digest-01"
            })
            .returning(|_, _| Ok(None));
        repository.expect_count_by_user().returning(|_| Ok(2));

        let user_id = Uuid::new_v4();

        assert!(repository
            .find_by_device_digest(user_id, &digest)
            .await?
            .is_none());
        assert_eq!(repository.count_by_user(user_id).await?, 2);

        Ok(())
    }
}
