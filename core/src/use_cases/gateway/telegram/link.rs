use crate::domain::{
    dtos::{
        account::AccountMetaKey, native_error_codes::NativeErrorCodes,
        telegram::TelegramUser,
    },
    entities::{AccountFetching, AccountUpdating},
};

use mycelium_base::{
    entities::{FetchResponseKind, UpdatingResponseKind},
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

/// Link a verified Telegram identity to a personal Mycelium account.
///
/// Cryptographic verification (HMAC) is performed by the port handler before
/// calling this use-case — it receives an already-verified `TelegramUser`.
///
/// Steps:
/// 1. Fetch the personal account — 404 if not found.
/// 2. Check account already linked → `MYC00050` (already_linked).
/// 3. Check telegram_id linked to any other account globally → `MYC00050`
///    (telegram_id_already_used).
/// 4. Write telegram_user to account.meta.
#[tracing::instrument(
    name = "link_telegram_identity",
    skip(account_fetching, account_updating)
)]
pub async fn link_telegram_identity(
    account_id: Uuid,
    telegram_user: TelegramUser,
    account_fetching: Box<&dyn AccountFetching>,
    account_updating: Box<&dyn AccountUpdating>,
) -> Result<(), MappedErrors> {
    let account = account_fetching
        .get(
            account_id,
            crate::domain::dtos::related_accounts::RelatedAccounts::AllowedAccounts(
                vec![account_id],
            ),
        )
        .await?;

    let account = match account {
        FetchResponseKind::Found(a) => a,
        FetchResponseKind::NotFound(_) => {
            return use_case_err("account_not_found").with_exp_true().as_error()
        }
    };

    if account
        .meta
        .as_ref()
        .map(|m| m.contains_key(&AccountMetaKey::TelegramUser))
        .unwrap_or(false)
    {
        return use_case_err("already_linked")
            .with_code(NativeErrorCodes::MYC00050)
            .with_exp_true()
            .as_error();
    }

    match account_fetching
        .get_by_telegram_id(telegram_user.id.clone())
        .await?
    {
        FetchResponseKind::Found(_) => {
            return use_case_err("telegram_id_already_used")
                .with_code(NativeErrorCodes::MYC00050)
                .with_exp_true()
                .as_error()
        }
        FetchResponseKind::NotFound(_) => {}
    }

    let meta_value = serde_json::to_string(&TelegramUser {
        id: telegram_user.id,
        username: telegram_user.username,
    })
    .map_err(|e| {
        use_case_err(format!("Failed to serialize telegram user: {e}"))
    })?;

    match account_updating
        .update_account_meta(
            account_id,
            AccountMetaKey::TelegramUser,
            meta_value,
        )
        .await?
    {
        UpdatingResponseKind::Updated(_) => Ok(()),
        UpdatingResponseKind::NotUpdated(_, msg) => {
            use_case_err(format!("Failed to link telegram identity: {msg}"))
                .as_error()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::{
            account::{Account, AccountMeta},
            account_type::AccountType,
            email::Email,
            telegram::TelegramUserId,
            user::User,
        },
        entities::MockAccountFetching,
    };
    use async_trait::async_trait;
    use chrono::Local;
    use std::collections::HashMap;

    mockall::mock! {
        Updating {}

        #[async_trait]
        impl AccountUpdating for Updating {
            async fn update(
                &self,
                account: Account,
            ) -> Result<UpdatingResponseKind<Account>, MappedErrors>;

            async fn update_own_account_name(
                &self,
                account_id: Uuid,
                name: String,
            ) -> Result<UpdatingResponseKind<Account>, MappedErrors>;

            async fn update_account_type(
                &self,
                account_id: Uuid,
                account_type: AccountType,
            ) -> Result<UpdatingResponseKind<Account>, MappedErrors>;

            async fn update_account_meta(
                &self,
                account_id: Uuid,
                key: AccountMetaKey,
                value: String,
            ) -> Result<UpdatingResponseKind<AccountMeta>, MappedErrors>;
        }
    }

    fn account(linked: bool) -> Account {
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
        let mut account = Account::new(
            "account-01".to_string(),
            owner,
            AccountType::User,
            None,
        );
        account.id = Some(Uuid::new_v4());

        if linked {
            account.meta = Some(HashMap::from([(
                AccountMetaKey::TelegramUser,
                "{}".to_string(),
            )]));
        }

        account
    }

    fn telegram_user() -> TelegramUser {
        TelegramUser {
            id: TelegramUserId(98765432),
            username: None,
        }
    }

    async fn link(fetching: MockAccountFetching) -> Result<(), MappedErrors> {
        let mut updating = MockUpdating::new();
        updating.expect_update_account_meta().never();

        link_telegram_identity(
            Uuid::new_v4(),
            telegram_user(),
            Box::new(&fetching),
            Box::new(&updating),
        )
        .await
    }

    #[tokio::test]
    async fn an_account_already_linked_is_refused_with_myc00050() {
        let mut fetching = MockAccountFetching::new();
        fetching
            .expect_get()
            .returning(|_, _| Ok(FetchResponseKind::Found(account(true))));

        let error = link(fetching).await.unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00050.as_str()));
    }

    #[tokio::test]
    async fn a_telegram_id_linked_elsewhere_is_refused_with_myc00050() {
        let mut fetching = MockAccountFetching::new();
        fetching
            .expect_get()
            .returning(|_, _| Ok(FetchResponseKind::Found(account(false))));
        fetching
            .expect_get_by_telegram_id()
            .returning(|_| Ok(FetchResponseKind::Found(account(true))));

        let error = link(fetching).await.unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00050.as_str()));
    }
}
