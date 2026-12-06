//! Standalone boot step: resolve (or generate) the instance secrets locally,
//! since standalone mode has no Vault (SM-R9).

mod override_standalone_secrets;
mod resolve_standalone_secret;

pub(crate) use override_standalone_secrets::override_standalone_secrets;
