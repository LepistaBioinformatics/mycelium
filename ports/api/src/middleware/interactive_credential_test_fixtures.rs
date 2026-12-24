//! Requests carrying an internal bearer token the gateway can verify
//! without a database, for the tests of operations that require an
//! interactive sign-in.

use crate::middleware::connection_string_test_fixtures::life_cycle;

use actix_web::{test::TestRequest, web};
use chrono::Utc;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use myc_http_tools::{
    dtos::claims::Claims,
    models::{
        auth_config::AuthConfig, internal_auth_config::InternalOauthConfig,
    },
    settings::MYCELIUM_PROVIDER_KEY,
};
use uuid::Uuid;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

/// An internal bearer token for the address, signed with the test secret
pub(crate) fn internal_bearer(email: &str) -> String {
    let now = Utc::now().timestamp();
    let claims = Claims {
        sub: Uuid::new_v4().to_string(),
        email: email.to_string(),
        exp: now + 600,
        iss: MYCELIUM_PROVIDER_KEY.to_string(),
        aud: "example.com".to_string(),
        iat: now,
    };

    encode(
        &Header::new(Algorithm::HS512),
        &claims,
        &EncodingKey::from_secret(SECRET.as_bytes()),
    )
    .unwrap()
}

/// A request able to verify internal bearer tokens, carrying none
pub(crate) fn request_verifying_bearers() -> TestRequest {
    let auth_config: AuthConfig =
        serde_json::from_value(serde_json::json!({})).unwrap();
    let internal: InternalOauthConfig =
        serde_json::from_value(serde_json::json!({ "jwtSecret": SECRET }))
            .unwrap();

    TestRequest::default()
        .app_data(web::Data::new(auth_config))
        .app_data(web::Data::new(internal))
        .app_data(web::Data::new(life_cycle()))
}

/// A request signed in interactively as the address
pub(crate) fn request_signed_in_as(email: &str) -> TestRequest {
    request_verifying_bearers().insert_header((
        "Authorization",
        format!("Bearer {}", internal_bearer(email)),
    ))
}
