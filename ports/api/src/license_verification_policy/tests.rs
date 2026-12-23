use super::*;

use actix_web::test::TestRequest;
use async_trait::async_trait;
use chrono::Local;
use myc_core::domain::dtos::{
    instance_settings::{InstanceSetting, LICENSE_VERIFICATION_KEY},
    profile::LicenseVerification,
};
use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{fetching_err, MappedErrors},
};
use std::sync::Mutex;

/// Answers the queued outcomes in order, then repeats the last one
struct ScriptedSettings {
    answers: Mutex<Vec<Option<bool>>>,
    reads: Mutex<usize>,
}

impl ScriptedSettings {
    /// `Some(value)` is a stored value, `None` a database error
    fn new(answers: Vec<Option<bool>>) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers),
            reads: Mutex::new(0),
        })
    }

    fn reads(&self) -> usize {
        *self.reads.lock().unwrap()
    }
}

#[async_trait]
impl InstanceSettingsFetching for ScriptedSettings {
    async fn get(
        &self,
        key: String,
    ) -> Result<FetchResponseKind<InstanceSetting, ()>, MappedErrors> {
        assert_eq!(key, LICENSE_VERIFICATION_KEY);
        *self.reads.lock().unwrap() += 1;

        let mut answers = self.answers.lock().unwrap();
        let answer = match answers.len() {
            1 => answers[0],
            _ => answers.remove(0),
        };

        let Some(value) = answer else {
            return fetching_err("database unreachable").as_error();
        };

        Ok(FetchResponseKind::Found(InstanceSetting {
            key,
            value: serde_json::json!(value),
            created_by: None,
            updated_by: None,
            created: Local::now(),
            updated: None,
        }))
    }
}

struct NothingStored;

#[async_trait]
impl InstanceSettingsFetching for NothingStored {
    async fn get(
        &self,
        _: String,
    ) -> Result<FetchResponseKind<InstanceSetting, ()>, MappedErrors> {
        Ok(FetchResponseKind::NotFound(None))
    }
}

fn policy(
    settings: Arc<ScriptedSettings>,
    ttl: Duration,
) -> LicenseVerificationPolicy {
    LicenseVerificationPolicy::with_timings(settings, ttl, ttl)
}

const LONG: Duration = Duration::from_secs(3600);

#[tokio::test]
async fn nothing_stored_is_off() {
    let policy = LicenseVerificationPolicy::new(Arc::new(NothingStored));

    assert!(!policy.requires_accepted_licenses().await);
}

#[tokio::test]
async fn a_read_is_trusted_until_the_ttl() {
    let settings = ScriptedSettings::new(vec![Some(true), Some(false)]);
    let policy = policy(settings.clone(), LONG);

    assert!(policy.requires_accepted_licenses().await);
    assert!(policy.requires_accepted_licenses().await);
    assert_eq!(settings.reads(), 1);
}

#[tokio::test]
async fn an_expired_read_is_read_again() {
    let settings = ScriptedSettings::new(vec![Some(true), Some(false)]);
    let policy = policy(settings.clone(), Duration::ZERO);

    assert!(policy.requires_accepted_licenses().await);
    assert!(!policy.requires_accepted_licenses().await);
    assert_eq!(settings.reads(), 2);
}

#[tokio::test]
async fn a_read_error_keeps_the_last_value() {
    let settings = ScriptedSettings::new(vec![Some(true), None]);
    let policy = policy(settings.clone(), Duration::ZERO);

    assert!(policy.requires_accepted_licenses().await);
    assert!(policy.requires_accepted_licenses().await);
    assert_eq!(settings.reads(), 2);
}

#[tokio::test]
async fn a_read_error_without_a_last_value_is_off() {
    let policy = policy(ScriptedSettings::new(vec![None]), Duration::ZERO);

    assert!(!policy.requires_accepted_licenses().await);
}

#[tokio::test]
async fn a_read_error_after_a_real_read_waits_for_the_ttl() {
    let ttl = Duration::from_secs(10);
    let settings = ScriptedSettings::new(vec![Some(true), None, Some(false)]);
    let policy = LicenseVerificationPolicy::with_timings(
        settings.clone(),
        ttl,
        Duration::ZERO,
    );

    assert!(policy.requires_accepted_licenses().await);
    policy.last_read.write().await.as_mut().unwrap().read_at -= ttl;

    assert!(policy.requires_accepted_licenses().await);
    assert!(policy.requires_accepted_licenses().await);
    assert_eq!(settings.reads(), 2);
}

#[tokio::test]
async fn a_fresh_pod_in_an_outage_is_off_then_picks_up_the_recovery() {
    let settings = ScriptedSettings::new(vec![None, None, Some(true)]);
    let policy = LicenseVerificationPolicy::with_timings(
        settings.clone(),
        LONG,
        Duration::ZERO,
    );

    assert!(!policy.requires_accepted_licenses().await);
    assert!(!policy.requires_accepted_licenses().await);
    assert!(policy.requires_accepted_licenses().await);
    assert_eq!(settings.reads(), 3);
}

#[tokio::test]
async fn the_off_default_is_never_kept_as_a_known_value() {
    let settings = ScriptedSettings::new(vec![None, None]);
    let policy = LicenseVerificationPolicy::with_timings(
        settings.clone(),
        LONG,
        Duration::ZERO,
    );

    assert!(!policy.requires_accepted_licenses().await);
    assert!(!policy.requires_accepted_licenses().await);

    let last = (*policy.last_read.read().await).unwrap();
    assert!(!last.known);
    assert_eq!(settings.reads(), 2);
}

#[tokio::test]
async fn without_a_real_read_the_retry_waits_seconds_not_the_ttl() {
    let settings = ScriptedSettings::new(vec![None, Some(true)]);
    let policy = LicenseVerificationPolicy::new(settings.clone());

    assert!(!policy.requires_accepted_licenses().await);
    assert!(!policy.requires_accepted_licenses().await);
    assert_eq!(settings.reads(), 1);

    policy.last_read.write().await.as_mut().unwrap().read_at -=
        LICENSE_VERIFICATION_UNKNOWN_RETRY;

    assert!(policy.requires_accepted_licenses().await);
    assert_eq!(settings.reads(), 2);
    assert!(LICENSE_VERIFICATION_UNKNOWN_RETRY < LICENSE_VERIFICATION_TTL);
}

#[tokio::test]
async fn refresh_applies_at_once() {
    let settings = ScriptedSettings::new(vec![Some(false)]);
    let policy = policy(settings.clone(), LONG);

    assert!(!policy.requires_accepted_licenses().await);
    policy.refresh_with(true).await;

    assert!(policy.requires_accepted_licenses().await);
    assert_eq!(settings.reads(), 1);
}

#[tokio::test]
async fn the_profile_is_marked_only_when_the_policy_is_on() {
    let on = policy(ScriptedSettings::new(vec![Some(true)]), LONG);
    let off = policy(ScriptedSettings::new(vec![Some(false)]), LONG);

    let marked = |policy: LicenseVerificationPolicy| async move {
        let req = TestRequest::default()
            .app_data(web::Data::new(policy))
            .to_http_request();

        apply_license_verification(Profile::default(), &req)
            .await
            .license_verification()
    };

    assert_eq!(marked(on).await, LicenseVerification::AcceptedOnly);
    assert_eq!(marked(off).await, LicenseVerification::IncludePending);
}

#[tokio::test]
async fn no_registered_policy_leaves_the_profile_unchanged() {
    let req = TestRequest::default().to_http_request();

    let profile = apply_license_verification(Profile::default(), &req).await;

    assert_eq!(
        profile.license_verification(),
        LicenseVerification::IncludePending
    );
}

/// A writer collecting every log line, shared with the test
#[derive(Clone, Default)]
struct CapturedLogs(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for CapturedLogs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn no_registered_policy_is_logged_as_an_error() {
    let logs = CapturedLogs::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::ERROR)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let req = TestRequest::default().to_http_request();

    // A test on another thread may be registering this callsite, with no
    // subscriber, while this one is installed: the cached "never" survives
    // the rebuild until that registration ends, so rebuild and try again
    for _ in 0..50 {
        tracing::callsite::rebuild_interest_cache();
        apply_license_verification(Profile::default(), &req).await;

        if !logs.0.lock().unwrap().is_empty() {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let logged = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    assert!(logged.contains("ERROR"), "{logged}");
    assert!(
        logged.contains("no license verification policy registered"),
        "{logged}"
    );
}
