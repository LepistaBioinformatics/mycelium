use super::resolve::resolve_account_by_telegram_id;
use crate::{
    domain::{
        dtos::{
            account::Account, native_error_codes::NativeErrorCodes,
            telegram::TelegramUser, telegram_login::TelegramLogin,
            token::UserAccountScope,
        },
        entities::AccountFetching,
    },
    models::{AccountLifeCycle, TotpPolicyConfig},
};

use chrono::{Duration, Local};
use mycelium_base::utils::errors::{use_case_err, MappedErrors};
use uuid::Uuid;

/// Authenticate via a verified Telegram identity and issue a connection string.
///
/// Cryptographic verification (HMAC) happens in the port handler before this
/// use-case is called — it receives an already-verified `TelegramUser`.
///
/// Returns a `UserAccountScope` connection string that the caller uses for
/// subsequent Mycelium MCP or REST API calls (Mode A authentication), with
/// the linked account, for recording the login.
///
/// Refused with `MYC00044` when the linked account type is covered by
/// `[auth.totp] requiredFor`: Telegram login has no TOTP step, so a linked
/// Staff/Manager account would bypass the second factor.
#[tracing::instrument(
    name = "login_via_telegram",
    skip(account_fetching, config, totp_policy)
)]
pub async fn login_via_telegram(
    tenant_id: Uuid,
    telegram_user: TelegramUser,
    account_fetching: Box<&dyn AccountFetching>,
    config: AccountLifeCycle,
    totp_policy: &TotpPolicyConfig,
) -> Result<TelegramLogin, MappedErrors> {
    let account =
        resolve_account_by_telegram_id(telegram_user.id, account_fetching)
            .await
            .map_err(|e| {
                use_case_err(format!("telegram_id_not_linked: {e}"))
                    .with_exp_true()
            })?;

    refuse_totp_covered_account(&account, totp_policy)?;

    let account_id = account.id.ok_or_else(|| {
        use_case_err("Account has no id — data integrity error")
    })?;

    let ttl_secs = config.token_expiration.async_get_or_error().await?;
    let expires_at = Local::now() + Duration::seconds(ttl_secs);

    let connection_string = UserAccountScope::new(
        account_id,
        expires_at,
        None,
        Some(tenant_id),
        None,
        config,
    )
    .await?;

    Ok(TelegramLogin {
        connection_string,
        expires_at,
        account_id,
    })
}

fn refuse_totp_covered_account(
    account: &Account,
    totp_policy: &TotpPolicyConfig,
) -> Result<(), MappedErrors> {
    if !totp_policy.covers(&account.account_type) {
        return Ok(());
    }

    use_case_err(
        "TOTP is required for this account; Telegram login is not available",
    )
    .with_code(NativeErrorCodes::MYC00044)
    .with_exp_true()
    .as_error()
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::{
                account_type::AccountType, email::Email,
                telegram::TelegramUserId, user::User,
            },
            entities::MockAccountFetching,
        },
        models::{
            HmacSecretEntry, HmacSecretSet, TotpRequiredAccountType,
            TotpRequiredAccountTypes,
        },
    };

    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::entities::FetchResponseKind;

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

    fn manager_policy() -> TotpPolicyConfig {
        TotpPolicyConfig {
            required_for: TotpRequiredAccountTypes(vec![
                TotpRequiredAccountType::Manager,
            ]),
        }
    }

    fn linked_account(account_type: AccountType) -> MockAccountFetching {
        let owner = User::new(
            Some(Uuid::new_v4()),
            "user-01".to_string(),
            Email::from_string("user-01@example.com".to_string()).unwrap(),
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            None,
        );
        let mut account =
            Account::new("account-01".to_string(), owner, account_type, None);
        account.id = Some(Uuid::new_v4());

        let mut repo = MockAccountFetching::new();
        repo.expect_get_by_telegram_id()
            .times(1)
            .returning(move |_| Ok(FetchResponseKind::Found(account.clone())));
        repo
    }

    async fn login(
        account_type: AccountType,
    ) -> Result<TelegramLogin, MappedErrors> {
        login_via_telegram(
            Uuid::new_v4(),
            TelegramUser {
                id: TelegramUserId(42),
                username: None,
            },
            Box::new(&linked_account(account_type)),
            life_cycle(),
            &manager_policy(),
        )
        .await
    }

    #[tokio::test]
    async fn staff_account_with_manager_policy_is_refused() {
        let result = login(AccountType::Staff).await;

        assert!(result.unwrap_err().has_str_code("MYC00044"));
    }

    #[tokio::test]
    async fn manager_account_with_manager_policy_is_refused() {
        let result = login(AccountType::Manager).await;

        assert!(result.unwrap_err().has_str_code("MYC00044"));
    }

    #[tokio::test]
    async fn uncovered_account_gets_connection_string(
    ) -> Result<(), MappedErrors> {
        let login = login(AccountType::User).await?;

        assert!(!login.connection_string.to_string().is_empty());
        assert!(login.expires_at > Local::now());
        Ok(())
    }
}
