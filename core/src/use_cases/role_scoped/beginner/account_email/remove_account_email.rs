use super::{
    fetch_account_users::fetch_account_users,
    find_account_user::find_account_user,
    notify_account_principal::notify_account_principal,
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
            user::User,
            written_by::WrittenBy,
        },
        entities::{
            LicensedResourcesFetching, LocalMessageWrite,
            ResourceAuditLogRegistration, TenantFetching, UserDeletion,
            UserFetching,
        },
    },
    models::AccountLifeCycle,
    use_cases::shared::audit::emit_resource_audit_event,
};

use mycelium_base::{
    entities::{DeletionResponseKind, FetchManyResponseKind},
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

/// Remove a secondary address from the caller's account.
///
/// Its user is deleted. Refused for the principal address (MYC00056), the
/// address the caller signed in with (`session_email`, MYC00057) and an
/// address that owns a tenant (MYC00058). A user of another account is
/// answered as not found (MYC00009). The principal address gets a notice.
#[tracing::instrument(name = "remove_account_email", skip_all)]
pub async fn remove_account_email(
    profile: Profile,
    session_email: Email,
    user_id: Uuid,
    life_cycle_settings: AccountLifeCycle,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_deletion_repo: Box<&dyn UserDeletion>,
    licensed_resources_fetching_repo: Box<&dyn LicensedResourcesFetching>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
    audit_repo: Box<&dyn ResourceAuditLogRegistration>,
) -> Result<(), MappedErrors> {
    let users =
        fetch_account_users(profile.acc_id, *user_fetching_repo).await?;
    let target = find_account_user(&users, user_id)?;

    check_address_can_be_removed(&target, &session_email)?;
    check_owns_no_tenant(&target, *licensed_resources_fetching_repo).await?;
    delete_user(user_id, *user_deletion_repo).await?;

    notify_account_principal(
        &users,
        "email/account-email-removed",
        vec![("removed_email", target.email.email())],
        life_cycle_settings,
        *message_sending_repo,
        *tenant_fetching_repo,
    )
    .await;

    emit_resource_audit_event(
        audit_repo,
        ResourceAuditResourceType::User,
        user_id,
        None,
        ResourceAuditEventKind::Deleted,
        WrittenBy::new_from_account(profile.acc_id),
        serde_json::json!({ "action": "remove_account_email" }),
    )
    .await;

    Ok(())
}

fn check_address_can_be_removed(
    target: &User,
    session_email: &Email,
) -> Result<(), MappedErrors> {
    if target.is_principal() {
        return use_case_err("The principal address cannot be removed")
            .with_code(NativeErrorCodes::MYC00056)
            .with_exp_true()
            .as_error();
    }

    if target.email.email() == session_email.email() {
        return use_case_err(
            "The address of the current session cannot be removed",
        )
        .with_code(NativeErrorCodes::MYC00057)
        .with_exp_true()
        .as_error();
    }

    Ok(())
}

async fn check_owns_no_tenant(
    target: &User,
    licensed_resources_fetching_repo: &dyn LicensedResourcesFetching,
) -> Result<(), MappedErrors> {
    let ownership = licensed_resources_fetching_repo
        .list_tenants_ownership(target.email.to_owned(), None)
        .await?;

    let owns_a_tenant = match ownership {
        FetchManyResponseKind::Found(records) => !records.is_empty(),
        FetchManyResponseKind::FoundPaginated { records, .. } => {
            !records.is_empty()
        }
        FetchManyResponseKind::NotFound => false,
    };

    if owns_a_tenant {
        return use_case_err("The address owns a tenant")
            .with_code(NativeErrorCodes::MYC00058)
            .with_exp_true()
            .as_error();
    }

    Ok(())
}

async fn delete_user(
    user_id: Uuid,
    user_deletion_repo: &dyn UserDeletion,
) -> Result<(), MappedErrors> {
    if let DeletionResponseKind::NotDeleted(_, message) =
        user_deletion_repo.delete(user_id).await?
    {
        return use_case_err(format!("The address was not removed: {message}"))
            .as_error();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::account_email_test_doubles::*;
    use super::*;
    use crate::domain::{
        dtos::profile::TenantOwnership,
        entities::{
            MockLicensedResourcesFetching, MockResourceAuditLogRegistration,
            MockUserDeletion, MockUserFetching,
        },
    };

    use chrono::Local;

    struct Removal {
        session_email: &'static str,
        owns_tenant: bool,
        deletes: usize,
    }

    fn ownership_repo(owns_tenant: bool) -> MockLicensedResourcesFetching {
        let mut ownership_repo = MockLicensedResourcesFetching::new();
        ownership_repo.expect_list_tenants_ownership().returning(
            move |_, _| {
                if !owns_tenant {
                    return Ok(FetchManyResponseKind::NotFound);
                }

                Ok(FetchManyResponseKind::Found(vec![TenantOwnership {
                    id: Uuid::new_v4(),
                    name: "tenant-01".to_string(),
                    since: Local::now(),
                }]))
            },
        );

        ownership_repo
    }

    fn deletion_repo(user_id: Uuid, deletes: usize) -> MockUserDeletion {
        let mut deletion_repo = MockUserDeletion::new();
        deletion_repo
            .expect_delete()
            .withf(move |id| *id == user_id)
            .times(deletes)
            .returning(|_| Ok(DeletionResponseKind::Deleted));

        deletion_repo
    }

    fn audit_repo(deletes: usize) -> MockResourceAuditLogRegistration {
        let mut audit_repo = MockResourceAuditLogRegistration::new();
        audit_repo
            .expect_create()
            .withf(|event| event.event == ResourceAuditEventKind::Deleted)
            .times(deletes)
            .returning(|_| Ok(()));

        audit_repo
    }

    /// Removes `user_id` from the two-user account; returns the outcome and
    /// the messages sent
    async fn remove(
        target: impl Fn(&[User]) -> Uuid,
        removal: Removal,
    ) -> (Result<(), MappedErrors>, Vec<String>) {
        let (profile, users) = account_with_two_users();
        let user_id = target(&users);
        let (message_repo, sent) = recording_message_repo();

        let mut user_fetching = MockUserFetching::new();
        user_fetching
            .expect_list_account_users()
            .returning(move |_| Ok(users.clone()));

        let result = remove_account_email(
            profile,
            email(removal.session_email),
            user_id,
            life_cycle(),
            Box::new(&user_fetching),
            Box::new(&deletion_repo(user_id, removal.deletes)),
            Box::new(&ownership_repo(removal.owns_tenant)),
            Box::new(&message_repo),
            Box::new(&tenant_repo()),
            Box::new(&audit_repo(removal.deletes)),
        )
        .await;

        let sent = sent.lock().unwrap();
        let sent = sent
            .iter()
            .map(|event| {
                assert!(event.message.body.contains(SECONDARY_EMAIL));
                event.message.to.email()
            })
            .collect();

        (result, sent)
    }

    fn secondary(users: &[User]) -> Uuid {
        users[1].id.unwrap()
    }

    fn refusal(outcome: (Result<(), MappedErrors>, Vec<String>)) -> String {
        let (result, sent) = outcome;

        assert!(sent.is_empty());

        let Err(err) = result else {
            panic!("expected the removal to be refused");
        };

        err.code().to_string()
    }

    #[tokio::test]
    async fn secondary_address_is_deleted_and_principal_notified(
    ) -> Result<(), MappedErrors> {
        let removal = Removal {
            session_email: PRINCIPAL_EMAIL,
            owns_tenant: false,
            deletes: 1,
        };

        let (result, sent) = remove(secondary, removal).await;

        result?;
        assert_eq!(sent, vec![PRINCIPAL_EMAIL.to_string()]);

        Ok(())
    }

    #[tokio::test]
    async fn principal_address_is_myc00056() {
        let removal = Removal {
            session_email: SECONDARY_EMAIL,
            owns_tenant: false,
            deletes: 0,
        };

        let outcome = remove(|users| users[0].id.unwrap(), removal).await;

        assert_eq!(refusal(outcome), "MYC00056");
    }

    #[tokio::test]
    async fn session_address_is_myc00057() {
        let removal = Removal {
            session_email: SECONDARY_EMAIL,
            owns_tenant: false,
            deletes: 0,
        };

        assert_eq!(refusal(remove(secondary, removal).await), "MYC00057");
    }

    #[tokio::test]
    async fn tenant_owner_address_is_myc00058() {
        let removal = Removal {
            session_email: PRINCIPAL_EMAIL,
            owns_tenant: true,
            deletes: 0,
        };

        assert_eq!(refusal(remove(secondary, removal).await), "MYC00058");
    }

    #[tokio::test]
    async fn user_of_another_account_is_myc00009() {
        let removal = Removal {
            session_email: PRINCIPAL_EMAIL,
            owns_tenant: false,
            deletes: 0,
        };

        let outcome = remove(|_| Uuid::new_v4(), removal).await;

        assert_eq!(refusal(outcome), "MYC00009");
    }
}
