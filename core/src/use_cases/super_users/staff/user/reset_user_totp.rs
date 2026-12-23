use crate::{
    domain::{
        dtos::{
            email::Email,
            native_error_codes::NativeErrorCodes,
            profile::Profile,
            resource_audit_log::{
                ResourceAuditEventKind, ResourceAuditResourceType,
            },
            user::{MultiFactorAuthentication, Totp, User},
            written_by::WrittenBy,
        },
        entities::{
            LocalMessageWrite, ResourceAuditLogRegistration, TenantFetching,
            UserFetching, UserUpdating,
        },
    },
    models::AccountLifeCycle,
    use_cases::{
        role_scoped::beginner::user::resolve_second_factor_holder,
        shared::audit::emit_resource_audit_event,
        support::dispatch_notification,
    },
};

use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// Reset another user's TOTP so they enroll again on their next login.
///
/// Staff only. A staff member cannot reset their own TOTP: that would let
/// anyone holding the email factor drop the second one. The reset is
/// audited and the target is notified by email; a failed notification is
/// reported (`MYC00010`) after the reset is already applied, so retrying is
/// safe.
///
/// The reset applies to the second factor holder: given a secondary address
/// of an account, the account's TOTP (held by its principal) is reset and
/// the principal address is notified.
#[tracing::instrument(
    name = "reset_user_totp",
    fields(profile_id = %profile.acc_id),
    skip_all
)]
pub async fn reset_user_totp(
    profile: Profile,
    target_email: Email,
    life_cycle_settings: AccountLifeCycle,
    user_fetching_repo: Box<&dyn UserFetching>,
    user_updating_repo: Box<&dyn UserUpdating>,
    audit_repo: Box<&dyn ResourceAuditLogRegistration>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
) -> Result<(), MappedErrors> {
    refuse_non_staff(&profile)?;
    refuse_self_reset(&profile, &target_email)?;

    let target =
        fetch_target_user(&target_email, Box::new(*user_fetching_repo)).await?;
    refuse_self_reset_by_id(&profile, &target)?;
    let holder =
        resolve_second_factor_holder(target, user_fetching_repo).await?;
    refuse_self_reset_by_id(&profile, &holder)?;
    let target_id = holder.id.ok_or_else(|| {
        use_case_err(format!("User has no id: {}", target_email.email()))
    })?;

    user_updating_repo
        .update_mfa(
            target_id,
            MultiFactorAuthentication {
                totp: Totp::Disabled,
            },
        )
        .await?;

    emit_resource_audit_event(
        audit_repo,
        ResourceAuditResourceType::User,
        target_id,
        None,
        ResourceAuditEventKind::Updated,
        WrittenBy::new_from_account(profile.acc_id),
        serde_json::json!({ "action": "reset_user_totp" }),
    )
    .await;

    dispatch_notification(
        vec![],
        "email/mfa-reset-by-staff",
        life_cycle_settings,
        holder.email,
        None,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
    .map(|_| ())
    .map_err(|err| {
        use_case_err(format!("Unable to send email: {err}"))
            .with_code(NativeErrorCodes::MYC00010)
    })
}

fn refuse_non_staff(profile: &Profile) -> Result<(), MappedErrors> {
    if profile.is_staff {
        return Ok(());
    }

    use_case_err("Only staff can reset another user's TOTP")
        .with_code(NativeErrorCodes::MYC00019)
        .with_exp_true()
        .as_error()
}

fn refuse_self_reset(
    profile: &Profile,
    target_email: &Email,
) -> Result<(), MappedErrors> {
    if !profile
        .owners
        .iter()
        .any(|owner| owner.email.eq_ignore_ascii_case(&target_email.email()))
    {
        return Ok(());
    }

    self_reset_error()
}

fn refuse_self_reset_by_id(
    profile: &Profile,
    target: &User,
) -> Result<(), MappedErrors> {
    if !profile
        .owners
        .iter()
        .any(|owner| Some(owner.id) == target.id)
    {
        return Ok(());
    }

    self_reset_error()
}

fn self_reset_error() -> Result<(), MappedErrors> {
    use_case_err("Staff cannot reset their own TOTP")
        .with_code(NativeErrorCodes::MYC00018)
        .with_exp_true()
        .as_error()
}

async fn fetch_target_user(
    email: &Email,
    user_fetching_repo: Box<&dyn UserFetching>,
) -> Result<User, MappedErrors> {
    match user_fetching_repo
        .get_user_by_email(email.to_owned())
        .await?
    {
        FetchResponseKind::Found(user) => Ok(user),
        FetchResponseKind::NotFound(_) => {
            use_case_err(format!("User not found: {}", email.email()))
                .with_code(NativeErrorCodes::MYC00009)
                .with_exp_true()
                .as_error()
        }
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::profile::Owner,
            entities::{
                MockLocalMessageWrite, MockResourceAuditLogRegistration,
                MockTenantFetching, MockUserFetching, MockUserUpdating,
            },
        },
        models::{HmacSecretEntry, HmacSecretSet},
    };

    use chrono::Local;
    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::entities::{CreateResponseKind, UpdatingResponseKind};
    use uuid::Uuid;

    const STAFF_EMAIL: &str = "staff-01@example.com";
    const TARGET_EMAIL: &str = "user-01@example.com";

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

    fn email(value: &str) -> Email {
        Email::from_string(value.to_string()).unwrap()
    }

    fn profile(is_staff: bool, owner_id: Uuid) -> Profile {
        let mut profile = Profile::default();
        profile.is_staff = is_staff;
        profile.owners = vec![Owner {
            id: owner_id,
            email: STAFF_EMAIL.to_string(),
            first_name: None,
            last_name: None,
            username: None,
            is_principal: true,
        }];
        profile
    }

    fn user(id: Uuid, value: &str) -> User {
        User::new(
            Some(id),
            "user-01".to_string(),
            email(value),
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            None,
        )
    }

    struct Repos {
        fetching: MockUserFetching,
        updating: MockUserUpdating,
        audit: MockResourceAuditLogRegistration,
        messages: MockLocalMessageWrite,
    }

    /// Repositories that must not be touched.
    fn untouched() -> Repos {
        let mut fetching = MockUserFetching::new();
        fetching.expect_get_user_by_email().times(0);
        let mut updating = MockUserUpdating::new();
        updating.expect_update_mfa().times(0);
        let mut audit = MockResourceAuditLogRegistration::new();
        audit.expect_create().times(0);
        let mut messages = MockLocalMessageWrite::new();
        messages.expect_send().times(0);

        Repos {
            fetching,
            updating,
            audit,
            messages,
        }
    }

    fn fetching_target(target: User) -> MockUserFetching {
        let mut fetching = MockUserFetching::new();
        fetching
            .expect_get_user_by_email()
            .times(1)
            .returning(move |_| Ok(FetchResponseKind::Found(target.clone())));
        fetching
    }

    async fn reset(
        profile: Profile,
        target_email: &str,
        repos: &Repos,
    ) -> Result<(), MappedErrors> {
        reset_user_totp(
            profile,
            email(target_email),
            life_cycle(),
            Box::new(&repos.fetching),
            Box::new(&repos.updating),
            Box::new(&repos.audit),
            Box::new(&repos.messages),
            Box::new(&MockTenantFetching::new()),
        )
        .await
    }

    #[tokio::test]
    async fn non_staff_is_refused() {
        let result =
            reset(profile(false, Uuid::new_v4()), TARGET_EMAIL, &untouched())
                .await;

        assert!(result.unwrap_err().has_str_code("MYC00019"));
    }

    #[tokio::test]
    async fn staff_resetting_own_email_is_refused() {
        let result = reset(
            profile(true, Uuid::new_v4()),
            "Staff-01@Example.com",
            &untouched(),
        )
        .await;

        assert!(result.unwrap_err().has_str_code("MYC00018"));
    }

    #[tokio::test]
    async fn staff_resetting_own_user_id_is_refused() {
        let staff_id = Uuid::new_v4();
        let mut repos = untouched();
        repos.fetching = fetching_target(user(staff_id, TARGET_EMAIL));

        let result = reset(profile(true, staff_id), TARGET_EMAIL, &repos).await;

        assert!(result.unwrap_err().has_str_code("MYC00018"));
    }

    #[tokio::test]
    async fn unknown_target_is_not_found() {
        let mut repos = untouched();
        repos.fetching = MockUserFetching::new();
        repos
            .fetching
            .expect_get_user_by_email()
            .times(1)
            .returning(|_| Ok(FetchResponseKind::NotFound(None)));

        let result =
            reset(profile(true, Uuid::new_v4()), TARGET_EMAIL, &repos).await;

        assert!(result.unwrap_err().has_str_code("MYC00009"));
    }

    #[tokio::test]
    async fn staff_resets_other_user_totp() -> Result<(), MappedErrors> {
        let staff_account = Uuid::new_v4();
        let target_id = Uuid::new_v4();
        let mut staff = profile(true, Uuid::new_v4());
        staff.acc_id = staff_account;

        let mut updating = MockUserUpdating::new();
        updating
            .expect_update_mfa()
            .times(1)
            .withf(move |id, mfa| {
                *id == target_id && mfa.totp == Totp::Disabled
            })
            .returning(|_, _| Ok(UpdatingResponseKind::Updated(true)));

        let mut audit = MockResourceAuditLogRegistration::new();
        audit
            .expect_create()
            .times(1)
            .withf(move |event| {
                event.resource_type == ResourceAuditResourceType::User
                    && event.resource_id == target_id
                    && event.tenant_id.is_none()
                    && event.event == ResourceAuditEventKind::Updated
                    && event.performed_by
                        == WrittenBy::new_from_account(staff_account)
                    && event.metadata
                        == serde_json::json!({ "action": "reset_user_totp" })
            })
            .returning(|_| Ok(()));

        let mut messages = MockLocalMessageWrite::new();
        messages
            .expect_send()
            .times(1)
            .withf(|event| {
                event.message.to.email() == TARGET_EMAIL
                    && event.message.subject.trim()
                        == "Multiple Factor Authentication Reset"
            })
            .returning(|_| Ok(CreateResponseKind::Created(None)));

        let repos = Repos {
            fetching: fetching_target(user(target_id, TARGET_EMAIL)),
            updating,
            audit,
            messages,
        };

        reset(staff, TARGET_EMAIL, &repos).await
    }

    #[tokio::test]
    async fn staff_given_secondary_email_resets_the_account_principal(
    ) -> Result<(), MappedErrors> {
        const SECONDARY_EMAIL: &str = "user-02@example.com";
        let account_id = Uuid::new_v4();
        let principal_id = Uuid::new_v4();
        let mut secondary = user(Uuid::new_v4(), SECONDARY_EMAIL);
        secondary.account = Some(mycelium_base::dtos::Parent::Id(account_id));
        let principal = user(principal_id, TARGET_EMAIL).with_principal(true);

        let mut fetching = fetching_target(secondary);
        fetching
            .expect_get_not_redacted_principal_of_account()
            .times(1)
            .withf(move |id| *id == account_id)
            .returning(move |_| {
                Ok(FetchResponseKind::Found(principal.clone()))
            });

        let mut updating = MockUserUpdating::new();
        updating
            .expect_update_mfa()
            .times(1)
            .withf(move |id, mfa| {
                *id == principal_id && mfa.totp == Totp::Disabled
            })
            .returning(|_, _| Ok(UpdatingResponseKind::Updated(true)));

        let mut audit = MockResourceAuditLogRegistration::new();
        audit
            .expect_create()
            .times(1)
            .withf(move |event| event.resource_id == principal_id)
            .returning(|_| Ok(()));

        let mut messages = MockLocalMessageWrite::new();
        messages
            .expect_send()
            .times(1)
            .withf(|event| event.message.to.email() == TARGET_EMAIL)
            .returning(|_| Ok(CreateResponseKind::Created(None)));

        let repos = Repos {
            fetching,
            updating,
            audit,
            messages,
        };

        reset(profile(true, Uuid::new_v4()), SECONDARY_EMAIL, &repos).await
    }
}
