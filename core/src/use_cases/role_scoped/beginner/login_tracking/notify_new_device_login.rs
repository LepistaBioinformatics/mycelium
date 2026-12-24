use super::new_device_login_parameters::new_device_login_parameters;
use crate::{
    domain::{
        dtos::{
            email::Email, login_tracking::LoginEvent,
            native_error_codes::NativeErrorCodes,
        },
        entities::{LocalMessageWrite, TenantFetching},
    },
    models::AccountLifeCycle,
    use_cases::support::dispatch_notification,
};

use mycelium_base::{
    entities::CreateResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// Email the account's second factor holder (`to`) that the account was
/// signed in to from a new device, naming the address used when it is
/// another address of the account.
///
/// The email carries no link: it only tells what happened and what to do if
/// it was not the user.
#[tracing::instrument(name = "notify_new_device_login", skip_all)]
pub async fn notify_new_device_login(
    to: Email,
    event: &LoginEvent,
    life_cycle_settings: AccountLifeCycle,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
) -> Result<(), MappedErrors> {
    match dispatch_notification(
        new_device_login_parameters(event, &to),
        "email/new-device-login",
        life_cycle_settings,
        to,
        None,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
    {
        Ok(CreateResponseKind::Created(_)) => Ok(()),
        Ok(CreateResponseKind::NotCreated(_, reason)) => not_sent(reason),
        Err(err) => not_sent(err.to_string()),
    }
}

fn not_sent(reason: String) -> Result<(), MappedErrors> {
    use_case_err(format!("Unable to send new device login email: {reason}"))
        .with_code(NativeErrorCodes::MYC00010)
        .as_error()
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
                login_tracking::{
                    BrowserFamily, DeviceFingerprint, LoginChannel,
                    LoginLocation, OsFamily,
                },
                message::MessageSendingEvent,
            },
            entities::{MockLocalMessageWrite, MockTenantFetching},
        },
        models::{HmacSecretEntry, HmacSecretSet},
        settings::TEMPLATES,
    };

    use chrono::{TimeZone, Utc};
    use myc_config::secret_resolver::SecretResolver;
    use std::sync::{Arc, Mutex};
    use tera::Context;
    use uuid::Uuid;

    const LOCALES: [&str; 3] = ["en-us", "pt-br", "es"];

    // ? -----------------------------------------------------------------------
    // ? Fixtures
    // ? -----------------------------------------------------------------------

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

    fn event(location: Option<LoginLocation>) -> LoginEvent {
        LoginEvent {
            id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            device_id_digest: None,
            fingerprint: DeviceFingerprint {
                browser_family: BrowserFamily::Firefox,
                os_family: OsFamily::Windows,
            },
            ip: Some("203.0.113.7".parse().unwrap()),
            user_agent: None,
            channel: LoginChannel::HostedLogin,
            location,
            is_new_device: true,
            alert_sent: false,
            created_at: Utc.with_ymd_and_hms(2026, 11, 29, 14, 5, 0).unwrap(),
            email: Some(email()),
        }
    }

    fn recife() -> LoginLocation {
        LoginLocation {
            country_code: "BR".into(),
            city: Some("Recife".into()),
        }
    }

    fn email() -> Email {
        Email::from_string("user-01@example.com".to_string()).unwrap()
    }

    fn render(locale: &str, event: &LoginEvent) -> String {
        let mut context = Context::new();
        context.insert("domain_name", "Example");
        context.insert("support_email", "support@example.com");
        for (key, value) in new_device_login_parameters(event, &email()) {
            context.insert(key, &value);
        }

        TEMPLATES
            .render(&format!("{locale}/email/new-device-login.jinja"), &context)
            .unwrap()
    }

    fn capturing_writer(
        sent: Arc<Mutex<Vec<MessageSendingEvent>>>,
    ) -> MockLocalMessageWrite {
        let mut writer = MockLocalMessageWrite::new();
        writer.expect_send().times(1).returning(move |message| {
            sent.lock().unwrap().push(message);
            Ok(CreateResponseKind::Created(Some(Uuid::new_v4())))
        });
        writer
    }

    // ? -----------------------------------------------------------------------
    // ? Templates
    // ? -----------------------------------------------------------------------

    #[test]
    fn renders_the_login_details_in_every_locale() {
        for locale in LOCALES {
            let body = render(locale, &event(Some(recife())));

            for expected in [
                "2026-11-29 14:05 UTC",
                "203.0.113.7",
                "Firefox",
                "Windows",
                "Recife, BR",
                "support@example.com",
                "TOTP",
            ] {
                assert!(body.contains(expected), "{locale}: {expected}");
            }
        }
    }

    #[test]
    fn drops_the_location_block_without_a_location() {
        for (locale, label) in [
            ("en-us", "Approximate location"),
            ("pt-br", "Localização aproximada"),
            ("es", "Ubicación aproximada"),
        ] {
            assert!(render(locale, &event(Some(recife()))).contains(label));
            assert!(!render(locale, &event(None)).contains(label));
        }
    }

    #[test]
    fn names_a_secondary_address_used_in_every_locale() {
        let mut login = event(None);

        for locale in LOCALES {
            assert!(!render(locale, &login).contains("user-02@example.com"));
        }

        login.email = Some(
            Email::from_string("user-02@example.com".to_string()).unwrap(),
        );

        for locale in LOCALES {
            assert!(
                render(locale, &login).contains("user-02@example.com"),
                "{locale}"
            );
        }
    }

    #[test]
    fn renders_localized_unknown_values_and_channel() {
        let mut login = event(None);
        login.ip = None;

        for (locale, unknown, channel) in [
            ("en-us", "Unknown", "Sign-in page"),
            ("pt-br", "Desconhecido", "Página de acesso"),
            ("es", "Desconocido", "Página de acceso"),
        ] {
            let body = render(locale, &login);

            assert!(body.contains(unknown), "{locale}");
            assert!(body.contains(channel), "{locale}");
            assert!(!body.contains("hostedLogin"), "{locale}");
        }
    }

    #[test]
    fn carries_no_link_but_the_support_mailto() {
        for locale in LOCALES {
            let source = std::fs::read_to_string(format!(
                "{}/../templates/{locale}/email/new-device-login.jinja",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap();

            assert_eq!(source.matches("href=").count(), 1, "{locale}");
            assert!(source.contains("href=\"mailto:"), "{locale}");
        }
    }

    // ? -----------------------------------------------------------------------
    // ? Dispatch
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn queues_the_email_to_the_user() -> Result<(), MappedErrors> {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let writer = capturing_writer(sent.clone());
        let tenants = MockTenantFetching::new();

        notify_new_device_login(
            email(),
            &event(Some(recife())),
            life_cycle(),
            Box::new(&writer),
            Box::new(&tenants),
        )
        .await?;

        let sent = sent.lock().unwrap();
        let message = &sent[0].message;
        assert_eq!(message.to.email(), "user-01@example.com");
        assert_eq!(message.subject, "New sign-in to your Example account");
        assert!(message.body.contains("Recife, BR"));
        assert!(message.body.contains("203.0.113.7"));

        Ok(())
    }

    #[tokio::test]
    async fn fails_when_the_email_is_not_queued() {
        let mut writer = MockLocalMessageWrite::new();
        writer
            .expect_send()
            .returning(|_| use_case_err("queue down").as_error());
        let tenants = MockTenantFetching::new();

        let result = notify_new_device_login(
            email(),
            &event(None),
            life_cycle(),
            Box::new(&writer),
            Box::new(&tenants),
        )
        .await;

        assert!(result.is_err());
    }
}
