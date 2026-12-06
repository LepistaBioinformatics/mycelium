//! Whether pending invitations grant access on this instance (GLA-15)
//!
//! One policy per process, built at boot and shared by every worker. Once
//! read, the stored value is read again at most once per TTL; a change made
//! on another pod applies here within that bound. Until a first read
//! succeeds, it is retried every few seconds.

use actix_web::{web, HttpRequest};
use myc_core::{
    domain::entities::InstanceSettingsFetching,
    use_cases::super_users::staff::instance::fetch_license_verification,
};
use myc_http_tools::Profile;
use mycelium_base::utils::errors::MappedErrors;
use std::{sync::Arc, time::Duration};
use tokio::{sync::RwLock, time::Instant};

/// How long a read of the stored policy is trusted
pub(crate) const LICENSE_VERIFICATION_TTL: Duration = Duration::from_secs(30);

/// How long to wait before reading again when no read ever succeeded
pub(crate) const LICENSE_VERIFICATION_UNKNOWN_RETRY: Duration =
    Duration::from_secs(3);

/// The cached license verification policy of the instance
pub(crate) struct LicenseVerificationPolicy {
    settings: Arc<dyn InstanceSettingsFetching>,
    ttl: Duration,
    unknown_retry: Duration,
    last_read: RwLock<Option<PolicyRead>>,
}

#[derive(Clone, Copy)]
struct PolicyRead {
    require_verified_licenses: bool,
    read_at: Instant,

    /// Whether the value came from the store (or a write), rather than the
    /// default taken while the store was never readable
    known: bool,
}

impl PolicyRead {
    fn known(require_verified_licenses: bool) -> Self {
        Self {
            require_verified_licenses,
            read_at: Instant::now(),
            known: true,
        }
    }

    fn unknown() -> Self {
        Self {
            require_verified_licenses: false,
            read_at: Instant::now(),
            known: false,
        }
    }
}

impl LicenseVerificationPolicy {
    pub(crate) fn new(settings: Arc<dyn InstanceSettingsFetching>) -> Self {
        Self::with_timings(
            settings,
            LICENSE_VERIFICATION_TTL,
            LICENSE_VERIFICATION_UNKNOWN_RETRY,
        )
    }

    pub(crate) fn with_timings(
        settings: Arc<dyn InstanceSettingsFetching>,
        ttl: Duration,
        unknown_retry: Duration,
    ) -> Self {
        Self {
            settings,
            ttl,
            unknown_retry,
            last_read: RwLock::new(None),
        }
    }

    /// Whether only accepted invitations grant access
    ///
    /// Reads the stored value when the last read is older than the TTL.
    ///
    /// A failed read is logged. After a successful read it keeps that value
    /// and the next attempt waits for the TTL, so an outage does not add a
    /// database call to every request. With no successful read yet (a fresh
    /// pod during an outage) it answers off (D1) without remembering that as
    /// a known value, and reads again after `unknown_retry`, a few seconds,
    /// so a recovery is picked up quickly.
    #[tracing::instrument(name = "requires_accepted_licenses", skip_all)]
    pub(crate) async fn requires_accepted_licenses(&self) -> bool {
        if let Some(required) = self.fresh_value().await {
            return required;
        }

        let stored = fetch_license_verification(Box::new(&*self.settings))
            .await
            .map(|setting| setting.require_verified_licenses);

        let mut last_read = self.last_read.write().await;
        let read = match stored {
            Ok(required) => PolicyRead::known(required),
            Err(err) => read_after_failure(*last_read, err),
        };

        *last_read = Some(read);

        read.require_verified_licenses
    }

    /// The last value read, unless older than the TTL (or than
    /// `unknown_retry` when no read succeeded yet)
    async fn fresh_value(&self) -> Option<bool> {
        let read = (*self.last_read.read().await)?;

        let trusted_for = match read.known {
            true => self.ttl,
            false => self.unknown_retry,
        };

        (read.read_at.elapsed() < trusted_for)
            .then_some(read.require_verified_licenses)
    }

    /// Take a value just written, without waiting for the TTL
    #[tracing::instrument(name = "refresh_with", skip_all)]
    pub(crate) async fn refresh_with(&self, require_verified_licenses: bool) {
        *self.last_read.write().await =
            Some(PolicyRead::known(require_verified_licenses));
    }
}

/// The last known value, or the off default when none was read yet; the
/// default is never taken for a known value
fn read_after_failure(
    last_read: Option<PolicyRead>,
    err: MappedErrors,
) -> PolicyRead {
    let kept = last_read
        .filter(|read| read.known)
        .map(|read| read.require_verified_licenses);

    tracing::error!(
        %err,
        ?kept,
        "license verification policy unreadable; keeping the last known \
         value, or off when none was read yet"
    );

    kept.map_or_else(PolicyRead::unknown, PolicyRead::known)
}

/// The policy registered in the app, if any
pub(crate) fn registered_policy(
    req: &HttpRequest,
) -> Option<&web::Data<LicenseVerificationPolicy>> {
    req.app_data::<web::Data<LicenseVerificationPolicy>>()
}

/// Mark the profile so that its filters ignore pending licenses when the
/// instance requires accepted invitations
///
/// No registered policy means off, as with nothing stored. `main` always
/// registers one, so its absence is a wiring error and is logged as such;
/// some tests rely on the profile coming back unchanged.
#[tracing::instrument(name = "apply_license_verification", skip_all)]
pub(crate) async fn apply_license_verification(
    profile: Profile,
    req: &HttpRequest,
) -> Profile {
    let Some(policy) = registered_policy(req) else {
        tracing::error!(
            "no license verification policy registered; pending invitations \
             grant access"
        );

        return profile;
    };

    match policy.requires_accepted_licenses().await {
        true => profile.requiring_accepted_licenses(),
        false => profile,
    }
}

#[cfg(test)]
mod tests;
