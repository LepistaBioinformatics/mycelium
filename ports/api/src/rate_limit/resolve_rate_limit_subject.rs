use myc_core::domain::dtos::{
    callback::UserInfo, rate_limit::rate_limit_subject::RateLimitSubject,
};

use std::net::IpAddr;

/// Who a request is counted against.
///
/// A known account is counted by its id, a known e-mail by its normalized
/// address, and anything else by its (masked) client IP. A body identity
/// (Telegram) resolves to a profile, so it counts as the account.
pub(crate) fn resolve_rate_limit_subject(
    user_info: Option<&UserInfo>,
    client_ip: IpAddr,
) -> RateLimitSubject {
    match user_info {
        Some(UserInfo::Profile(profile)) => {
            RateLimitSubject::Account(profile.acc_id)
        }
        Some(UserInfo::Email(email)) => RateLimitSubject::email(&format!(
            "{}@{}",
            email.username, email.domain
        )),
        None => RateLimitSubject::ClientIp(client_ip),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myc_core::domain::dtos::{email::Email, profile::Profile};
    use uuid::Uuid;

    fn ip() -> IpAddr {
        "203.0.113.7".parse().unwrap()
    }

    #[test]
    fn anonymous_callers_are_counted_by_masked_ip() {
        assert_eq!(
            resolve_rate_limit_subject(None, ip()),
            RateLimitSubject::ClientIp(ip())
        );
    }

    #[test]
    fn e_mail_is_normalized_before_hashing() {
        let email = Email {
            username: "Ana".into(),
            domain: "Example.COM".into(),
        };

        let subject =
            resolve_rate_limit_subject(Some(&UserInfo::new_email(email)), ip());

        assert_eq!(subject, RateLimitSubject::email("ana@example.com"));
    }

    #[test]
    fn a_profile_is_counted_by_account_id() {
        let mut profile = Profile::default();
        profile.acc_id = Uuid::from_u128(7);

        let subject =
            resolve_rate_limit_subject(Some(&UserInfo::Profile(profile)), ip());

        assert_eq!(subject, RateLimitSubject::Account(Uuid::from_u128(7)));
    }
}
