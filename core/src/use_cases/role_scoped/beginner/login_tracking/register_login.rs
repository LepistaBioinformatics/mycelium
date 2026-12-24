use super::{
    build_known_device::build_known_device,
    build_login_event::build_login_event, decide_device_novelty,
    notify_new_device_login,
    should_send_new_device_alert::should_send_new_device_alert,
};
use crate::{
    domain::{
        dtos::{
            login_tracking::{
                DeviceFingerprint, LoginChannel, LoginClientContext, LoginEvent,
            },
            user::User,
        },
        entities::{
            KnownDeviceFetching, KnownDeviceRegistration, LocalMessageWrite,
            LoginEventFetching, LoginEventRegistration, LoginLocationResolving,
            TenantFetching, UserFetching,
        },
    },
    models::{AccountLifeCycle, LoginTrackingConfig},
    use_cases::role_scoped::beginner::user::resolve_second_factor_holder,
};

use chrono::Utc;
use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Record a successful login and alert the user when it comes from a new
/// device
///
/// A failed alert is logged and recorded as not sent; it never fails the
/// registration. The alert goes out before the device and the event are
/// stored: when storing fails afterwards the error is returned, and the
/// alert has already been delivered.
///
/// Known devices, novelty and the event belong to the second factor holder
/// of `user` (the account's principal when `user` is a secondary address),
/// so the account has one device history; the event records `user`'s
/// address and the alert goes to the holder's address.
#[tracing::instrument(name = "register_login", skip_all)]
pub async fn register_login(
    user: &User,
    context: LoginClientContext,
    channel: LoginChannel,
    config: &LoginTrackingConfig,
    life_cycle_settings: AccountLifeCycle,
    location_resolving: Box<&dyn LoginLocationResolving>,
    known_device_fetching_repo: Box<&dyn KnownDeviceFetching>,
    known_device_registration_repo: Box<&dyn KnownDeviceRegistration>,
    login_event_fetching_repo: Box<&dyn LoginEventFetching>,
    login_event_registration_repo: Box<&dyn LoginEventRegistration>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
    user_fetching_repo: Box<&dyn UserFetching>,
) -> Result<LoginEvent, MappedErrors> {
    let holder =
        resolve_second_factor_holder(user.to_owned(), user_fetching_repo)
            .await?;
    let user_id = holder.id.ok_or_else(|| {
        use_case_err(format!("User has no id: {}", holder.email.email()))
    })?;

    let now = Utc::now();
    let fingerprint =
        DeviceFingerprint::from_user_agent(context.user_agent.as_ref());
    let location = context.ip.and_then(|ip| location_resolving.resolve(ip));

    // ? -----------------------------------------------------------------------
    // ? Decide novelty and whether to alert
    //
    // The alert is decided before the device is marked known, so a storage
    // failure afterwards can never swallow it.
    // ? -----------------------------------------------------------------------

    let decision = decide_device_novelty(
        user_id,
        &context,
        fingerprint,
        channel,
        location.as_ref(),
        config,
        known_device_fetching_repo,
    )
    .await?;

    let send_alert = should_send_new_device_alert(
        &decision,
        config,
        user_id,
        fingerprint,
        context.ip,
        now,
        *login_event_fetching_repo,
    )
    .await;

    let known_device = build_known_device(
        user_id,
        &context,
        fingerprint,
        channel,
        location.as_ref(),
        decision.matched_device.as_ref(),
        now,
    );

    let mut event = build_login_event(
        user_id,
        user.email.to_owned(),
        context,
        fingerprint,
        channel,
        location,
        decision.novelty,
        now,
    );

    // ? -----------------------------------------------------------------------
    // ? Alert, then refresh the device and record the event
    // ? -----------------------------------------------------------------------

    if send_alert {
        event.alert_sent = alert_user(
            &holder,
            &event,
            life_cycle_settings,
            message_sending_repo,
            tenant_fetching_repo,
        )
        .await;
    }

    known_device_registration_repo.upsert(known_device).await?;
    login_event_registration_repo.create(event.clone()).await?;

    Ok(event)
}

async fn alert_user(
    user: &User,
    event: &LoginEvent,
    life_cycle_settings: AccountLifeCycle,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
) -> bool {
    notify_new_device_login(
        user.email.clone(),
        event,
        life_cycle_settings,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
    .inspect_err(|err| tracing::warn!("New device login alert not sent: {err}"))
    .is_ok()
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::{
                email::Email,
                login_tracking::{
                    DeviceIdDigest, KnownDevice, LoginLocation, UserAgentText,
                },
            },
            entities::{
                MockKnownDeviceFetching, MockKnownDeviceRegistration,
                MockLocalMessageWrite, MockLoginEventFetching,
                MockLoginEventRegistration, MockLoginLocationResolving,
                MockTenantFetching, MockUserFetching,
            },
        },
        models::{HmacSecretEntry, HmacSecretSet},
    };

    use chrono::Local;
    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::entities::{CreateResponseKind, FetchResponseKind};
    use std::net::IpAddr;
    use uuid::Uuid;

    const CHROME_ON_LINUX: &str = "Mozilla/5.0 (X11; Linux x86_64) \
        AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

    // ? -----------------------------------------------------------------------
    // ? Fixtures
    // ? -----------------------------------------------------------------------

    fn ip_a() -> IpAddr {
        "203.0.113.7".parse().unwrap()
    }

    fn ip_b() -> IpAddr {
        "198.51.100.9".parse().unwrap()
    }

    fn user() -> User {
        User::new(
            Some(Uuid::new_v4()),
            "user-01".to_string(),
            Email::from_string("user-01@example.com".to_string()).unwrap(),
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            None,
        )
    }

    fn life_cycle() -> AccountLifeCycle {
        AccountLifeCycle {
            domain_name: SecretResolver::Value("Example".to_string()),
            domain_url: None,
            locale: None,
            token_expiration: SecretResolver::Value(3600),
            noreply_name: None,
            noreply_email: SecretResolver::Value(
                "noreply@example.com".to_string(),
            ),
            support_name: None,
            support_email: SecretResolver::Value(
                "support@example.com".to_string(),
            ),
            token_secret: SecretResolver::Value(Uuid::new_v4().to_string()),
            hmac_primary_version: 1,
            hmac_secrets: HmacSecretSet::new(vec![HmacSecretEntry {
                version: 1,
                secret: SecretResolver::Value("test-hmac".to_string()),
            }]),
            staff_bootstrap_secret: None,
            post_quantum_signatures: Default::default(),
        }
    }

    fn context(cookie: &str, ip: Option<IpAddr>) -> LoginClientContext {
        LoginClientContext {
            device_id_digest: Some(DeviceIdDigest::from_stored(cookie.into())),
            ip,
            user_agent: Some(UserAgentText::new(CHROME_ON_LINUX)),
        }
    }

    fn chrome_on_linux() -> DeviceFingerprint {
        DeviceFingerprint::from_user_agent(Some(&UserAgentText::new(
            CHROME_ON_LINUX,
        )))
    }

    fn known_device(cookie: &str) -> KnownDevice {
        KnownDevice {
            id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            device_id_digest: Some(DeviceIdDigest::from_stored(cookie.into())),
            fingerprint: chrome_on_linux(),
            channel: LoginChannel::HostedLogin,
            first_seen_at: Utc::now(),
            last_seen_at: Utc::now(),
            last_country_code: Some("BR".into()),
        }
    }

    /// The ports of a login; with `devices` above zero the user has the
    /// "cookie-01" device
    struct Ports {
        resolver: MockLoginLocationResolving,
        device_fetching: MockKnownDeviceFetching,
        device_registration: MockKnownDeviceRegistration,
        event_fetching: MockLoginEventFetching,
        event_registration: MockLoginEventRegistration,
        messages: MockLocalMessageWrite,
        tenants: MockTenantFetching,
        users: MockUserFetching,
    }

    impl Ports {
        fn bare() -> Self {
            Self {
                resolver: MockLoginLocationResolving::new(),
                device_fetching: MockKnownDeviceFetching::new(),
                device_registration: MockKnownDeviceRegistration::new(),
                event_fetching: MockLoginEventFetching::new(),
                event_registration: MockLoginEventRegistration::new(),
                messages: MockLocalMessageWrite::new(),
                tenants: MockTenantFetching::new(),
                users: MockUserFetching::new(),
            }
        }

        fn new(devices: u64) -> Self {
            let mut ports = Self::bare();

            ports.resolver.expect_resolve().returning(|_| None);
            ports
                .device_fetching
                .expect_find_by_device_digest()
                .returning(move |_, digest| {
                    Ok((devices > 0 && digest.as_str() == "cookie-01")
                        .then(|| known_device("cookie-01")))
                });
            ports
                .device_fetching
                .expect_count_by_user()
                .returning(move |_| Ok(devices));
            ports
                .device_registration
                .expect_upsert()
                .times(1)
                .returning(Ok);
            ports
                .event_registration
                .expect_create()
                .times(1)
                .returning(|_| Ok(()));

            ports
        }

        fn with_alert_sent_for_ip_a(mut self) -> Self {
            self.event_fetching
                .expect_exists_sent_alert_since()
                .withf(|_, fingerprint, _, _| *fingerprint == chrome_on_linux())
                .returning(|_, _, ip, _| Ok(ip == ip_a()));
            self
        }

        fn expecting_emails(mut self, emails: usize) -> Self {
            self.messages.expect_send().times(emails).returning(|_| {
                Ok(CreateResponseKind::Created(Some(Uuid::new_v4())))
            });
            self
        }

        async fn register(
            &self,
            context: LoginClientContext,
            config: &LoginTrackingConfig,
        ) -> Result<LoginEvent, MappedErrors> {
            self.register_as(&user(), context, config).await
        }

        async fn register_as(
            &self,
            user: &User,
            context: LoginClientContext,
            config: &LoginTrackingConfig,
        ) -> Result<LoginEvent, MappedErrors> {
            register_login(
                user,
                context,
                LoginChannel::HostedLogin,
                config,
                life_cycle(),
                Box::new(&self.resolver),
                Box::new(&self.device_fetching),
                Box::new(&self.device_registration),
                Box::new(&self.event_fetching),
                Box::new(&self.event_registration),
                Box::new(&self.messages),
                Box::new(&self.tenants),
                Box::new(&self.users),
            )
            .await
        }
    }

    // ? -----------------------------------------------------------------------
    // ? Alert rules
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn first_login_sends_no_email() -> Result<(), MappedErrors> {
        let ports = Ports::new(0).expecting_emails(0);

        let event = ports
            .register(context("cookie-01", Some(ip_a())), &Default::default())
            .await?;

        assert!(event.is_new_device);
        assert!(!event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn known_device_sends_no_email() -> Result<(), MappedErrors> {
        let ports = Ports::new(1).expecting_emails(0);

        let event = ports
            .register(context("cookie-01", Some(ip_b())), &Default::default())
            .await?;

        assert!(!event.is_new_device);
        assert!(!event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn second_device_from_another_ip_sends_an_email(
    ) -> Result<(), MappedErrors> {
        let ports =
            Ports::new(1).with_alert_sent_for_ip_a().expecting_emails(1);

        let event = ports
            .register(context("cookie-02", Some(ip_b())), &Default::default())
            .await?;

        assert!(event.is_new_device);
        assert!(event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn alert_already_sent_for_fingerprint_and_ip_is_deduped(
    ) -> Result<(), MappedErrors> {
        let ports =
            Ports::new(1).with_alert_sent_for_ip_a().expecting_emails(0);

        let event = ports
            .register(context("cookie-02", Some(ip_a())), &Default::default())
            .await?;

        assert!(event.is_new_device);
        assert!(!event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn silent_baseline_never_dedups_a_new_cookie(
    ) -> Result<(), MappedErrors> {
        //
        // The first login (same fingerprint, same IP, inside the window)
        // sent no alert, so the sent-alert query finds nothing
        //
        let mut ports = Ports::new(1).expecting_emails(1);
        ports
            .event_fetching
            .expect_exists_sent_alert_since()
            .withf(|_, fingerprint, ip, _| {
                *fingerprint == chrome_on_linux() && *ip == ip_a()
            })
            .times(1)
            .returning(|_, _, _, _| Ok(false));

        let event = ports
            .register(context("cookie-02", Some(ip_a())), &Default::default())
            .await?;

        assert!(event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn notify_new_device_off_records_without_email(
    ) -> Result<(), MappedErrors> {
        let ports = Ports::new(1).expecting_emails(0);
        let config = LoginTrackingConfig {
            notify_new_device: false,
            ..Default::default()
        };

        let event = ports
            .register(context("cookie-02", Some(ip_b())), &config)
            .await?;

        assert!(event.is_new_device);
        assert!(!event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn zero_dedup_window_skips_the_dedup_query(
    ) -> Result<(), MappedErrors> {
        let ports = Ports::new(1).expecting_emails(1);
        let config = LoginTrackingConfig {
            new_device_alert_dedup_minutes: 0,
            ..Default::default()
        };

        let event = ports
            .register(context("cookie-02", Some(ip_a())), &config)
            .await?;

        assert!(event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn notification_failure_is_recorded_as_not_sent(
    ) -> Result<(), MappedErrors> {
        let mut ports = Ports::new(1).with_alert_sent_for_ip_a();
        ports
            .messages
            .expect_send()
            .times(1)
            .returning(|_| use_case_err("queue down").as_error());

        let event = ports
            .register(context("cookie-02", Some(ip_b())), &Default::default())
            .await?;

        assert!(event.is_new_device);
        assert!(!event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn no_ip_skips_dedup_and_sends() -> Result<(), MappedErrors> {
        let ports = Ports::new(1).expecting_emails(1);

        let event = ports
            .register(context("cookie-02", None), &Default::default())
            .await?;

        assert!(event.alert_sent);
        assert!(event.ip.is_none());

        Ok(())
    }

    #[tokio::test]
    async fn failed_dedup_query_still_sends_the_alert(
    ) -> Result<(), MappedErrors> {
        let mut ports = Ports::new(1).expecting_emails(1);
        ports
            .event_fetching
            .expect_exists_sent_alert_since()
            .times(1)
            .returning(|_, _, _, _| use_case_err("db down").as_error());

        let event = ports
            .register(context("cookie-02", Some(ip_a())), &Default::default())
            .await?;

        assert!(event.is_new_device);
        assert!(event.alert_sent);

        Ok(())
    }

    #[tokio::test]
    async fn failed_device_upsert_comes_after_the_alert() {
        let mut ports = Ports::bare().expecting_emails(1);
        ports.resolver.expect_resolve().returning(|_| None);
        ports
            .device_fetching
            .expect_find_by_device_digest()
            .returning(|_, _| Ok(None));
        ports
            .device_fetching
            .expect_count_by_user()
            .returning(|_| Ok(1));
        ports
            .event_fetching
            .expect_exists_sent_alert_since()
            .returning(|_, _, _, _| Ok(false));
        ports
            .device_registration
            .expect_upsert()
            .times(1)
            .returning(|_| use_case_err("db down").as_error());
        ports.event_registration.expect_create().times(0);

        let result = ports
            .register(context("cookie-02", Some(ip_a())), &Default::default())
            .await;

        assert!(result.is_err());
    }

    // ? -----------------------------------------------------------------------
    // ? Records
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn refreshes_the_matched_device_and_records_the_location(
    ) -> Result<(), MappedErrors> {
        let mut ports = Ports::bare();
        let matched = known_device("cookie-01");
        let matched_id = matched.id;
        ports.resolver.expect_resolve().returning(|_| {
            Some(LoginLocation {
                country_code: "PT".into(),
                city: Some("Lisboa".into()),
            })
        });
        ports
            .device_fetching
            .expect_find_by_device_digest()
            .returning(move |_, _| Ok(Some(matched.clone())));
        ports
            .device_fetching
            .expect_count_by_user()
            .returning(|_| Ok(1));
        ports
            .device_registration
            .expect_upsert()
            .withf(move |device| {
                device.id == matched_id
                    && device.last_country_code.as_deref() == Some("PT")
            })
            .times(1)
            .returning(Ok);
        ports
            .event_registration
            .expect_create()
            .withf(|event| !event.is_new_device && !event.alert_sent)
            .times(1)
            .returning(|_| Ok(()));
        let ports = ports.expecting_emails(0);

        let event = ports
            .register(context("cookie-01", Some(ip_a())), &Default::default())
            .await?;

        assert!(!event.is_new_device);
        assert_eq!(
            event.location.map(|location| location.country_code),
            Some("PT".into())
        );

        Ok(())
    }

    // ? -----------------------------------------------------------------------
    // ? Secondary addresses
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn secondary_address_uses_the_principal_devices_and_alert(
    ) -> Result<(), MappedErrors> {
        let account_id = Uuid::new_v4();
        let principal = user().with_principal(true);
        let principal_id = principal.id.unwrap();
        let mut secondary = User::new(
            Some(Uuid::new_v4()),
            "user-02".to_string(),
            Email::from_string("user-02@example.com".to_string()).unwrap(),
            None,
            None,
            true,
            Local::now(),
            None,
            Some(mycelium_base::dtos::Parent::Id(account_id)),
            None,
        );
        secondary.with_principal(false);

        let mut ports = Ports::bare();
        ports.resolver.expect_resolve().returning(|_| None);
        ports
            .users
            .expect_get_not_redacted_principal_of_account()
            .times(1)
            .withf(move |id| *id == account_id)
            .returning(move |_| {
                Ok(FetchResponseKind::Found(principal.clone()))
            });
        ports
            .device_fetching
            .expect_find_by_device_digest()
            .withf(move |user_id, _| *user_id == principal_id)
            .returning(|_, _| Ok(None));
        ports
            .device_fetching
            .expect_count_by_user()
            .withf(move |user_id| *user_id == principal_id)
            .returning(|_| Ok(1));
        ports
            .event_fetching
            .expect_exists_sent_alert_since()
            .returning(|_, _, _, _| Ok(false));
        ports
            .device_registration
            .expect_upsert()
            .times(1)
            .withf(move |device| device.user_id == principal_id)
            .returning(Ok);
        ports
            .event_registration
            .expect_create()
            .times(1)
            .withf(move |event| {
                event.user_id == principal_id
                    && event.email.as_ref().map(|email| email.email())
                        == Some("user-02@example.com".to_string())
            })
            .returning(|_| Ok(()));
        ports
            .messages
            .expect_send()
            .times(1)
            .withf(|message| {
                message.message.to.email() == "user-01@example.com"
                    && message.message.body.contains("user-02@example.com")
            })
            .returning(|_| Ok(CreateResponseKind::Created(None)));

        let event = ports
            .register_as(
                &secondary,
                context("cookie-02", Some(ip_a())),
                &Default::default(),
            )
            .await?;

        assert!(event.is_new_device);
        assert!(event.alert_sent);
        assert_eq!(event.user_id, principal_id);

        Ok(())
    }
}
