use crate::domain::{
    dtos::{account::AccountMetaKey, native_error_codes::NativeErrorCodes},
    entities::{AccountDeletion, AccountFetching},
};

use mycelium_base::{
    entities::{DeletionResponseKind, FetchResponseKind},
    utils::errors::{fetching_err, use_case_err, MappedErrors},
};
use uuid::Uuid;

/// Remove a Telegram identity link from a Mycelium account.
#[tracing::instrument(
    name = "unlink_telegram_identity",
    skip(account_fetching, account_deletion)
)]
pub async fn unlink_telegram_identity(
    account_id: Uuid,
    account_fetching: Box<&dyn AccountFetching>,
    account_deletion: Box<&dyn AccountDeletion>,
) -> Result<(), MappedErrors> {
    let account = match account_fetching
        .get(
            account_id,
            crate::domain::dtos::related_accounts::RelatedAccounts::AllowedAccounts(
                vec![account_id],
            ),
        )
        .await?
    {
        FetchResponseKind::Found(a) => a,
        FetchResponseKind::NotFound(_) => {
            return fetching_err("account_not_found")
                .with_exp_true()
                .as_error()
        }
    };

    let has_link = account
        .meta
        .as_ref()
        .map(|m| m.contains_key(&AccountMetaKey::TelegramUser))
        .unwrap_or(false);

    if !has_link {
        return fetching_err("telegram_not_linked")
            .with_code(NativeErrorCodes::MYC00051)
            .with_exp_true()
            .as_error();
    }

    match account_deletion
        .delete_account_meta(account_id, AccountMetaKey::TelegramUser)
        .await?
    {
        DeletionResponseKind::Deleted => Ok(()),
        DeletionResponseKind::NotDeleted(_, msg) => {
            use_case_err(format!("Failed to unlink telegram identity: {msg}"))
                .as_error()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::{
            account::Account, account_type::AccountType, email::Email,
            related_accounts::RelatedAccounts, user::User,
        },
        entities::MockAccountFetching,
    };
    use async_trait::async_trait;
    use chrono::Local;

    mockall::mock! {
        Deletion {}

        #[async_trait]
        impl AccountDeletion for Deletion {
            async fn hard_delete_account(
                &self,
                account_id: Uuid,
                account_type: AccountType,
                related_accounts: RelatedAccounts,
            ) -> Result<DeletionResponseKind<Uuid>, MappedErrors>;

            async fn soft_delete_account(
                &self,
                account_id: Uuid,
                account_type: AccountType,
                related_accounts: RelatedAccounts,
            ) -> Result<DeletionResponseKind<Uuid>, MappedErrors>;

            async fn delete_account_meta(
                &self,
                account_id: Uuid,
                key: AccountMetaKey,
            ) -> Result<DeletionResponseKind<Uuid>, MappedErrors>;
        }
    }

    fn unlinked_account() -> Account {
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

        Account::new("account-01".to_string(), owner, AccountType::User, None)
    }

    #[tokio::test]
    async fn an_account_without_telegram_is_refused_with_myc00051() {
        let mut fetching = MockAccountFetching::new();
        fetching
            .expect_get()
            .returning(|_, _| Ok(FetchResponseKind::Found(unlinked_account())));
        let mut deletion = MockDeletion::new();
        deletion.expect_delete_account_meta().never();

        let error = unlink_telegram_identity(
            Uuid::new_v4(),
            Box::new(&fetching),
            Box::new(&deletion),
        )
        .await
        .unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00051.as_str()));
    }
}
