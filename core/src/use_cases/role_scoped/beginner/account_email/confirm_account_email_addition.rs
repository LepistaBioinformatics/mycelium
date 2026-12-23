use super::{
    fetch_account_users::fetch_account_users,
    notify_account_principal::notify_account_principal,
    request_account_email_addition::MAX_ACCOUNT_EMAILS,
};
use crate::{
    domain::{
        dtos::{
            email::Email,
            native_error_codes::NativeErrorCodes,
            profile::Profile,
            resource_audit_log::{
                ResourceAuditEventKind, ResourceAuditResourceType,
            },
            secondary_user_attachment::SecondaryUserAttachment,
            user::User,
            written_by::WrittenBy,
        },
        entities::{
            LocalMessageWrite, ResourceAuditLogRegistration, TenantFetching,
            TokenInvalidation, UserFetching, UserRegistration,
        },
    },
    models::AccountLifeCycle,
    use_cases::shared::audit::emit_resource_audit_event,
};

use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

/// Add an address to the caller's account with the code emailed to it.
///
/// The code must have been issued for the caller's account and this address.
/// The address becomes an active, non-principal user of the account; a user
/// of the address that had no account is absorbed. A wrong, expired or
/// exhausted code and an address taken by another account are both refused
/// as MYC00055. The principal address gets a notice.
#[tracing::instrument(name = "confirm_account_email_addition", skip_all)]
pub async fn confirm_account_email_addition(
    profile: Profile,
    email: Email,
    code: String,
    life_cycle_settings: AccountLifeCycle,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_registration_repo: Box<&dyn UserRegistration>,
    token_invalidation_repo: Box<&dyn TokenInvalidation>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
    audit_repo: Box<&dyn ResourceAuditLogRegistration>,
) -> Result<User, MappedErrors> {
    let email = Email::from_string(email.email())?;
    let users =
        fetch_account_users(profile.acc_id, *user_fetching_repo).await?;

    consume_code(profile.acc_id, &email, &code, *token_invalidation_repo)
        .await?;

    check_account_is_not_full(&users)?;

    let user =
        attach_address(profile.acc_id, email, *user_registration_repo).await?;

    notify_account_principal(
        &users,
        "email/account-email-added",
        vec![("added_email", user.email.email())],
        life_cycle_settings,
        *message_sending_repo,
        *tenant_fetching_repo,
    )
    .await;

    emit_addition_event(&profile, &user, audit_repo).await;

    Ok(user)
}

fn invalid_code_error() -> MappedErrors {
    use_case_err("Invalid account email code")
        .with_code(NativeErrorCodes::MYC00055)
        .with_exp_true()
}

async fn consume_code(
    account_id: Uuid,
    email: &Email,
    code: &str,
    token_invalidation_repo: &dyn TokenInvalidation,
) -> Result<(), MappedErrors> {
    if let FetchResponseKind::NotFound(_) = token_invalidation_repo
        .get_and_invalidate_account_email_code(account_id, email, code)
        .await?
    {
        return Err(invalid_code_error());
    }

    Ok(())
}

/// Another code confirmed meanwhile may have filled the account
fn check_account_is_not_full(users: &[User]) -> Result<(), MappedErrors> {
    if users.len() < MAX_ACCOUNT_EMAILS {
        return Ok(());
    }

    use_case_err(format!(
        "An account holds at most {MAX_ACCOUNT_EMAILS} addresses"
    ))
    .with_code(NativeErrorCodes::MYC00054)
    .with_exp_true()
    .as_error()
}

async fn attach_address(
    account_id: Uuid,
    email: Email,
    user_registration_repo: &dyn UserRegistration,
) -> Result<User, MappedErrors> {
    match user_registration_repo
        .attach_secondary_user(account_id, email)
        .await?
    {
        SecondaryUserAttachment::Attached(user) => Ok(user),
        SecondaryUserAttachment::AddressTaken => Err(invalid_code_error()),
    }
}

async fn emit_addition_event(
    profile: &Profile,
    user: &User,
    audit_repo: Box<&dyn ResourceAuditLogRegistration>,
) {
    let Some(user_id) = user.id else {
        tracing::warn!("The added user has no id; audit event skipped");
        return;
    };

    emit_resource_audit_event(
        audit_repo,
        ResourceAuditResourceType::User,
        user_id,
        None,
        ResourceAuditEventKind::Created,
        WrittenBy::new_from_account(profile.acc_id),
        serde_json::json!({ "action": "add_account_email" }),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::super::account_email_test_doubles::*;
    use super::*;
    use crate::domain::entities::{
        MockResourceAuditLogRegistration, MockTokenInvalidation,
        MockUserFetching, MockUserRegistration,
    };

    fn user_fetching(users: Vec<User>) -> MockUserFetching {
        let mut user_fetching = MockUserFetching::new();
        user_fetching
            .expect_list_account_users()
            .returning(move |_| Ok(users.clone()));

        user_fetching
    }

    fn token_repo(accepted: bool) -> MockTokenInvalidation {
        let mut token_repo = MockTokenInvalidation::new();
        token_repo
            .expect_get_and_invalidate_account_email_code()
            .withf(|_, email, code| {
                email.username == "user-03"
                    && email.domain == "example.com"
                    && code == "1"
            })
            .times(1)
            .returning(move |_, _, _| match accepted {
                true => Ok(FetchResponseKind::Found(())),
                false => Ok(FetchResponseKind::NotFound(None)),
            });

        token_repo
    }

    fn registration_repo(
        attachment: Option<SecondaryUserAttachment>,
    ) -> MockUserRegistration {
        let mut registration_repo = MockUserRegistration::new();
        let expectation = registration_repo.expect_attach_secondary_user();

        let Some(attachment) = attachment else {
            expectation.never();
            return registration_repo;
        };

        expectation
            .times(1)
            .returning(move |_, _| Ok(attachment.clone()));

        registration_repo
    }

    fn audit_repo(times: usize) -> MockResourceAuditLogRegistration {
        let mut audit_repo = MockResourceAuditLogRegistration::new();
        audit_repo
            .expect_create()
            .withf(|event| {
                event.resource_type == ResourceAuditResourceType::User
                    && event.event == ResourceAuditEventKind::Created
            })
            .times(times)
            .returning(|_| Ok(()));

        audit_repo
    }

    async fn confirm(
        accepted: bool,
        attachment: Option<SecondaryUserAttachment>,
        audits: usize,
    ) -> (Result<User, MappedErrors>, usize) {
        let (profile, users) = account_with_two_users();
        let (message_repo, sent) = recording_message_repo();

        let result = confirm_account_email_addition(
            profile,
            email("User-03@Example.COM"),
            "1".to_string(),
            life_cycle(),
            Box::new(&user_fetching(users)),
            Box::new(&registration_repo(attachment)),
            Box::new(&token_repo(accepted)),
            Box::new(&message_repo),
            Box::new(&tenant_repo()),
            Box::new(&audit_repo(audits)),
        )
        .await;

        let sent = sent.lock().unwrap();
        assert!(sent.iter().all(|event| {
            event.message.to.email() == PRINCIPAL_EMAIL
                && event.message.body.contains(NEW_EMAIL)
        }));

        (result, sent.len())
    }

    #[tokio::test]
    async fn accepted_code_attaches_notifies_and_audits(
    ) -> Result<(), MappedErrors> {
        let added = account_user(NEW_EMAIL, false, Uuid::new_v4());
        let attachment = SecondaryUserAttachment::Attached(added.clone());

        let (result, sent) = confirm(true, Some(attachment), 1).await;

        assert_eq!(result?.id, added.id);
        assert_eq!(sent, 1);

        Ok(())
    }

    #[tokio::test]
    async fn rejected_code_is_myc00055_and_attaches_nothing() {
        let (result, sent) = confirm(false, None, 0).await;

        let Err(err) = result else {
            panic!("expected the code to be rejected");
        };

        assert!(err.has_str_code("MYC00055"));
        assert_eq!(sent, 0);
    }

    #[tokio::test]
    async fn taken_address_is_myc00055() {
        let attachment = SecondaryUserAttachment::AddressTaken;

        let (result, sent) = confirm(true, Some(attachment), 0).await;

        let Err(err) = result else {
            panic!("expected the address to be refused");
        };

        assert!(err.has_str_code("MYC00055"));
        assert_eq!(sent, 0);
    }
}
