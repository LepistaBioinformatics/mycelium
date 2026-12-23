use crate::{
    domain::{
        dtos::{
            pending_totp::PendingTotp, totp_secret_digest::TotpSecretDigest,
            user::User,
        },
        entities::{
            EncryptionKeyFetching, HostedLoginSessionUpdating, UserUpdating,
        },
    },
    models::AccountLifeCycle,
    use_cases::shared::totp::{provision_pending_totp, read_pending_totp},
};

use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};

/// The session's secret when still reusable, a fresh one otherwise
pub(super) async fn session_pending_totp(
    session_id: &str,
    user: &User,
    session_digest: Option<TotpSecretDigest>,
    life_cycle_settings: &AccountLifeCycle,
    session_updating_repo: Box<&dyn HostedLoginSessionUpdating>,
    user_updating_repo: Box<&dyn UserUpdating>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<Option<PendingTotp>, MappedErrors> {
    if let Some(pending) = reusable_pending_totp(
        user,
        session_digest,
        life_cycle_settings,
        Box::new(*encryption_key_fetching_repo),
    )
    .await?
    {
        return Ok(Some(pending));
    }

    provision_for_session(
        session_id,
        user,
        life_cycle_settings,
        session_updating_repo,
        user_updating_repo,
        encryption_key_fetching_repo,
    )
    .await
}

async fn reusable_pending_totp(
    user: &User,
    session_digest: Option<TotpSecretDigest>,
    life_cycle_settings: &AccountLifeCycle,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<Option<PendingTotp>, MappedErrors> {
    let Some(session_digest) = session_digest else {
        return Ok(None);
    };

    let pending = read_pending_totp(
        user,
        true,
        life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?;

    Ok(pending.filter(|pending| pending.secret_digest == session_digest))
}

/// A fresh secret for the user, remembered by the session as its digest.
async fn provision_for_session(
    session_id: &str,
    user: &User,
    life_cycle_settings: &AccountLifeCycle,
    session_updating_repo: Box<&dyn HostedLoginSessionUpdating>,
    user_updating_repo: Box<&dyn UserUpdating>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<Option<PendingTotp>, MappedErrors> {
    let pending = provision_pending_totp(
        user,
        true,
        life_cycle_settings,
        user_updating_repo,
        encryption_key_fetching_repo,
    )
    .await?;

    match session_updating_repo
        .set_enrollment_secret_digest(session_id, pending.secret_digest.clone())
        .await?
    {
        FetchResponseKind::Found(_) => Ok(Some(pending)),
        FetchResponseKind::NotFound(_) => Ok(None),
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------
