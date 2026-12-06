use myc_config::{
    resolve_or_generate_standalone_secret, secret_resolver::SecretResolver,
};
use mycelium_base::utils::errors::MappedErrors;

/// Resolve one standalone secret (SM-R9), honoring an operator-supplied
/// `Env` resolver as the explicit override -- same precedence full mode
/// gives `SecretResolver::Env`/`Value` -- before falling back to the
/// keyring/file/generate flow. A bare `Value(...)` resolver (the shipped
/// example config's placeholder) is treated as "not configured", not as an
/// explicit secret.
pub(super) async fn resolve_standalone_secret(
    existing: Option<&SecretResolver<String>>,
    keyring_service: &str,
    secrets_dir: &std::path::Path,
    name: &str,
) -> Result<String, MappedErrors> {
    if let Some(resolver @ SecretResolver::Env(_)) = existing {
        return resolver.async_get_or_error().await;
    }

    resolve_or_generate_standalone_secret(keyring_service, secrets_dir, name)
}
