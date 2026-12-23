use crate::models::{
    identity_provider::IdentityProvider as IdentityProviderModel,
    user::User as UserModel,
};

use chrono::Local;
use myc_core::domain::dtos::{
    email::Email,
    user::{MultiFactorAuthentication, Provider, User},
};
use mycelium_base::{
    dtos::Parent,
    utils::errors::{fetching_err, MappedErrors},
};
use serde_json::from_value;

/// Rebuilds the domain `User` from a `(user, identity_provider)` row pair,
/// redacting the MFA secrets when `redact_mfa` is set
pub(super) fn map_user_row_to_dto(
    user_record: UserModel,
    provider_record: IdentityProviderModel,
    redact_mfa: bool,
) -> Result<User, MappedErrors> {
    let provider = match provider_record.name {
        Some(name) => Provider::External(name),
        None => Provider::Internal,
    };

    let user = User::new(
        Some(user_record.id),
        user_record.username,
        Email::from_string(user_record.email)?,
        Some(user_record.first_name),
        Some(user_record.last_name),
        user_record.is_active,
        user_record.created.and_utc().with_timezone(&Local),
        user_record
            .updated
            .map(|moment| moment.and_utc().with_timezone(&Local)),
        user_record.account_id.map(Parent::Id),
        Some(provider),
    )
    .with_principal(user_record.is_principal);

    let Some(mfa) = user_record.mfa else {
        return Ok(user);
    };

    let mut mfa = from_value::<MultiFactorAuthentication>(mfa)
        .map_err(|e| fetching_err(format!("Failed to parse MFA data: {e}")))?;

    if redact_mfa {
        mfa.redact_secrets();
    }

    Ok(user.clone().with_mfa(mfa))
}
