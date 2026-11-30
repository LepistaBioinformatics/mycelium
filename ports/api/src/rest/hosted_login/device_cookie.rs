use super::HOSTED_LOGIN_PATH;

use actix_web::{
    cookie::{time::Duration, Cookie, SameSite},
    HttpRequest,
};
use myc_core::domain::dtos::login_tracking::DeviceId;

const DEVICE_COOKIE: &str = "myc_device";

/// Long-lived cookie identifying the browser across hosted logins, for the
/// new-device login alert. Same attributes as the session cookie, plus
/// `Max-Age`.
pub(super) fn device_cookie(
    device_id: &DeviceId,
    secure: bool,
    lifetime_days: u32,
) -> Cookie<'static> {
    Cookie::build(DEVICE_COOKIE, device_id.as_str().to_owned())
        .path(HOSTED_LOGIN_PATH)
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .max_age(Duration::days(i64::from(lifetime_days)))
        .finish()
}

/// The browser's device id; a missing or malformed cookie is `None`.
pub(super) fn read_device_id(req: &HttpRequest) -> Option<DeviceId> {
    req.cookie(DEVICE_COOKIE)
        .and_then(|cookie| DeviceId::from_cookie_value(cookie.value()))
}

#[cfg(test)]
mod tests {
    use super::*;

    use actix_web::test::TestRequest;

    #[test]
    fn cookie_is_http_only_lax_scoped_and_long_lived() {
        let device_id = DeviceId::generate();

        let cookie = device_cookie(&device_id, true, 400);

        assert_eq!(cookie.name(), DEVICE_COOKIE);
        assert_eq!(cookie.value(), device_id.as_str());
        assert_eq!(cookie.path(), Some(HOSTED_LOGIN_PATH));
        assert_eq!(cookie.http_only(), Some(true));
        assert_eq!(cookie.secure(), Some(true));
        assert_eq!(cookie.same_site(), Some(SameSite::Lax));
        assert_eq!(cookie.max_age(), Some(Duration::days(400)));
    }

    #[test]
    fn cookie_is_not_secure_on_plain_http() {
        let cookie = device_cookie(&DeviceId::generate(), false, 400);

        assert_eq!(cookie.secure(), Some(false));
    }

    #[test]
    fn valid_cookie_is_read_back() {
        let device_id = DeviceId::generate();
        let req = TestRequest::default()
            .cookie(Cookie::new(DEVICE_COOKIE, device_id.as_str().to_owned()))
            .to_http_request();

        assert_eq!(read_device_id(&req), Some(device_id));
    }

    #[test]
    fn missing_or_malformed_cookie_reads_as_none() {
        let missing = TestRequest::default().to_http_request();
        let malformed = TestRequest::default()
            .cookie(Cookie::new(DEVICE_COOKIE, "forged"))
            .to_http_request();

        assert_eq!(read_device_id(&missing), None);
        assert_eq!(read_device_id(&malformed), None);
    }
}
