use crate::domain::dtos::{
    email::Email,
    login_tracking::{LoginEvent, LoginLocation},
};

const LOGIN_TIME_FORMAT: &str = "%Y-%m-%d %H:%M UTC";

/// The new-device email template parameters of a login
///
/// Optional values are left out so the template renders its localized
/// "unknown" text, or drops the location block. `signed_in_email` is the
/// address used, given only when it is not the `recipient` (a secondary
/// address of the account).
pub(super) fn new_device_login_parameters(
    event: &LoginEvent,
    recipient: &Email,
) -> Vec<(&'static str, String)> {
    let fingerprint = event.fingerprint;

    [
        Some((
            "login_time",
            event.created_at.format(LOGIN_TIME_FORMAT).to_string(),
        )),
        Some(("channel", event.channel.to_string())),
        event.ip.map(|ip| ("ip", ip.to_string())),
        fingerprint
            .browser_family
            .product_name()
            .map(|name| ("browser", name.to_owned())),
        fingerprint
            .os_family
            .product_name()
            .map(|name| ("os", name.to_owned())),
        event
            .location
            .as_ref()
            .map(|location| ("location", location_label(location))),
        signed_in_email(event, recipient)
            .map(|email| ("signed_in_email", email)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn signed_in_email(event: &LoginEvent, recipient: &Email) -> Option<String> {
    event
        .email
        .as_ref()
        .map(|email| email.email())
        .filter(|email| !email.eq_ignore_ascii_case(&recipient.email()))
}

fn location_label(location: &LoginLocation) -> String {
    let Some(city) = &location.city else {
        return location.country_code.clone();
    };

    format!("{city}, {}", location.country_code)
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::login_tracking::{
        BrowserFamily, DeviceFingerprint, LoginChannel, OsFamily,
    };

    use chrono::{TimeZone, Utc};
    use std::collections::HashMap;
    use uuid::Uuid;

    fn event(
        fingerprint: DeviceFingerprint,
        location: Option<LoginLocation>,
    ) -> LoginEvent {
        LoginEvent {
            id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            device_id_digest: None,
            fingerprint,
            ip: None,
            user_agent: None,
            channel: LoginChannel::FederationLink,
            location,
            is_new_device: true,
            alert_sent: false,
            created_at: Utc.with_ymd_and_hms(2026, 11, 29, 14, 5, 9).unwrap(),
            email: Some(recipient()),
        }
    }

    fn recipient() -> Email {
        Email::from_string("user-01@example.com".to_string()).unwrap()
    }

    fn as_map(event: &LoginEvent) -> HashMap<&'static str, String> {
        new_device_login_parameters(event, &recipient())
            .into_iter()
            .collect()
    }

    #[test]
    fn renders_known_values_as_human_labels() {
        let mut login = event(
            DeviceFingerprint {
                browser_family: BrowserFamily::Edge,
                os_family: OsFamily::MacOs,
            },
            Some(LoginLocation {
                country_code: "BR".into(),
                city: Some("Recife".into()),
            }),
        );
        login.ip = Some("203.0.113.7".parse().unwrap());

        let parameters = as_map(&login);

        assert_eq!(parameters["login_time"], "2026-11-29 14:05 UTC");
        assert_eq!(parameters["channel"], "federationLink");
        assert_eq!(parameters["ip"], "203.0.113.7");
        assert_eq!(parameters["browser"], "Microsoft Edge");
        assert_eq!(parameters["os"], "macOS");
        assert_eq!(parameters["location"], "Recife, BR");
    }

    #[test]
    fn leaves_out_unknown_values() {
        let login = event(
            DeviceFingerprint {
                browser_family: BrowserFamily::Unknown,
                os_family: OsFamily::Other,
            },
            None,
        );

        let parameters = as_map(&login);

        assert_eq!(parameters.len(), 2);
        assert!(parameters.contains_key("login_time"));
        assert!(parameters.contains_key("channel"));
    }

    #[test]
    fn location_without_city_is_the_country() {
        let login = event(
            DeviceFingerprint {
                browser_family: BrowserFamily::Chrome,
                os_family: OsFamily::Linux,
            },
            Some(LoginLocation {
                country_code: "PT".into(),
                city: None,
            }),
        );

        assert_eq!(as_map(&login)["location"], "PT");
    }

    #[test]
    fn names_the_address_used_only_when_it_is_not_the_recipient() {
        let mut login = event(
            DeviceFingerprint {
                browser_family: BrowserFamily::Chrome,
                os_family: OsFamily::Linux,
            },
            None,
        );
        assert!(!as_map(&login).contains_key("signed_in_email"));

        login.email = Some(
            Email::from_string("user-02@example.com".to_string()).unwrap(),
        );
        assert_eq!(as_map(&login)["signed_in_email"], "user-02@example.com");
    }
}
