use super::{
    fetch_second_factor_holder, notify_totp_change, refuse_invalid_totp_code,
};
use crate::{
    domain::{
        dtos::{
            email::Email,
            native_error_codes::NativeErrorCodes,
            user::{MultiFactorAuthentication, Totp, User},
        },
        entities::{
            AccountFetching, EncryptionKeyFetching, LocalMessageWrite,
            TenantFetching, UserFetching, UserUpdating,
        },
    },
    models::{AccountLifeCycle, TotpPolicyConfig},
    use_cases::shared::totp::is_account_covered_by_totp_policy,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Disable the user's TOTP after checking a current code.
///
/// Refused with `MYC00044` when the account type is covered by
/// `[auth.totp] requiredFor`.
#[tracing::instrument(name = "totp_disable", skip_all)]
pub async fn totp_disable(
    email: Email,
    token: String,
    life_cycle_settings: AccountLifeCycle,
    totp_policy: &TotpPolicyConfig,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_updating_repo: Box<&dyn UserUpdating>,
    account_fetching_repo: Box<&dyn AccountFetching>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<(), MappedErrors> {
    let user = fetch_second_factor_holder(&email, user_fetching_repo).await?;

    refuse_required_totp(&user, totp_policy, account_fetching_repo).await?;
    refuse_invalid_totp_code(
        &user,
        &token,
        &life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?;
    clear_totp(&user, user_updating_repo).await?;

    notify_totp_change(
        "email/mfa-disable",
        user.email.clone(),
        life_cycle_settings,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
}

async fn refuse_required_totp(
    user: &User,
    totp_policy: &TotpPolicyConfig,
    account_fetching_repo: Box<&dyn AccountFetching>,
) -> Result<(), MappedErrors> {
    if !is_account_covered_by_totp_policy(
        user,
        totp_policy,
        account_fetching_repo,
    )
    .await?
    {
        return Ok(());
    }

    use_case_err(format!(
        "TOTP is required for this account: {}",
        user.email.email()
    ))
    .with_code(NativeErrorCodes::MYC00044)
    .with_exp_true()
    .as_error()
}

async fn clear_totp(
    user: &User,
    user_updating_repo: Box<&dyn UserUpdating>,
) -> Result<(), MappedErrors> {
    let user_id = user.id.ok_or_else(|| {
        use_case_err(format!("User has no id: {}", user.email.email()))
    })?;

    user_updating_repo
        .update_mfa(
            user_id,
            MultiFactorAuthentication {
                totp: Totp::Disabled,
            },
        )
        .await?;

    Ok(())
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::{account::Account, account_type::AccountType},
            entities::{
                MockAccountFetching, MockEncryptionKeyFetching,
                MockLocalMessageWrite, MockTenantFetching, MockUserFetching,
                MockUserUpdating,
            },
            utils::{build_aad, AAD_FIELD_TOTP_SECRET},
        },
        models::{
            HmacSecretEntry, HmacSecretSet, TotpRequiredAccountType,
            TotpRequiredAccountTypes,
        },
        use_cases::shared::totp::build_totp_generator,
    };

    use chrono::Local;
    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::{
        dtos::Parent,
        entities::{
            CreateResponseKind, FetchResponseKind, UpdatingResponseKind,
        },
    };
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

    fn user_with_verified_totp() -> User {
        let mut user = User::new(
            Some(Uuid::new_v4()),
            "user-01".to_string(),
            email(),
            None,
            None,
            true,
            Local::now(),
            None,
            Some(Parent::Id(Uuid::new_v4())),
            None,
        )
        .with_principal(true);
        let totp = Totp::Enabled {
            verified: true,
            issuer: "Mycelium".to_string(),
            secret: Some(SECRET.to_string()),
            last_verified_step: None,
        }
        .encrypt_me(&DEK, &build_aad(None, AAD_FIELD_TOTP_SECRET))
        .unwrap();
        user.with_mfa(MultiFactorAuthentication { totp })
    }

    fn manager_policy() -> TotpPolicyConfig {
        TotpPolicyConfig {
            required_for: TotpRequiredAccountTypes(vec![
                TotpRequiredAccountType::Manager,
            ]),
        }
    }

    fn user_repo() -> MockUserFetching {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_user_by_email().returning(|_| {
            Ok(FetchResponseKind::Found(user_with_verified_totp()))
        });
        repo
    }

    fn account_repo(account_type: AccountType) -> MockAccountFetching {
        let mut repo = MockAccountFetching::new();
        repo.expect_get().returning(move |_, _| {
            Ok(FetchResponseKind::Found(Account::new(
                "account-01".to_string(),
                user_with_verified_totp(),
                account_type.clone(),
                None,
            )))
        });
        repo
    }

    fn dek_repo() -> MockEncryptionKeyFetching {
        let mut repo = MockEncryptionKeyFetching::new();
        repo.expect_get_or_provision_dek().returning(|_, _| Ok(DEK));
        repo
    }

    fn message_repo() -> MockLocalMessageWrite {
        let mut repo = MockLocalMessageWrite::new();
        repo.expect_send()
            .returning(|_| Ok(CreateResponseKind::Created(None)));
        repo
    }

    fn current_code() -> String {
        build_totp_generator(SECRET, &email())
            .unwrap()
            .generate_current()
            .unwrap()
    }

    #[tokio::test]
    async fn totp_disable_covered_account_is_refused() {
        let mut updating = MockUserUpdating::new();
        updating.expect_update_mfa().times(0);

        let result = totp_disable(
            email(),
            current_code(),
            life_cycle(),
            &manager_policy(),
            Box::new(&user_repo()),
            Box::new(&updating),
            Box::new(&account_repo(AccountType::Staff)),
            Box::new(&MockLocalMessageWrite::new()),
            Box::new(&MockTenantFetching::new()),
            Box::new(&dek_repo()),
        )
        .await;

        assert!(result.unwrap_err().has_str_code("MYC00044"));
    }

    #[tokio::test]
    async fn totp_disable_uncovered_account_disables_totp(
    ) -> Result<(), MappedErrors> {
        let mut updating = MockUserUpdating::new();
        updating
            .expect_update_mfa()
            .times(1)
            .withf(|_, mfa| mfa.totp == Totp::Disabled)
            .returning(|_, _| Ok(UpdatingResponseKind::Updated(true)));

        totp_disable(
            email(),
            current_code(),
            life_cycle(),
            &manager_policy(),
            Box::new(&user_repo()),
            Box::new(&updating),
            Box::new(&account_repo(AccountType::User)),
            Box::new(&message_repo()),
            Box::new(&MockTenantFetching::new()),
            Box::new(&dek_repo()),
        )
        .await
    }

    #[tokio::test]
    async fn totp_disable_from_a_secondary_address_disables_the_principal(
    ) -> Result<(), MappedErrors> {
        let principal = user_with_verified_totp();
        let principal_id = principal.id;
        let account = principal.account.clone();
        let mut secondary = User::new(
            Some(Uuid::new_v4()),
            "user-02".to_string(),
            Email::from_string("user-02@example.com".to_string()).unwrap(),
            None,
            None,
            true,
            Local::now(),
            None,
            account,
            None,
        );
        secondary.with_principal(false);

        let mut users = MockUserFetching::new();
        users
            .expect_get_not_redacted_user_by_email()
            .returning(move |_| {
                Ok(FetchResponseKind::Found(secondary.clone()))
            });
        users
            .expect_get_not_redacted_principal_of_account()
            .times(1)
            .returning(move |_| {
                Ok(FetchResponseKind::Found(principal.clone()))
            });

        let mut updating = MockUserUpdating::new();
        updating
            .expect_update_mfa()
            .times(1)
            .withf(move |id, mfa| {
                Some(*id) == principal_id && mfa.totp == Totp::Disabled
            })
            .returning(|_, _| Ok(UpdatingResponseKind::Updated(true)));

        let mut messages = MockLocalMessageWrite::new();
        messages
            .expect_send()
            .times(1)
            .withf(|event| event.message.to.email() == "user-01@example.com")
            .returning(|_| Ok(CreateResponseKind::Created(None)));

        totp_disable(
            Email::from_string("user-02@example.com".to_string())?,
            current_code(),
            life_cycle(),
            &manager_policy(),
            Box::new(&users),
            Box::new(&updating),
            Box::new(&account_repo(AccountType::User)),
            Box::new(&messages),
            Box::new(&MockTenantFetching::new()),
            Box::new(&dek_repo()),
        )
        .await
    }
}
