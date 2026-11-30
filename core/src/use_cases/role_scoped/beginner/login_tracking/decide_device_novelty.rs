use super::{
    classify_device_novelty::classify_device_novelty,
    find_matching_known_device::find_matching_known_device,
};
use crate::{
    domain::{
        dtos::login_tracking::{
            DeviceFingerprint, DeviceNoveltyDecision, LoginChannel,
            LoginClientContext, LoginLocation,
        },
        entities::KnownDeviceFetching,
    },
    models::LoginTrackingConfig,
};

use mycelium_base::utils::errors::MappedErrors;
use uuid::Uuid;

/// Decide whether a login comes from a device the user already used
#[tracing::instrument(name = "decide_device_novelty", skip_all)]
pub async fn decide_device_novelty(
    user_id: Uuid,
    context: &LoginClientContext,
    fingerprint: DeviceFingerprint,
    channel: LoginChannel,
    location: Option<&LoginLocation>,
    config: &LoginTrackingConfig,
    known_device_fetching_repo: Box<&dyn KnownDeviceFetching>,
) -> Result<DeviceNoveltyDecision, MappedErrors> {
    let matched_device = find_matching_known_device(
        user_id,
        context,
        fingerprint,
        channel,
        *known_device_fetching_repo,
    )
    .await?;

    let had_devices_before =
        known_device_fetching_repo.count_by_user(user_id).await? > 0;

    Ok(DeviceNoveltyDecision {
        novelty: classify_device_novelty(
            matched_device.as_ref(),
            fingerprint,
            location,
            config,
        ),
        had_devices_before,
        matched_device,
    })
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::login_tracking::{
                BrowserFamily, DeviceIdDigest, DeviceNovelty, KnownDevice,
                OsFamily,
            },
            entities::MockKnownDeviceFetching,
        },
        models::LoginTrackingGeoIpConfig,
    };

    use chrono::Utc;

    // ? -----------------------------------------------------------------------
    // ? Fixtures
    // ? -----------------------------------------------------------------------

    fn chrome_on_linux() -> DeviceFingerprint {
        DeviceFingerprint {
            browser_family: BrowserFamily::Chrome,
            os_family: OsFamily::Linux,
        }
    }

    fn firefox_on_windows() -> DeviceFingerprint {
        DeviceFingerprint {
            browser_family: BrowserFamily::Firefox,
            os_family: OsFamily::Windows,
        }
    }

    fn digest() -> DeviceIdDigest {
        DeviceIdDigest::from_stored("digest-01".into())
    }

    fn device(
        digest: Option<DeviceIdDigest>,
        fingerprint: DeviceFingerprint,
        country: Option<&str>,
    ) -> KnownDevice {
        KnownDevice {
            id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            device_id_digest: digest,
            fingerprint,
            channel: LoginChannel::HostedLogin,
            first_seen_at: Utc::now(),
            last_seen_at: Utc::now(),
            last_country_code: country.map(str::to_owned),
        }
    }

    fn location(country: &str) -> LoginLocation {
        LoginLocation {
            country_code: country.to_owned(),
            city: None,
        }
    }

    fn with_cookie() -> LoginClientContext {
        LoginClientContext {
            device_id_digest: Some(digest()),
            ..Default::default()
        }
    }

    fn config(alert_on_country_change: bool) -> LoginTrackingConfig {
        LoginTrackingConfig {
            geo_ip: Some(LoginTrackingGeoIpConfig {
                database_path: "/data/geo.mmdb".into(),
                alert_on_country_change,
            }),
            ..Default::default()
        }
    }

    fn repo_finding_by_digest(
        found: Option<KnownDevice>,
        count: u64,
    ) -> MockKnownDeviceFetching {
        let mut repo = MockKnownDeviceFetching::new();
        repo.expect_find_by_device_digest()
            .withf(|_, device_id_digest| *device_id_digest == digest())
            .times(1)
            .returning(move |_, _| Ok(found.clone()));
        repo.expect_count_by_user().returning(move |_| Ok(count));
        repo
    }

    async fn decide(
        repo: &MockKnownDeviceFetching,
        context: &LoginClientContext,
        location: Option<&LoginLocation>,
        config: &LoginTrackingConfig,
    ) -> Result<DeviceNoveltyDecision, MappedErrors> {
        decide_device_novelty(
            Uuid::new_v4(),
            context,
            chrome_on_linux(),
            LoginChannel::HostedLogin,
            location,
            config,
            Box::new(repo),
        )
        .await
    }

    // ? -----------------------------------------------------------------------
    // ? Cookie path
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn known_cookie_and_fingerprint_is_known() -> Result<(), MappedErrors>
    {
        let known = device(Some(digest()), chrome_on_linux(), None);
        let repo = repo_finding_by_digest(Some(known.clone()), 1);

        let decision =
            decide(&repo, &with_cookie(), None, &Default::default()).await?;

        assert_eq!(decision.novelty, DeviceNovelty::Known);
        assert!(decision.had_devices_before);
        assert_eq!(decision.matched_device, Some(known));

        Ok(())
    }

    #[tokio::test]
    async fn unknown_cookie_is_new() -> Result<(), MappedErrors> {
        let repo = repo_finding_by_digest(None, 2);

        let decision =
            decide(&repo, &with_cookie(), None, &Default::default()).await?;

        assert_eq!(decision.novelty, DeviceNovelty::New);
        assert!(decision.had_devices_before);
        assert!(decision.matched_device.is_none());

        Ok(())
    }

    #[tokio::test]
    async fn known_cookie_with_other_fingerprint_is_new(
    ) -> Result<(), MappedErrors> {
        let known = device(Some(digest()), firefox_on_windows(), None);
        let repo = repo_finding_by_digest(Some(known), 1);

        let decision =
            decide(&repo, &with_cookie(), None, &Default::default()).await?;

        assert_eq!(decision.novelty, DeviceNovelty::New);

        Ok(())
    }

    #[tokio::test]
    async fn first_device_has_no_devices_before() -> Result<(), MappedErrors> {
        let repo = repo_finding_by_digest(None, 0);

        let decision =
            decide(&repo, &with_cookie(), None, &Default::default()).await?;

        assert_eq!(decision.novelty, DeviceNovelty::New);
        assert!(!decision.had_devices_before);

        Ok(())
    }

    // ? -----------------------------------------------------------------------
    // ? Cookie-less path
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn no_cookie_matches_by_fingerprint_and_channel(
    ) -> Result<(), MappedErrors> {
        let known = device(None, chrome_on_linux(), None);
        let mut repo = MockKnownDeviceFetching::new();
        repo.expect_find_by_fingerprint()
            .withf(|_, fingerprint, channel| {
                *fingerprint == chrome_on_linux()
                    && *channel == LoginChannel::HostedLogin
            })
            .times(1)
            .returning(move |_, _, _| Ok(Some(known.clone())));
        repo.expect_count_by_user().returning(|_| Ok(1));

        let decision =
            decide(&repo, &Default::default(), None, &Default::default())
                .await?;

        assert_eq!(decision.novelty, DeviceNovelty::Known);

        Ok(())
    }

    #[tokio::test]
    async fn no_cookie_without_cookieless_match_is_new(
    ) -> Result<(), MappedErrors> {
        let mut repo = MockKnownDeviceFetching::new();
        repo.expect_find_by_fingerprint()
            .returning(|_, _, _| Ok(None));
        repo.expect_count_by_user().returning(|_| Ok(1));

        let decision =
            decide(&repo, &Default::default(), None, &Default::default())
                .await?;

        assert_eq!(decision.novelty, DeviceNovelty::New);
        assert!(decision.had_devices_before);

        Ok(())
    }

    // ? -----------------------------------------------------------------------
    // ? Country change
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn country_change_is_new_when_alerting_on_it(
    ) -> Result<(), MappedErrors> {
        let known = device(Some(digest()), chrome_on_linux(), Some("BR"));
        let repo = repo_finding_by_digest(Some(known), 1);
        let here = location("PT");

        let decision =
            decide(&repo, &with_cookie(), Some(&here), &config(true)).await?;

        assert_eq!(decision.novelty, DeviceNovelty::New);

        Ok(())
    }

    #[tokio::test]
    async fn country_change_is_known_when_not_alerting_on_it(
    ) -> Result<(), MappedErrors> {
        let known = device(Some(digest()), chrome_on_linux(), Some("BR"));
        let repo = repo_finding_by_digest(Some(known), 1);
        let here = location("PT");

        let decision =
            decide(&repo, &with_cookie(), Some(&here), &config(false)).await?;

        assert_eq!(decision.novelty, DeviceNovelty::Known);

        Ok(())
    }

    #[tokio::test]
    async fn same_country_is_known() -> Result<(), MappedErrors> {
        let known = device(Some(digest()), chrome_on_linux(), Some("BR"));
        let repo = repo_finding_by_digest(Some(known), 1);
        let here = location("BR");

        let decision =
            decide(&repo, &with_cookie(), Some(&here), &config(true)).await?;

        assert_eq!(decision.novelty, DeviceNovelty::Known);

        Ok(())
    }

    #[tokio::test]
    async fn unknown_country_on_either_side_is_known(
    ) -> Result<(), MappedErrors> {
        let known = device(Some(digest()), chrome_on_linux(), None);
        let repo = repo_finding_by_digest(Some(known), 1);
        let here = location("PT");

        let decision =
            decide(&repo, &with_cookie(), Some(&here), &config(true)).await?;
        assert_eq!(decision.novelty, DeviceNovelty::Known);

        let known = device(Some(digest()), chrome_on_linux(), Some("BR"));
        let repo = repo_finding_by_digest(Some(known), 1);

        let decision =
            decide(&repo, &with_cookie(), None, &config(true)).await?;
        assert_eq!(decision.novelty, DeviceNovelty::Known);

        Ok(())
    }

    #[tokio::test]
    async fn no_cookie_country_change_is_new() -> Result<(), MappedErrors> {
        let known = device(None, chrome_on_linux(), Some("BR"));
        let mut repo = MockKnownDeviceFetching::new();
        repo.expect_find_by_fingerprint()
            .returning(move |_, _, _| Ok(Some(known.clone())));
        repo.expect_count_by_user().returning(|_| Ok(1));
        let here = location("PT");

        let decision =
            decide(&repo, &Default::default(), Some(&here), &config(true))
                .await?;

        assert_eq!(decision.novelty, DeviceNovelty::New);

        Ok(())
    }
}
