use super::json_rpc_error_code::JsonRpcErrorCode;

use actix_web::{
    http::header::{HeaderValue, CONTENT_ENCODING, CONTENT_TYPE},
    HttpRequest,
};

/// Only plain UTF-8 JSON is read: what the gateway cannot read the way the
/// service will is refused.
pub(super) fn check_json_rpc_headers(
    req: &HttpRequest,
) -> Result<(), JsonRpcErrorCode> {
    let plain = req.headers().get_all(CONTENT_ENCODING).all(is_identity);
    let mut types = req.headers().get_all(CONTENT_TYPE);
    let single_json =
        types.next().is_some_and(is_utf8_json) && types.next().is_none();

    match plain && single_json {
        true => Ok(()),
        false => Err(JsonRpcErrorCode::UnsupportedContent),
    }
}

fn is_identity(value: &HeaderValue) -> bool {
    value
        .to_str()
        .is_ok_and(|value| value.trim().eq_ignore_ascii_case("identity"))
}

fn is_utf8_json(value: &HeaderValue) -> bool {
    let Ok(value) = value.to_str() else {
        return false;
    };
    let mut parts = value.split(';').map(str::trim);
    let json = parts.next().is_some_and(|essence| {
        essence.eq_ignore_ascii_case("application/json")
            || essence.eq_ignore_ascii_case("application/json-rpc")
    });

    json && parts.all(is_not_another_charset)
}

fn is_not_another_charset(parameter: &str) -> bool {
    let (name, value) = parameter.split_once('=').unwrap_or((parameter, ""));

    !name.trim().eq_ignore_ascii_case("charset")
        || value.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
}
