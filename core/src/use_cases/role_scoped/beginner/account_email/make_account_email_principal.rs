use super::{
    fetch_account_users::fetch_account_users,
    find_account_user::find_account_user,
};
use crate::{
    domain::{
        dtos::{
            profile::Profile,
            resource_audit_log::{
                ResourceAuditEventKind, ResourceAuditResourceType,
            },
            written_by::WrittenBy,
        },
        entities::{ResourceAuditLogRegistration, UserFetching, UserUpdating},
    },
    use_cases::shared::audit::emit_resource_audit_event,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};
use uuid::Uuid;

/// Make another address of the caller's account its principal.
///
/// In one step the old principal becomes a secondary address and the
/// account's second factor, known devices and sign-in history move to the
/// new principal. Making the current principal principal again changes
/// nothing.
#[tracing::instrument(name = "make_account_email_principal", skip_all)]
pub async fn make_account_email_principal(
    profile: Profile,
    user_id: Uuid,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_updating_repo: Box<&dyn UserUpdating>,
    audit_repo: Box<&dyn ResourceAuditLogRegistration>,
) -> Result<(), MappedErrors> {
    let users =
        fetch_account_users(profile.acc_id, *user_fetching_repo).await?;
    let target = find_account_user(&users, user_id)?;

    if target.is_principal() {
        return Ok(());
    }

    if !user_updating_repo
        .transfer_principal(profile.acc_id, user_id)
        .await?
    {
        return use_case_err("The principal address could not be changed")
            .as_error();
    }

    emit_resource_audit_event(
        audit_repo,
        ResourceAuditResourceType::User,
        user_id,
        None,
        ResourceAuditEventKind::Updated,
        WrittenBy::new_from_account(profile.acc_id),
        serde_json::json!({ "action": "make_account_email_principal" }),
    )
    .await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::account_email_test_doubles::*;
    use super::*;
    use crate::domain::{
        dtos::user::User,
        entities::{
            MockResourceAuditLogRegistration, MockUserFetching,
            MockUserUpdating,
        },
    };

    async fn make_principal(
        users: Vec<User>,
        profile: Profile,
        user_id: Uuid,
        transfers: usize,
    ) -> Result<(), MappedErrors> {
        let mut user_fetching = MockUserFetching::new();
        user_fetching
            .expect_list_account_users()
            .returning(move |_| Ok(users.clone()));

        let account_id = profile.acc_id;
        let mut user_updating = MockUserUpdating::new();
        user_updating
            .expect_transfer_principal()
            .withf(move |account, user| {
                *account == account_id && *user == user_id
            })
            .times(transfers)
            .returning(|_, _| Ok(true));

        let mut audit_repo = MockResourceAuditLogRegistration::new();
        audit_repo
            .expect_create()
            .withf(move |event| {
                event.resource_id == user_id
                    && event.event == ResourceAuditEventKind::Updated
            })
            .times(transfers)
            .returning(|_| Ok(()));

        make_account_email_principal(
            profile,
            user_id,
            Box::new(&user_fetching),
            Box::new(&user_updating),
            Box::new(&audit_repo),
        )
        .await
    }

    #[tokio::test]
    async fn secondary_address_becomes_principal() -> Result<(), MappedErrors> {
        let (profile, users) = account_with_two_users();
        let secondary_id = users[1].id.unwrap();

        make_principal(users, profile, secondary_id, 1).await
    }

    #[tokio::test]
    async fn current_principal_changes_nothing() -> Result<(), MappedErrors> {
        let (profile, users) = account_with_two_users();
        let principal_id = users[0].id.unwrap();

        make_principal(users, profile, principal_id, 0).await
    }

    #[tokio::test]
    async fn user_of_another_account_is_myc00009() {
        let (profile, users) = account_with_two_users();

        let Err(err) = make_principal(users, profile, Uuid::new_v4(), 0).await
        else {
            panic!("expected the user to be refused");
        };

        assert!(err.has_str_code("MYC00009"));
    }
}
