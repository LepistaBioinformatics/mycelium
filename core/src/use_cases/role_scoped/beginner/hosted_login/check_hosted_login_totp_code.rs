use crate::{
    domain::{
        dtos::{
            hosted_login::{
                HostedLoginSecondFactor, HostedLoginSecondFactorStage,
            },
            totp_secret_digest::TotpSecretDigest,
            user::{Totp, User},
        },
        entities::{EncryptionKeyFetching, UserUpdating},
    },
    models::AccountLifeCycle,
    use_cases::shared::totp::{
        mark_totp_verified, read_pending_totp, verify_totp_code,
    },
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Whether the TOTP code passes the session's second-factor stage.
///
/// A Challenge checks the user's verified secret. An Enrollment checks the
/// user's unverified secret only when it is the one the session showed
/// (same digest), and marks it verified on success. An accepted code's time
/// step is persisted in both cases, so the code cannot be replayed in
/// another session. The write is conditional on the stored MFA being
/// unchanged; when it changed meanwhile the code is rejected.
pub(super) async fn check_hosted_login_totp_code(
    user: &User,
    code: &str,
    second_factor: HostedLoginSecondFactor,
    life_cycle_settings: &AccountLifeCycle,
    user_updating_repo: Box<&dyn UserUpdating>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<bool, MappedErrors> {
    match second_factor.stage {
        HostedLoginSecondFactorStage::Challenge => {
            check_challenge_code(
                user,
                code,
                life_cycle_settings,
                user_updating_repo,
                encryption_key_fetching_repo,
            )
            .await
        }
        HostedLoginSecondFactorStage::Enrollment => {
            check_enrollment_code(
                user,
                code,
                second_factor.enrollment_secret_digest,
                life_cycle_settings,
                user_updating_repo,
                encryption_key_fetching_repo,
            )
            .await
        }
    }
}

async fn check_challenge_code(
    user: &User,
    code: &str,
    life_cycle_settings: &AccountLifeCycle,
    user_updating_repo: Box<&dyn UserUpdating>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<bool, MappedErrors> {
    if !matches!(user.mfa().totp, Totp::Enabled { verified: true, .. }) {
        return use_case_err(format!(
            "TOTP challenge without a verified TOTP: {}",
            user.email.email()
        ))
        .as_error();
    }

    let Some(step) = verify_totp_code(
        user,
        code,
        life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?
    else {
        return Ok(false);
    };

    mark_totp_verified(user, step, user_updating_repo).await
}

/// `false` (not an error) when the stored secret is not the one this
/// session showed: the page is rendered again with a matching secret.
async fn check_enrollment_code(
    user: &User,
    code: &str,
    session_digest: Option<TotpSecretDigest>,
    life_cycle_settings: &AccountLifeCycle,
    user_updating_repo: Box<&dyn UserUpdating>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<bool, MappedErrors> {
    if !is_secret_shown_by_session(
        user,
        session_digest,
        life_cycle_settings,
        Box::new(*encryption_key_fetching_repo),
    )
    .await?
    {
        return Ok(false);
    }

    let Some(step) = verify_totp_code(
        user,
        code,
        life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?
    else {
        return Ok(false);
    };

    // Writes back the secret held by `user`: the one just checked
    mark_totp_verified(user, step, user_updating_repo).await
}

async fn is_secret_shown_by_session(
    user: &User,
    session_digest: Option<TotpSecretDigest>,
    life_cycle_settings: &AccountLifeCycle,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<bool, MappedErrors> {
    let Some(session_digest) = session_digest else {
        return Ok(false);
    };

    let Some(pending) = read_pending_totp(
        user,
        false,
        life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?
    else {
        return use_case_err(format!(
            "TOTP enrollment without an unverified secret: {}",
            user.email.email()
        ))
        .as_error();
    };

    Ok(pending.secret_digest == session_digest)
}
