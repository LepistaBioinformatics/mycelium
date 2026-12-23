use myc_config::{
    resolve_or_generate_standalone_secret, secret_resolver::SecretResolver,
};
use mycelium_base::utils::errors::MappedErrors;

/// Resolve one standalone secret (SM-R9), honoring an operator-supplied
/// `Env` or `File` resolver as the explicit override -- same precedence full
/// mode gives `SecretResolver::Env`/`File`/`Value` -- before falling back to the
/// keyring/file/generate flow. A bare `Value(...)` resolver (the shipped
/// example config's placeholder) is treated as "not configured", not as an
/// explicit secret.
pub(super) async fn resolve_standalone_secret(
    existing: Option<&SecretResolver<String>>,
    keyring_service: &str,
    secrets_dir: &std::path::Path,
    name: &str,
) -> Result<String, MappedErrors> {
    if let Some(resolver @ (SecretResolver::Env(_) | SecretResolver::File(_))) =
        existing
    {
        return resolver.async_get_or_error().await;
    }

    resolve_or_generate_standalone_secret(keyring_service, secrets_dir, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_file_resolver_overrides_the_generated_secret(
    ) -> Result<(), MappedErrors> {
        let path = std::env::temp_dir()
            .join(format!("myc-standalone-secret-{}", std::process::id()));
        std::fs::write(&path, "secret-01\n").unwrap();

        let resolver = SecretResolver::File(path.to_str().unwrap().to_string());

        // A secrets dir that does not exist: the fallback flow must not run
        let secret = resolve_standalone_secret(
            Some(&resolver),
            "myc-test-unused",
            std::path::Path::new("/nonexistent/myc-test-secrets"),
            "tokenSecret",
        )
        .await?;

        assert_eq!(secret, "secret-01");

        Ok(())
    }
}
