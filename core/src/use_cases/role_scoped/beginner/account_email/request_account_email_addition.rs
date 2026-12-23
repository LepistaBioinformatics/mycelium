use super::fetch_account_users::fetch_account_users;
use crate::{
    domain::{
        dtos::{
            email::Email,
            native_error_codes::NativeErrorCodes,
            profile::Profile,
            token::{AccountEmailCodeIssuance, EmailOwnershipTokenMeta},
            user::User,
        },
        entities::{
            LocalMessageWrite, TenantFetching, TokenRegistration, UserFetching,
        },
    },
    models::AccountLifeCycle,
    use_cases::support::dispatch_notification,
};

use chrono::{Duration, Local};
use mycelium_base::{
    dtos::Parent,
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

/// Addresses one account may hold, the principal included.
pub const MAX_ACCOUNT_EMAILS: usize = 10;

/// Email a code proving ownership of an address the caller wants to add to
/// their account.
///
/// The code is bound to the caller's account and the address, lives as long
/// as the staff bootstrap code (`token_expiration`) and is only accepted by
/// `confirm_account_email_addition`.
///
/// An address of another account is answered exactly like a free one, so the
/// caller cannot learn that it is registered: the code is stored (the same
/// throttle applies) but not sent, and the confirmation fails as an invalid
/// code.
#[tracing::instrument(name = "request_account_email_addition", skip_all)]
pub async fn request_account_email_addition(
    profile: Profile,
    email: Email,
    life_cycle_settings: AccountLifeCycle,
    user_fetching_repo: Box<&dyn UserFetching>,
    token_registration_repo: Box<&dyn TokenRegistration>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
) -> Result<(), MappedErrors> {
    let email = Email::from_string(email.email())?;
    let users =
        fetch_account_users(profile.acc_id, *user_fetching_repo).await?;
    check_address_can_be_added(&users, &email)?;

    let lifetime = life_cycle_settings
        .token_expiration
        .async_get_or_error()
        .await?;
    let meta = EmailOwnershipTokenMeta::new_for_account(
        email.to_owned(),
        profile.acc_id,
    );

    issue_code(&meta, lifetime, *token_registration_repo).await?;

    if belongs_to_another_account(&email, profile.acc_id, *user_fetching_repo)
        .await?
    {
        return Ok(());
    }

    let parameters = code_parameters(&meta, lifetime, &users);

    send_code(
        parameters,
        life_cycle_settings,
        email,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
}

/// Refuses an address already on the account (MYC00053) and a full account
/// (MYC00054)
fn check_address_can_be_added(
    users: &[User],
    email: &Email,
) -> Result<(), MappedErrors> {
    if users.iter().any(|user| user.email.email() == email.email()) {
        return use_case_err("The address is already on this account")
            .with_code(NativeErrorCodes::MYC00053)
            .with_exp_true()
            .as_error();
    }

    if users.len() >= MAX_ACCOUNT_EMAILS {
        return use_case_err(format!(
            "An account holds at most {MAX_ACCOUNT_EMAILS} addresses"
        ))
        .with_code(NativeErrorCodes::MYC00054)
        .with_exp_true()
        .as_error();
    }

    Ok(())
}

/// Stores the code, or refuses with MYC00059 when too many were requested
async fn issue_code(
    meta: &EmailOwnershipTokenMeta,
    lifetime: i64,
    token_registration_repo: &dyn TokenRegistration,
) -> Result<(), MappedErrors> {
    let expiration = Local::now() + Duration::seconds(lifetime);

    if let AccountEmailCodeIssuance::Throttled = token_registration_repo
        .create_account_email_code(meta.to_owned(), expiration)
        .await?
    {
        return use_case_err("Too many address verification codes requested")
            .with_code(NativeErrorCodes::MYC00059)
            .with_exp_true()
            .as_error();
    }

    Ok(())
}

async fn belongs_to_another_account(
    email: &Email,
    account_id: Uuid,
    user_fetching_repo: &dyn UserFetching,
) -> Result<bool, MappedErrors> {
    let FetchResponseKind::Found(user) = user_fetching_repo
        .get_user_by_email(email.to_owned())
        .await?
    else {
        return Ok(false);
    };

    Ok(match user.account {
        Some(Parent::Id(id)) => id != account_id,
        Some(Parent::Record(account)) => account.id != Some(account_id),
        None => false,
    })
}

/// The code, its lifetime in minutes and the principal address, so the
/// recipient sees which account asked
fn code_parameters(
    meta: &EmailOwnershipTokenMeta,
    lifetime: i64,
    users: &[User],
) -> Vec<(&'static str, String)> {
    let requested_by = users
        .iter()
        .find(|user| user.is_principal())
        .map(|user| user.email.email())
        .unwrap_or_default();

    vec![
        ("code", meta.code.to_owned()),
        ("lifetime_minutes", ((lifetime + 59) / 60).to_string()),
        ("requested_by", requested_by),
    ]
}

async fn send_code(
    parameters: Vec<(&'static str, String)>,
    life_cycle_settings: AccountLifeCycle,
    email: Email,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
) -> Result<(), MappedErrors> {
    if let Err(err) = dispatch_notification(
        parameters,
        "email/account-email-code",
        life_cycle_settings,
        email,
        None,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
    {
        return use_case_err(format!("Unable to send the account code: {err}"))
            .with_code(NativeErrorCodes::MYC00010)
            .as_error();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::account_email_test_doubles::*;
    use super::*;
    use crate::domain::entities::{MockTokenRegistration, MockUserFetching};

    use std::sync::{Arc, Mutex};

    fn user_fetching(
        users: Vec<User>,
        owner_of_new_email: Option<User>,
    ) -> MockUserFetching {
        let mut user_fetching = MockUserFetching::new();
        user_fetching
            .expect_list_account_users()
            .returning(move |_| Ok(users.clone()));
        user_fetching
            .expect_get_user_by_email()
            .returning(move |_| {
                Ok(match owner_of_new_email.clone() {
                    Some(user) => FetchResponseKind::Found(user),
                    None => FetchResponseKind::NotFound(None),
                })
            });

        user_fetching
    }

    fn token_repo(
        issuance: AccountEmailCodeIssuance,
        stored: Arc<Mutex<Vec<EmailOwnershipTokenMeta>>>,
    ) -> MockTokenRegistration {
        let mut token_repo = MockTokenRegistration::new();
        token_repo.expect_create_account_email_code().returning(
            move |meta, _| {
                stored.lock().unwrap().push(meta);
                Ok(issuance)
            },
        );

        token_repo
    }

    async fn request(
        profile: Profile,
        user_fetching: &MockUserFetching,
        token_repo: &MockTokenRegistration,
        message_repo: &dyn LocalMessageWrite,
    ) -> Result<(), MappedErrors> {
        request_account_email_addition(
            profile,
            email(NEW_EMAIL),
            life_cycle(),
            Box::new(user_fetching),
            Box::new(token_repo),
            Box::new(message_repo),
            Box::new(&tenant_repo()),
        )
        .await
    }

    #[tokio::test]
    async fn free_address_gets_a_code_bound_to_the_account(
    ) -> Result<(), MappedErrors> {
        let (profile, users) = account_with_two_users();
        let account_id = profile.acc_id;
        let stored = Arc::new(Mutex::new(Vec::new()));
        let token_repo =
            token_repo(AccountEmailCodeIssuance::Created, stored.clone());
        let (message_repo, sent) = recording_message_repo();

        request(
            profile,
            &user_fetching(users, None),
            &token_repo,
            &message_repo,
        )
        .await?;

        let stored = stored.lock().unwrap();
        let sent = sent.lock().unwrap();

        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].account_id, Some(account_id));
        assert_eq!(stored[0].email.email(), NEW_EMAIL);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].message.to.email(), NEW_EMAIL);
        assert!(sent[0].message.body.contains(&stored[0].code));
        assert!(sent[0].message.body.contains(PRINCIPAL_EMAIL));

        Ok(())
    }

    #[tokio::test]
    async fn address_is_stored_and_sent_in_lower_case(
    ) -> Result<(), MappedErrors> {
        let (profile, users) = account_with_two_users();
        let stored = Arc::new(Mutex::new(Vec::new()));
        let token_repo =
            token_repo(AccountEmailCodeIssuance::Created, stored.clone());
        let (message_repo, sent) = recording_message_repo();

        request_account_email_addition(
            profile,
            email("User-03@Example.COM"),
            life_cycle(),
            Box::new(&user_fetching(users, None)),
            Box::new(&token_repo),
            Box::new(&message_repo),
            Box::new(&tenant_repo()),
        )
        .await?;

        let stored = stored.lock().unwrap();

        assert_eq!(stored[0].email.username, "user-03");
        assert_eq!(stored[0].email.domain, "example.com");
        assert_eq!(sent.lock().unwrap().len(), 1);

        Ok(())
    }

    #[tokio::test]
    async fn address_of_another_account_answers_ok_and_sends_nothing(
    ) -> Result<(), MappedErrors> {
        let (profile, users) = account_with_two_users();
        let other = account_user(NEW_EMAIL, true, Uuid::new_v4());
        let stored = Arc::new(Mutex::new(Vec::new()));
        let token_repo =
            token_repo(AccountEmailCodeIssuance::Created, stored.clone());
        let (message_repo, sent) = recording_message_repo();

        request(
            profile,
            &user_fetching(users, Some(other)),
            &token_repo,
            &message_repo,
        )
        .await?;

        assert_eq!(stored.lock().unwrap().len(), 1);
        assert!(sent.lock().unwrap().is_empty());

        Ok(())
    }

    async fn refusal_code(
        users: Vec<User>,
        issuance: AccountEmailCodeIssuance,
    ) -> (String, usize) {
        let (profile, _) = account_with_two_users();
        let stored = Arc::new(Mutex::new(Vec::new()));
        let token_repo = token_repo(issuance, stored.clone());
        let (message_repo, sent) = recording_message_repo();

        let Err(err) = request(
            profile,
            &user_fetching(users, None),
            &token_repo,
            &message_repo,
        )
        .await
        else {
            panic!("expected the request to be refused");
        };

        assert!(sent.lock().unwrap().is_empty());

        let code = err.code().to_string();
        let stored = stored.lock().unwrap().len();

        (code, stored)
    }

    #[tokio::test]
    async fn address_already_on_the_account_is_myc00053() {
        let (profile, mut users) = account_with_two_users();
        users.push(account_user(NEW_EMAIL, false, profile.acc_id));

        let (code, stored) =
            refusal_code(users, AccountEmailCodeIssuance::Created).await;

        assert_eq!(code, "MYC00053");
        assert_eq!(stored, 0);
    }

    #[tokio::test]
    async fn full_account_is_myc00054() {
        let account_id = Uuid::new_v4();
        let users = (0..MAX_ACCOUNT_EMAILS)
            .map(|index| {
                let address = format!("user-{:02}@example.com", index + 10);
                account_user(&address, index == 0, account_id)
            })
            .collect();

        let (code, stored) =
            refusal_code(users, AccountEmailCodeIssuance::Created).await;

        assert_eq!(code, "MYC00054");
        assert_eq!(stored, 0);
    }

    #[tokio::test]
    async fn throttled_request_is_myc00059() {
        let (_, users) = account_with_two_users();

        let (code, stored) =
            refusal_code(users, AccountEmailCodeIssuance::Throttled).await;

        assert_eq!(code, "MYC00059");
        assert_eq!(stored, 1);
    }

    #[tokio::test]
    async fn caller_without_account_users_is_myc00009() {
        let (code, stored) =
            refusal_code(vec![], AccountEmailCodeIssuance::Created).await;

        assert_eq!(code, "MYC00009");
        assert_eq!(stored, 0);
    }
}
