use crate::domain::{
    dtos::login_tracking::{
        DeviceFingerprint, KnownDevice, LoginChannel, LoginClientContext,
    },
    entities::KnownDeviceFetching,
};

use mycelium_base::utils::errors::MappedErrors;
use uuid::Uuid;

/// The recorded device a login is compared against
///
/// A login with a device cookie matches the device with the same cookie
/// digest. A login without one matches a cookie-less device with the same
/// fingerprint on the same channel.
pub(super) async fn find_matching_known_device(
    user_id: Uuid,
    context: &LoginClientContext,
    fingerprint: DeviceFingerprint,
    channel: LoginChannel,
    known_device_fetching_repo: &dyn KnownDeviceFetching,
) -> Result<Option<KnownDevice>, MappedErrors> {
    let Some(digest) = &context.device_id_digest else {
        return known_device_fetching_repo
            .find_by_fingerprint(user_id, fingerprint, channel)
            .await;
    };

    known_device_fetching_repo
        .find_by_device_digest(user_id, digest)
        .await
}
