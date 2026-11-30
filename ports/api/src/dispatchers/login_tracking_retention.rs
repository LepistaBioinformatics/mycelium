use chrono::{DateTime, Duration, Utc};
use myc_core::{
    domain::entities::{KnownDeviceRegistration, LoginEventRegistration},
    models::LoginTrackingConfig,
};

/// Minimum time between two purges of the login tracking tables.
const PURGE_INTERVAL_IN_HOURS: i64 = 1;

/// Retention of the login events and known devices, run from the email
/// dispatcher tick
///
/// At most once per hour, however short the dispatcher interval is, login
/// events older than `eventRetentionDays` and known devices unseen for
/// `deviceCookieLifetimeDays` are deleted. A failed purge is logged and
/// counts as the run of its hour, so a broken database is not hammered on
/// every tick; it never stops the dispatcher loop.
pub(crate) struct LoginTrackingRetention {
    event_retention_days: u32,
    device_lifetime_days: u32,
    last_purge: Option<DateTime<Utc>>,
}

impl LoginTrackingRetention {
    pub(crate) fn new(config: &LoginTrackingConfig) -> Self {
        Self {
            event_retention_days: config.event_retention_days,
            device_lifetime_days: config.device_cookie_lifetime_days,
            last_purge: None,
        }
    }

    /// Purge the expired rows when the last purge is an hour old or more
    #[tracing::instrument(name = "purge_login_tracking", skip_all)]
    pub(crate) async fn purge_if_due(
        &mut self,
        now: DateTime<Utc>,
        event_repository: &dyn LoginEventRegistration,
        device_repository: &dyn KnownDeviceRegistration,
    ) {
        if !self.is_due(now) {
            return;
        }

        self.last_purge = Some(now);

        self.purge_events(now, event_repository).await;
        self.purge_devices(now, device_repository).await;
    }

    async fn purge_events(
        &self,
        now: DateTime<Utc>,
        repository: &dyn LoginEventRegistration,
    ) {
        let cutoff = now - Duration::days(i64::from(self.event_retention_days));

        match repository.purge_older_than(cutoff).await {
            Ok(0) => (),
            Ok(purged) => {
                tracing::info!("'{purged}' login events purged by retention")
            }
            Err(err) => {
                tracing::error!("Login event retention purge failed: {err}")
            }
        }
    }

    async fn purge_devices(
        &self,
        now: DateTime<Utc>,
        repository: &dyn KnownDeviceRegistration,
    ) {
        let cutoff = now - Duration::days(i64::from(self.device_lifetime_days));

        match repository.purge_unseen_since(cutoff).await {
            Ok(0) => (),
            Ok(purged) => {
                tracing::info!("'{purged}' known devices purged by retention")
            }
            Err(err) => {
                tracing::error!("Known device retention purge failed: {err}")
            }
        }
    }

    fn is_due(&self, now: DateTime<Utc>) -> bool {
        let Some(last_purge) = self.last_purge else {
            return true;
        };

        now - last_purge >= Duration::hours(PURGE_INTERVAL_IN_HOURS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use myc_core::domain::dtos::login_tracking::{KnownDevice, LoginEvent};
    use mycelium_base::utils::errors::{fetching_err, MappedErrors};
    use std::sync::Mutex;

    /// Records every cutoff it is asked to purge, failing when told to.
    #[derive(Default)]
    struct CountingRepository {
        cutoffs: Mutex<Vec<DateTime<Utc>>>,
        fails: bool,
    }

    impl CountingRepository {
        fn record(&self, cutoff: DateTime<Utc>) -> Result<u64, MappedErrors> {
            self.cutoffs.lock().unwrap().push(cutoff);

            if self.fails {
                return fetching_err("database unavailable").as_error();
            }

            Ok(3)
        }

        fn cutoffs(&self) -> Vec<DateTime<Utc>> {
            self.cutoffs.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl LoginEventRegistration for CountingRepository {
        async fn create(&self, _: LoginEvent) -> Result<(), MappedErrors> {
            unreachable!()
        }

        async fn purge_older_than(
            &self,
            cutoff: DateTime<Utc>,
        ) -> Result<u64, MappedErrors> {
            self.record(cutoff)
        }
    }

    #[async_trait]
    impl KnownDeviceRegistration for CountingRepository {
        async fn upsert(
            &self,
            _: KnownDevice,
        ) -> Result<KnownDevice, MappedErrors> {
            unreachable!()
        }

        async fn purge_unseen_since(
            &self,
            cutoff: DateTime<Utc>,
        ) -> Result<u64, MappedErrors> {
            self.record(cutoff)
        }
    }

    fn minutes(count: i64) -> Duration {
        Duration::minutes(count)
    }

    fn config(events: u32, devices: u32) -> LoginTrackingConfig {
        LoginTrackingConfig {
            event_retention_days: events,
            device_cookie_lifetime_days: devices,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn purges_once_per_hour_of_ticks() {
        let events = CountingRepository::default();
        let devices = CountingRepository::default();
        let mut retention = LoginTrackingRetention::new(&config(180, 400));
        let start = Utc::now();

        for tick in [0, 1, 30, 59] {
            retention
                .purge_if_due(start + minutes(tick), &events, &devices)
                .await;
        }

        assert_eq!(events.cutoffs().len(), 1);
        assert_eq!(devices.cutoffs().len(), 1);

        for tick in [60, 61, 121] {
            retention
                .purge_if_due(start + minutes(tick), &events, &devices)
                .await;
        }

        assert_eq!(events.cutoffs().len(), 3);
        assert_eq!(devices.cutoffs().len(), 3);
    }

    #[tokio::test]
    async fn cutoffs_come_from_the_config() {
        let events = CountingRepository::default();
        let devices = CountingRepository::default();
        let mut retention = LoginTrackingRetention::new(&config(30, 400));
        let start = Utc::now();

        retention.purge_if_due(start, &events, &devices).await;
        retention
            .purge_if_due(start + minutes(60), &events, &devices)
            .await;

        let event_cutoffs = events.cutoffs();
        let device_cutoffs = devices.cutoffs();

        assert_eq!(event_cutoffs[0], start - Duration::days(30));
        assert_eq!(event_cutoffs[1], start + minutes(60) - Duration::days(30));
        assert_eq!(device_cutoffs[0], start - Duration::days(400));
        assert_eq!(
            device_cutoffs[1],
            start + minutes(60) - Duration::days(400)
        );
    }

    #[tokio::test]
    async fn a_failed_purge_is_survived_and_retried_next_hour() {
        let events = CountingRepository {
            fails: true,
            ..Default::default()
        };
        let devices = CountingRepository::default();
        let mut retention = LoginTrackingRetention::new(&config(7, 7));
        let start = Utc::now();

        retention.purge_if_due(start, &events, &devices).await;
        retention
            .purge_if_due(start + minutes(5), &events, &devices)
            .await;
        retention
            .purge_if_due(start + minutes(65), &events, &devices)
            .await;

        assert_eq!(events.cutoffs().len(), 2);
        assert_eq!(devices.cutoffs().len(), 2);
    }
}
