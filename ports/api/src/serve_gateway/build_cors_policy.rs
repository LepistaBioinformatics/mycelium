use actix_cors::Cors;
use myc_http_tools::settings::DEFAULT_REQUEST_ID_KEY;
use oauth2::http::HeaderName;
use reqwest::header::{
    ACCEPT, ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_METHODS,
    ACCESS_CONTROL_ALLOW_ORIGIN, CONTENT_LENGTH, CONTENT_TYPE,
};
use std::str::FromStr;
use tracing::trace;

/// The CORS policy of one worker: only the configured origins are allowed
pub(super) fn build_cors_policy(allowed_origins: Vec<String>) -> Cors {
    let cors = Cors::default()
        .allowed_origin_fn(move |origin, _| {
            allowed_origins.contains(&origin.to_str().unwrap_or("").to_string())
        })
        .expose_headers(vec![
            ACCESS_CONTROL_ALLOW_CREDENTIALS,
            ACCESS_CONTROL_ALLOW_METHODS,
            ACCESS_CONTROL_ALLOW_ORIGIN,
            CONTENT_LENGTH,
            CONTENT_TYPE,
            ACCEPT,
            HeaderName::from_str(DEFAULT_REQUEST_ID_KEY).unwrap(),
        ])
        .allow_any_header()
        .allow_any_method()
        .max_age(3600);

    trace!("Configured Cors: {:?}", cors);

    cors
}
