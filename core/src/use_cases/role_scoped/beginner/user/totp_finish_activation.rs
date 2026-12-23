use super::{
    fetch_second_factor_holder, notify_totp_change, refuse_invalid_totp_code,
};
use crate::{
    domain::{
        dtos::{email::Email, native_error_codes::NativeErrorCodes},
        entities::{
            EncryptionKeyFetching, LocalMessageWrite, TenantFetching,
            UserFetching, UserUpdating,
        },
    },
    models::AccountLifeCycle,
    use_cases::shared::totp::{mark_totp_verified, refuse_verified_totp},
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Finish TOTP enrollment with a code from the authenticator app.
#[tracing::instrument(name = "totp_finish_activation", skip_all)]
pub async fn totp_finish_activation(
    email: Email,
    token: String,
    life_cycle_settings: AccountLifeCycle,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_updating_repo: Box<&dyn UserUpdating>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<(), MappedErrors> {
    let user = fetch_second_factor_holder(&email, user_fetching_repo).await?;

    refuse_verified_totp(&user)?;
    let step = refuse_invalid_totp_code(
        &user,
        &token,
        &life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?;

    if !mark_totp_verified(&user, step, user_updating_repo).await? {
        return use_case_err(format!(
            "TOTP changed while the code was checked: {}",
            email.email()
        ))
        .with_code(NativeErrorCodes::MYC00023)
        .with_exp_true()
        .as_error();
    }

    notify_totp_change(
        "email/mfa-activation-validated",
        user.email.clone(),
        life_cycle_settings,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::user::{MultiFactorAuthentication, Totp, User},
            entities::{
                MockEncryptionKeyFetching, MockLocalMessageWrite,
                MockTenantFetching, MockUserFetching, MockUserUpdating,
            },
            utils::{build_aad, AAD_FIELD_TOTP_SECRET},
        },
        models::{HmacSecretEntry, HmacSecretSet},
        use_cases::shared::totp::build_totp_generator,
    };

    use chrono::Local;
    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::entities::{CreateResponseKind, FetchResponseKind};
    use uuid::Uuid;

    const DEK: [u8; 32] = [7; 32];
    const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

    fn life_cycle() -> AccountLifeCycle {
        AccountLifeCycle {
            domain_name: SecretResolver::Value("example.com".to_string()),
            domain_url: None,
            locale: None,
            token_expiration: SecretResolver::Value(3600),
            noreply_name: None,
            noreply_email: SecretResolver::Value(
                "noreply@example.com".to_string(),
            ),
            support_name: None,
            support_email: SecretResolver::Value(
                "support@example.com".to_string(),
            ),
            token_secret: SecretResolver::Value(Uuid::new_v4().to_string()),
            hmac_primary_version: 1,
            hmac_secrets: HmacSecretSet::new(vec![HmacSecretEntry {
                version: 1,
                secret: SecretResolver::Value("test-hmac".to_string()),
            }]),
            staff_bootstrap_secret: None,
            post_quantum_signatures: Default::default(),
        }
    }

    fn email() -> Email {
        Email::from_string("user-01@example.com".to_string()).unwrap()
    }

    fn user_with_pending_totp() -> User {
        let mut user = User::new(
            Some(Uuid::new_v4()),
            "user-01".to_string(),
            email(),
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            None,
        );
        let totp = Totp::Enabled {
            verified: false,
            issuer: "Mycelium".to_string(),
            secret: Some(SECRET.to_string()),
            last_verified_step: None,
        }
        .encrypt_me(&DEK, &build_aad(None, AAD_FIELD_TOTP_SECRET))
        .unwrap();
        user.with_mfa(MultiFactorAuthentication { totp })
    }

    fn user_repo(user: User) -> MockUserFetching {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_user_by_email()
            .returning(move |_| Ok(FetchResponseKind::Found(user.clone())));
        repo
    }

    fn dek_repo() -> MockEncryptionKeyFetching {
        let mut repo = MockEncryptionKeyFetching::new();
        repo.expect_get_or_provision_dek().returning(|_, _| Ok(DEK));
        repo
    }

    fn message_repo(times: usize) -> MockLocalMessageWrite {
        let mut repo = MockLocalMessageWrite::new();
        repo.expect_send()
            .times(times)
            .returning(|_| Ok(CreateResponseKind::Created(None)));
        repo
    }

    /// Conditional write of a verified TOTP with the accepted step,
    /// conditioned on the MFA read; `written` is what the store answers.
    fn conditional_write(user: &User, written: bool) -> MockUserUpdating {
        let read_mfa = user.mfa();
        let mut repo = MockUserUpdating::new();
        repo.expect_update_mfa().times(0);
        repo.expect_compare_and_update_mfa()
            .times(1)
            .withf(move |_, expected, mfa| {
                *expected == read_mfa
                    && matches!(
                        mfa.totp,
                        Totp::Enabled {
                            verified: true,
                            last_verified_step: Some(_),
                            ..
                        }
                    )
            })
            .returning(move |_, _, _| Ok(written));
        repo
    }

    async fn finish(
        user: User,
        updating: &MockUserUpdating,
        messages: &MockLocalMessageWrite,
    ) -> Result<(), MappedErrors> {
        let mut tenants = MockTenantFetching::new();
        tenants.expect_get_tenant_public_by_id().times(0);
        let code = build_totp_generator(SECRET, &email())
            .unwrap()
            .generate_current()
            .unwrap();

        totp_finish_activation(
            email(),
            code,
            life_cycle(),
            Box::new(&user_repo(user)),
            Box::new(updating),
            Box::new(messages),
            Box::new(&tenants),
            Box::new(&dek_repo()),
        )
        .await
    }

    #[tokio::test]
    async fn totp_finish_activation_persists_verified_step_and_notifies(
    ) -> Result<(), MappedErrors> {
        let user = user_with_pending_totp();
        let updating = conditional_write(&user, true);

        finish(user, &updating, &message_repo(1)).await
    }

    #[tokio::test]
    async fn totp_finish_activation_with_mfa_changed_meanwhile_is_refused() {
        let user = user_with_pending_totp();
        let updating = conditional_write(&user, false);

        let result = finish(user, &updating, &message_repo(0)).await;

        assert!(result.unwrap_err().has_str_code("MYC00023"));
    }
}
