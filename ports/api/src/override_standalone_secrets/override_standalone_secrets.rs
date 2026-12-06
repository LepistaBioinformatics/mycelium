use super::resolve_standalone_secret::resolve_standalone_secret;
use crate::models::config_handler::ConfigHandler;

use myc_config::{
    optional_config::OptionalConfig, secret_resolver::SecretResolver,
};
use myc_http_tools::models::internal_auth_config::InternalOauthConfig;
use std::path::PathBuf;

/// Replace the standalone secrets of `config` with their resolved values
/// (SM-R9)
///
/// `tokenSecret`/`hmacSecrets`/`jwtSecret` resolve in this order: an
/// operator-supplied `{ env = "..." }` resolver (explicit, same as full
/// mode) first; otherwise the config file's literal is treated as the
/// shipped placeholder (see settings/config.standalone.example.toml) and
/// the real secret is resolved (or generated, on first boot) from the OS
/// keyring / an encrypted local file next to the SQLite database.
///
pub(crate) async fn override_standalone_secrets(
    config: ConfigHandler,
) -> ConfigHandler {
    let mut config = config;

    let sqlite_path = match config.sqlite.path.async_get_or_error().await {
        Ok(path) => path,
        Err(err) => panic!("Error on get sqlite path: {err}"),
    };

    let secrets_dir = std::path::Path::new(&sqlite_path)
        .parent()
        .map(|parent| parent.join(".secrets"))
        .unwrap_or_else(|| PathBuf::from(".secrets"));

    let token_secret = match resolve_standalone_secret(
        Some(config.core.account_life_cycle.token_secret_resolver()),
        "mycelium-standalone",
        &secrets_dir,
        "token_secret",
    )
    .await
    {
        Ok(secret) => secret,
        Err(err) => panic!("Error resolving token secret: {err}"),
    };

    let hmac_secret = match resolve_standalone_secret(
        config
            .core
            .account_life_cycle
            .primary_hmac_secret_resolver(),
        "mycelium-standalone",
        &secrets_dir,
        "hmac_secret",
    )
    .await
    {
        Ok(secret) => secret,
        Err(err) => panic!("Error resolving hmac secret: {err}"),
    };

    config.core.account_life_cycle = config
        .core
        .account_life_cycle
        .with_token_secret_override(token_secret)
        .with_hmac_secret_override(hmac_secret);

    // Internal (database-backed) JWT auth is opt-in via
    // `[auth.internal.define]` in the config file -- only resolve/
    // override its `jwtSecret` when the operator has actually enabled
    // it; leave it untouched if disabled.
    if let OptionalConfig::Enabled(internal) = &config.auth.internal {
        let jwt_secret = match resolve_standalone_secret(
            Some(&internal.jwt_secret),
            "mycelium-standalone",
            &secrets_dir,
            "jwt_secret",
        )
        .await
        {
            Ok(secret) => secret,
            Err(err) => panic!("Error resolving jwt secret: {err}"),
        };

        config.auth.internal = OptionalConfig::Enabled(InternalOauthConfig {
            jwt_secret: SecretResolver::Value(jwt_secret),
            jwt_expires_in: internal.jwt_expires_in.clone(),
        });
    }

    config
}
