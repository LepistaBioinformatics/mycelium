use super::SmtpSecurity;

use lettre::{transport::smtp::authentication::Credentials, SmtpTransport};
use myc_config::{
    load_config_from_file, optional_config::OptionalConfig,
    secret_resolver::SecretResolver,
};
use mycelium_base::utils::errors::{creation_err, execution_err, MappedErrors};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmtpConfig {
    pub host: SecretResolver<String>,

    /// SMTP AUTH credentials. Set both, or neither: without them the
    /// transport skips `AUTH`, for a relay that authorizes the sender by
    /// source IP or certificate (e.g. a Microsoft 365 inbound connector on
    /// port 25, #276). Setting only one of the two is a config error.
    #[serde(default)]
    pub username: Option<SecretResolver<String>>,

    #[serde(default)]
    pub password: Option<SecretResolver<String>>,

    pub port: SecretResolver<u16>,

    /// TLS mode for the connection. When omitted, it is auto-selected from
    /// `port` (587 -> STARTTLS, otherwise implicit TLS) so existing 465
    /// deployments are unaffected and 587 providers work without extra config.
    #[serde(default)]
    pub security: Option<SmtpSecurity>,
}

unsafe impl Send for SmtpConfig {}

// Loaded on its own -- not bundled with `QueueConfig` -- so full mode
// (where SMTP is required) doesn't force standalone's `[queue]`
// loader to also require a `[smtp]` section it has no use for.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TmpConfig {
    smtp: SmtpConfig,
}

// Standalone's `[smtp]` is opt-in -- defaults to `Disabled` when the section
// is absent, so standalone builds don't need a config change at all.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OptionalTmpConfig {
    #[serde(default)]
    smtp: OptionalConfig<SmtpConfig>,
}

impl SmtpConfig {
    pub fn from_default_config_file(
        file: PathBuf,
    ) -> Result<Self, MappedErrors> {
        if !file.exists() {
            return creation_err(format!(
                "Could not find config file: {}",
                file.to_str().unwrap()
            ))
            .as_error();
        }

        match load_config_from_file::<TmpConfig>(file) {
            Ok(config) => Ok(config.smtp),
            Err(err) => Err(err),
        }
    }

    /// Load `[smtp]` as optional -- used by the `standalone` build, where
    /// real SMTP is opt-in (SM-R8): if absent, `select_local_transport`
    /// falls through to file/stub instead.
    pub fn from_optional_config_file(
        file: PathBuf,
    ) -> Result<OptionalConfig<Self>, MappedErrors> {
        if !file.exists() {
            return creation_err(format!(
                "Could not find config file: {}",
                file.to_str().unwrap()
            ))
            .as_error();
        }

        match load_config_from_file::<OptionalTmpConfig>(file) {
            Ok(config) => Ok(config.smtp),
            Err(err) => Err(err),
        }
    }

    /// Build a real `SmtpTransport` from this config. Shared by full mode's
    /// `NotifierClientImpl` and standalone's opt-in SMTP wiring (SM-R8), so
    /// the connection-building logic exists in exactly one place. The TLS mode
    /// is taken from `security`, falling back to a port-based default (#178).
    #[tracing::instrument(name = "build_smtp_transport", skip_all)]
    pub async fn build_transport(&self) -> Result<SmtpTransport, MappedErrors> {
        let host = self.host.async_get_or_error().await?;
        let credentials = self.credentials().await?;
        let port = self.port.async_get_or_error().await?;

        let security = self
            .security
            .unwrap_or_else(|| SmtpSecurity::from_port(port));

        let builder = match security {
            SmtpSecurity::StartTls => SmtpTransport::starttls_relay(&host),
            SmtpSecurity::Implicit => SmtpTransport::relay(&host),
        }
        .map_err(|err| {
            execution_err(format!("Failed to connect to SMTP: {err}"))
        })?;

        let builder = match credentials {
            Some(credentials) => builder.credentials(credentials),
            None => builder,
        };

        Ok(builder.port(port).build())
    }

    /// Resolve the SMTP AUTH credentials: `None` when neither `username` nor
    /// `password` is set (unauthenticated relay), an error when only one is.
    async fn credentials(&self) -> Result<Option<Credentials>, MappedErrors> {
        match (&self.username, &self.password) {
            (Some(username), Some(password)) => Ok(Some(Credentials::new(
                username.async_get_or_error().await?,
                password.async_get_or_error().await?,
            ))),
            (None, None) => Ok(None),
            _ => creation_err(
                "Invalid [smtp] config: set both `username` and `password`, \
                or neither for a relay that does not require authentication",
            )
            .as_error(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(toml: &str) -> SmtpConfig {
        toml::from_str::<TmpConfig>(toml).unwrap().smtp
    }

    #[tokio::test]
    async fn resolves_credentials_when_both_are_set() {
        let config = parse(
            r#"
            [smtp]
            host = "smtp.example.com"
            username = "user"
            password = "secret"
            port = 587
            "#,
        );

        assert_eq!(
            config.credentials().await.unwrap(),
            Some(Credentials::new("user".into(), "secret".into()))
        );
        assert!(config.build_transport().await.is_ok());
    }

    #[tokio::test]
    async fn skips_authentication_when_neither_is_set() {
        let config = parse(
            r#"
            [smtp]
            host = "tenant.mail.protection.outlook.com"
            port = 25
            security = "starttls"
            "#,
        );

        assert!(config.username.is_none());
        assert!(config.password.is_none());
        assert_eq!(config.credentials().await.unwrap(), None);
        assert!(config.build_transport().await.is_ok());
    }

    #[tokio::test]
    async fn rejects_only_one_of_username_and_password() {
        for field in [r#"username = "user""#, r#"password = "secret""#] {
            let config = parse(&format!(
                "[smtp]\nhost = \"smtp.example.com\"\n{field}\nport = 587\n"
            ));

            assert!(config.credentials().await.is_err());
            assert!(config.build_transport().await.is_err());
        }
    }
}
