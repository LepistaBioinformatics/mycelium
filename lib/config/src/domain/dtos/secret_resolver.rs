use crate::{
    get_vault_config, optional_config::OptionalConfig,
    use_cases::read_secret_file,
};

use mycelium_base::utils::errors::{execution_err, MappedErrors};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fmt::{self, Debug},
    str::FromStr,
};
use utoipa::ToSchema;

/// A secret resolver
///
/// The secret resolver is a way to resolve a secret value from different
/// sources.
///
/// `Debug` never prints a literal value: `Value(<redacted>)`.
///
#[derive(Clone, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SecretResolver<T> {
    /// Retrieve the value from the environment variable
    ///
    /// The value should be the name of the environment variable.
    ///
    /// # Example
    ///
    /// ```bash
    /// export MY_ENV_VAR="my_value"
    /// ```
    ///
    /// ```yaml
    /// databaseUrl:
    ///     env: "MY_ENV_VAR"
    /// ```
    ///
    /// The value of `databaseUrl` will be `my_value`
    ///
    Env(String),

    /// Retrieve the value from the vault
    ///
    /// The value should be the name of the vault secret.
    ///
    /// # Example
    ///
    /// ```yaml
    /// databaseUrl:
    ///     vault:
    ///         path: "my_vault_secret"
    ///         key: "my_key"
    /// ```
    ///
    /// The value of `databaseUrl` will be the value of the secret located at
    /// `path/my_vault_secret` in the vault.
    ///
    Vault { path: String, key: String },

    /// Retrieve the value from a file
    ///
    /// The value is the file's path. A relative path is resolved against
    /// `$CREDENTIALS_DIRECTORY` (systemd credentials). The file is read on
    /// each use, so a rotated file applies without a restart; one trailing
    /// line ending is trimmed.
    ///
    /// # Example
    ///
    /// ```toml
    /// databaseUrl = { file = "/run/secrets/database_url" }
    /// ```
    ///
    File(String),

    /// Retrieve the value directly from a configuration file
    ///
    /// The value should be the value itself.
    ///
    /// # Example
    ///
    /// ```yaml
    /// databaseUrl: "my_value"
    /// ```
    ///
    #[serde(untagged)]
    Value(T),
}

impl<T> Debug for SecretResolver<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretResolver::Env(env) => {
                f.debug_tuple("Env").field(env).finish()
            }
            SecretResolver::Vault { path, key } => f
                .debug_struct("Vault")
                .field("path", path)
                .field("key", key)
                .finish(),
            SecretResolver::File(path) => {
                f.debug_tuple("File").field(path).finish()
            }
            SecretResolver::Value(_) => f.write_str("Value(<redacted>)"),
        }
    }
}

impl<T: FromStr + Debug + Clone> SecretResolver<T> {
    /// Returns the value of the environment variable if it exists, otherwise
    /// returns the value.
    pub fn get_or_error(&self) -> Result<T, MappedErrors> {
        match self {
            //
            // Return the value directly
            //
            SecretResolver::Value(value) => Ok(value.to_owned()),
            //
            // Retrieve the value from the environment variable
            //
            SecretResolver::Env(env) => match std::env::var(env) {
                Ok(value) => match value.parse::<T>() {
                    Ok(res) => Ok(res),
                    Err(_) => execution_err(format!(
                        "Could not parse environment variable {env} as {}",
                        std::any::type_name::<T>()
                    ))
                    .as_error(),
                },
                Err(err) => execution_err(format!(
                    "Could not parse environment variable {env}: {err}"
                ))
                .as_error(),
            },
            //
            // Retrieve the value from a file
            //
            SecretResolver::File(path) => parse_secret_file(path),
            //
            // Retrieve value from the vault using simple HTTP GET
            //
            SecretResolver::Vault { path, key } => {
                panic!(
                    "Vault config should not be used in sync context: {path}/{key}",
                    path = path,
                    key = key
                )
            }
        }
    }

    #[tracing::instrument(name = "async_get_or_error", skip_all)]
    pub async fn async_get_or_error(&self) -> Result<T, MappedErrors> {
        match self {
            //
            // Return the value directly
            //
            SecretResolver::Value(value) => Ok(value.to_owned()),
            //
            // Retrieve the value from the environment variable
            //
            SecretResolver::Env(env) => match std::env::var(env) {
                Ok(value) => match value.parse::<T>() {
                    Ok(res) => Ok(res),
                    Err(_) => execution_err(format!(
                        "Could not parse environment variable {env} as {}",
                        std::any::type_name::<T>()
                    ))
                    .as_error(),
                },
                Err(err) => execution_err(format!(
                    "Could not parse environment variable {env}: {err}"
                ))
                .as_error(),
            },
            //
            // Retrieve the value from a file
            //
            SecretResolver::File(path) => parse_secret_file(path),
            //
            // Retrieve value from the vault using simple HTTP GET
            //
            SecretResolver::Vault { path, key } => {
                tracing::trace!(
                    "Resolving remote secret from vault: {path}/{key}",
                    path = path,
                    key = key
                );
                //
                // Get the vault configuration
                //
                let config = match get_vault_config() {
                    OptionalConfig::Disabled => {
                        panic!("Vault config not initialized")
                    }
                    OptionalConfig::Enabled(config) => config,
                };

                let token = match config.token {
                    SecretResolver::Vault { path, key } => {
                        return execution_err(format!(
                            "Vault config should not be used to initialize vault client: trying {path}/{key}",
                            path = path,
                            key = key
                        ))
                            .as_error()
                    },
                    _ => config.token.get_or_error()?
                };

                //
                // Fetch the secret from the vault
                //
                let response = match Client::new()
                    .get(format!(
                        "{}/{}/data/{}",
                        config.url,
                        config.version_with_namespace,
                        path.to_owned()
                    ))
                    .header("X-Vault-Token", token)
                    .send()
                    .await
                {
                    Ok(res) => res,
                    Err(err) => {
                        return execution_err(format!(
                            "Could not fetch secret from vault: {err}"
                        ))
                        .as_error()
                    }
                };

                //
                // Check the response status
                //
                match response.status() {
                    reqwest::StatusCode::OK => {}
                    _ => {
                        return execution_err(format!(
                            "Invalid vault response. Please verify the vault connection credentials: status {status}",
                            status = response.status()
                        ))
                        .as_error()
                    }
                }

                //
                // Extract response JSON
                //
                let vault_response =
                    match response.json::<VaultResponse>().await {
                        Ok(res) => res,
                        Err(err) => {
                            return execution_err(format!(
                                "Unable to parse vault response: {err}"
                            ))
                            .as_error()
                        }
                    };

                let binding = key.clone();
                let search_key = binding.as_str();

                let _value = match vault_response.data.data.get(search_key) {
                    Some(value) => value.to_owned(),
                    None => {
                        return execution_err(
                            format!("Invalid vault secret path. Please verify: {path}/{key}",
                                path = path,
                                key = key
                            )
                        )
                        .as_error()
                    }
                };

                //
                // Parse the response
                //
                match _value.parse::<T>() {
                    Ok(res) => Ok(res),
                    Err(_) => execution_err(format!(
                        "Could not parse vault secret: {path}/{key}",
                        path = path,
                        key = key
                    ))
                    .as_error(),
                }
            }
        }
    }
}

fn parse_secret_file<T: FromStr>(path: &str) -> Result<T, MappedErrors> {
    read_secret_file(path)?.parse::<T>().or_else(|_| {
        execution_err(format!(
            "Could not parse secret file {path} as {}",
            std::any::type_name::<T>()
        ))
        .as_error()
    })
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
struct VaultResponse {
    data: VaultData,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
struct VaultData {
    data: HashMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Settings {
        secret: SecretResolver<String>,
        port: SecretResolver<u16>,
    }

    fn scratch_file(name: &str, content: &str) -> String {
        let path = std::env::temp_dir()
            .join(format!("myc-secret-resolver-{}-{name}", std::process::id()));
        std::fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_string()
    }

    #[test]
    fn debug_redacts_literal_values_only() {
        let value = SecretResolver::Value("literal-secret".to_string());
        let env: SecretResolver<String> = SecretResolver::Env("NAME".into());
        let file: SecretResolver<String> =
            SecretResolver::File("/run/secrets/name".into());
        let vault: SecretResolver<String> = SecretResolver::Vault {
            path: "myc/core".into(),
            key: "name".into(),
        };

        assert_eq!(format!("{value:?}"), "Value(<redacted>)");
        assert_eq!(format!("{env:?}"), "Env(\"NAME\")");
        assert_eq!(format!("{file:?}"), "File(\"/run/secrets/name\")");
        assert_eq!(
            format!("{vault:?}"),
            "Vault { path: \"myc/core\", key: \"name\" }"
        );
    }

    #[test]
    fn file_is_read_from_toml_and_json() {
        let settings: Settings = toml::from_str(
            r#"
                secret = { file = "/run/secrets/secret" }
                port = 8080
            "#,
        )
        .unwrap();

        assert_eq!(
            settings.secret,
            SecretResolver::File("/run/secrets/secret".into())
        );
        assert_eq!(settings.port, SecretResolver::Value(8080));

        let json = serde_json::to_string(&settings.secret).unwrap();

        assert_eq!(json, r#"{"file":"/run/secrets/secret"}"#);
        assert_eq!(
            serde_json::from_str::<SecretResolver<String>>(&json).unwrap(),
            settings.secret
        );
    }

    #[tokio::test]
    async fn file_resolves_in_sync_and_async_paths() -> Result<(), MappedErrors>
    {
        let secret: SecretResolver<String> =
            SecretResolver::File(scratch_file("secret", "secret-01\n"));
        let port: SecretResolver<u16> =
            SecretResolver::File(scratch_file("port", "8080\n"));

        assert_eq!(secret.get_or_error()?, "secret-01");
        assert_eq!(secret.async_get_or_error().await?, "secret-01");
        assert_eq!(port.async_get_or_error().await?, 8080);

        Ok(())
    }

    #[test]
    fn parse_errors_never_carry_the_value() {
        let file: SecretResolver<u16> =
            SecretResolver::File(scratch_file("bad-port", "not-a-port-01"));

        let err = file.get_or_error().unwrap_err().to_string();
        assert!(!err.contains("not-a-port-01"));

        std::env::set_var("MYC_TEST_SECRET_RESOLVER_PORT", "not-a-port-02");
        let env: SecretResolver<u16> =
            SecretResolver::Env("MYC_TEST_SECRET_RESOLVER_PORT".into());

        let err = env.get_or_error().unwrap_err().to_string();
        assert!(err.contains("MYC_TEST_SECRET_RESOLVER_PORT"));
        assert!(err.contains("u16"));
        assert!(!err.contains("not-a-port-02"));
    }
}
