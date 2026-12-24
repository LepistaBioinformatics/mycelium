use super::{
    record_guest_flags_change::record_guest_flags_change,
    select_guest_on_account::select_guest_on_account,
    validate_guest_flags_change::validate_guest_flags_change,
};
use crate::domain::{
    actors::SystemActor,
    dtos::{
        account::VerboseStatus, account_type::AccountType, email::Email,
        guest_flags_change_request::GuestFlagsChangeRequest,
        guest_flags_etag::GuestFlagsEtag,
        guest_flags_transition::GuestFlagsTransition,
        guest_flags_update::GuestFlagsUpdate, guest_role::Permission,
        native_error_codes::NativeErrorCodes, profile::Profile,
    },
    entities::{
        AccountFetching, GuestUserOnAccountFetching,
        GuestUserOnAccountUpdating, ProfileSubjectsFetching,
        ResourceAuditLogRegistration,
    },
};

use futures::future;
use mycelium_base::{
    entities::{FetchResponseKind, UpdatingResponseKind},
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

/// Update permit and deny flags for a guest user
///
/// This action is restricted to subscription accounts and only subscription
/// managers and tenant managers can perform this action.
///
/// The request either replaces both lists (`permitFlags`, `denyFlags`; an
/// omitted list is stored as empty) or adds and removes single flags
/// (`addPermitFlags`, `removePermitFlags`, `addDenyFlags`, `removeDenyFlags`),
/// keeping the others. The partial change is merged by the repository under a
/// lock on the guest's row, so concurrent partial updates never lose a flag.
///
/// With `guest_email`, the guest of the role with that email is updated;
/// without it, the role must have a single guest on the account. After the
/// privilege check and before anything is read or stored, mixed forms, the
/// same flag added and removed, lists over 256 items and unmatchable removed
/// flags are refused with `MYC00048`, and added or replacing flags outside
/// the guest flag alphabet with `MYC00045`.
///
/// A change that leaves the lists as they are succeeds with `changed` false
/// and the current lists; nothing is written.
///
/// With `ifMatch`, the change applies only while the guest's current lists
/// still have that `flagsEtag`. The repository compares it under the same
/// lock as the write; a mismatch writes nothing and is refused with
/// `MYC00049`. A no-op with a matching `ifMatch` still succeeds.
///
/// A written change records one `updated` event in the account's audit
/// trail, with the guest's user id, the role id and the flags added and
/// removed per kind. A change that writes nothing records nothing.
///
/// The result carries the updated guest's email, the one subject whose
/// profile the update affects: the request's email, or, without it, the
/// stored email of the guest the role resolved to.
///
#[tracing::instrument(
    name = "update_flags_from_subscription_account",
    fields(profile_id = %profile.acc_id),
    skip_all
)]
pub async fn update_flags_from_subscription_account(
    profile: Profile,
    tenant_id: Uuid,
    guest_role_id: Uuid,
    account_id: Uuid,
    guest_email: Option<Email>,
    flags_change_request: GuestFlagsChangeRequest,
    account_fetching_repo: Box<&dyn AccountFetching>,
    guest_user_on_account_fetching_repo: Box<&dyn GuestUserOnAccountFetching>,
    guest_user_on_account_updating_repo: Box<&dyn GuestUserOnAccountUpdating>,
    profile_subjects_fetching_repo: Box<&dyn ProfileSubjectsFetching>,
    audit_repo: Box<&dyn ResourceAuditLogRegistration>,
) -> Result<GuestFlagsUpdate, MappedErrors> {
    // ? -----------------------------------------------------------------------
    // ? Check if the current account has sufficient privileges
    // ? -----------------------------------------------------------------------

    let related_accounts = profile
        .on_tenant(tenant_id)
        .with_system_accounts_access()
        .with_write_access()
        .with_roles(vec![
            SystemActor::TenantManager,
            SystemActor::SubscriptionsManager,
        ])
        .get_related_accounts_or_tenant_wide_permission_or_error(
            tenant_id,
            Permission::Write,
        )?;

    // ? -----------------------------------------------------------------------
    // ? Validate the flags before reading or storing anything
    //
    // Checked after the privilege check, so an unauthorised caller gets the
    // privilege error instead of the flag error.
    //
    // ? -----------------------------------------------------------------------

    let expected_etag = flags_change_request
        .if_match
        .to_owned()
        .map(GuestFlagsEtag::from_client);

    let flags_change = validate_guest_flags_change(flags_change_request)?;

    // ? -----------------------------------------------------------------------
    // ? Fetch the target account and the guest user on account
    // ? -----------------------------------------------------------------------

    let requested_email = guest_email.as_ref().map(Email::email);
    let (target_account_response, guest_user_on_account_response) =
        future::join(
            account_fetching_repo.get(account_id, related_accounts),
            select_guest_on_account(
                guest_email,
                guest_role_id,
                account_id,
                *guest_user_on_account_fetching_repo,
            ),
        )
        .await;

    // ? -----------------------------------------------------------------------
    // ? Validate the target account
    //
    // The target account must be a subscription account and must be verified.
    //
    // ? -----------------------------------------------------------------------

    let target_account = match target_account_response? {
        FetchResponseKind::Found(account) => account,
        FetchResponseKind::NotFound(id) => {
            return use_case_err(format!(
                "Target account not found: {:?}",
                id.unwrap()
            ))
            .with_code(NativeErrorCodes::MYC00013)
            .as_error()
        }
    };

    let account_id = match target_account.id {
        Some(id) => id,
        None => {
            return use_case_err(
                "Unable to find account id. This should never happen.",
            )
            .as_error()
        }
    };

    match target_account.account_type {
        AccountType::Subscription { .. } => {
            profile
                .on_account(account_id)
                .with_write_access()
                .with_roles(vec![SystemActor::SubscriptionsManager])
                .get_related_account_or_error()?;
        }
        _ => {
            return use_case_err(
                "Invalid account. Only subscription accounts should update permit and deny flags.",
            )
            .as_error()
        }
    };

    if let Some(status) = target_account.verbose_status {
        if status != VerboseStatus::Verified {
            return use_case_err(
                "Invalid account status. Only active accounts should update permit and deny flags.",
            )
            .as_error();
        }
    } else {
        return use_case_err(
            "Unable to check account status for updating permit and deny flags. Account is maybe inactive.",
        )
        .as_error();
    }

    // ? -----------------------------------------------------------------------
    // ? Validate the guest user on account
    //
    // Checked after the target account, so an invalid account is reported
    // first.
    //
    // ? -----------------------------------------------------------------------

    let guest_user_on_account = guest_user_on_account_response?;

    // ? -----------------------------------------------------------------------
    // ? Resolve the guest's email
    //
    // Before the change, so a failed lookup never reports an error for a
    // change that was written.
    //
    // ? -----------------------------------------------------------------------

    let guest_email = email_of_guest(
        requested_email,
        guest_user_on_account.guest_user_id,
        *profile_subjects_fetching_repo,
    )
    .await?;

    // ? -----------------------------------------------------------------------
    // ? Apply the flags change
    // ? -----------------------------------------------------------------------

    let response = guest_user_on_account_updating_repo
        .change_flags(
            guest_user_on_account.guest_user_id,
            account_id,
            flags_change,
            expected_etag,
        )
        .await?;

    if let UpdatingResponseKind::Updated(ref transition) = response {
        record_guest_flags_change(
            audit_repo,
            profile.acc_id,
            tenant_id,
            guest_role_id,
            transition,
        )
        .await;
    }

    Ok(into_guest_flags_update(response, guest_email))
}

/// The request's email, or the stored email of the resolved guest
async fn email_of_guest(
    requested_email: Option<String>,
    guest_user_id: Uuid,
    profile_subjects_fetching_repo: &dyn ProfileSubjectsFetching,
) -> Result<String, MappedErrors> {
    if let Some(email) = requested_email {
        return Ok(email);
    }

    profile_subjects_fetching_repo
        .email_of_guest_user(guest_user_id)
        .await?
        .ok_or_else(|| {
            use_case_err("No guest user found for the guest on account.")
                .with_code(NativeErrorCodes::MYC00018)
                .with_exp_true()
        })
}

fn into_guest_flags_update(
    response: UpdatingResponseKind<GuestFlagsTransition>,
    guest_email: String,
) -> GuestFlagsUpdate {
    match response {
        UpdatingResponseKind::Updated(transition) => GuestFlagsUpdate {
            guest: transition.guest,
            guest_email,
            changed: true,
        },
        UpdatingResponseKind::NotUpdated(transition, _) => GuestFlagsUpdate {
            guest: transition.guest,
            guest_email,
            changed: false,
        },
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::{
            account::{Account, VerboseStatus},
            account_type::AccountType,
            email::Email,
            guest_flags_change::{GuestFlags, GuestFlagsChange},
            guest_flags_change_request::{
                GuestFlagsChangeRequest, RequestedGuestFlags,
            },
            guest_role::Permission,
            guest_user_on_account::GuestUserOnAccount,
            profile::{LicensedResource, LicensedResources, Profile},
            related_accounts::RelatedAccounts,
            resource_audit_log::{
                NewResourceAuditLogEvent, ResourceAuditEventKind,
                ResourceAuditResourceType,
            },
            telegram::TelegramUserId,
        },
        entities::{
            AccountFetching, GuestUserOnAccountFetching,
            ProfileSubjectsFetching, ResourceAuditLogRegistration,
        },
    };

    use async_trait::async_trait;
    use chrono::Local;
    use mycelium_base::entities::{
        FetchManyResponseKind, FetchResponseKind, UpdatingResponseKind,
    };
    use std::sync::Mutex;
    use uuid::Uuid;

    // ? -----------------------------------------------------------------------
    // ? Helper functions
    // ? -----------------------------------------------------------------------

    fn create_subscription_account(
        account_id: Uuid,
        tenant_id: Uuid,
        verbose_status: Option<VerboseStatus>,
    ) -> Account {
        let mut account = Account::new_subscription_account(
            "Test Subscription Account".to_string(),
            tenant_id,
            None,
        );
        account.id = Some(account_id);
        account.verbose_status = verbose_status;
        account
    }

    fn create_guest_user_on_account(
        guest_user_id: Uuid,
        account_id: Uuid,
        permit_flags: Vec<String>,
        deny_flags: Vec<String>,
    ) -> GuestUserOnAccount {
        GuestUserOnAccount {
            guest_user_id,
            account_id,
            created: Local::now(),
            permit_flags,
            deny_flags,
        }
    }

    fn create_profile_with_permissions(
        tenant_id: Uuid,
        account_id: Uuid,
        role_id: Uuid,
        role_name: &str,
        permission: Permission,
    ) -> Profile {
        use crate::domain::actors::SystemActor;

        // Convert role name to the correct string format
        let role_string = match role_name {
            "SubscriptionsManager" => SystemActor::SubscriptionsManager.str(),
            "TenantManager" => SystemActor::TenantManager.str(),
            _ => role_name,
        };

        Profile::new(
            vec![],
            account_id,
            true,  // is_subscription
            false, // is_manager
            false, // is_staff
            true,  // owner_is_active
            true,  // account_is_active
            true,  // account_was_approved
            false, // account_was_archived
            false, // account_was_deleted
            None,  // verbose_status
            Some(LicensedResources::Records(vec![LicensedResource {
                acc_id: account_id,
                tenant_id,
                role_id,
                acc_name: "Test Account".to_string(),
                sys_acc: true, // System accounts for SubscriptionsManager/TenantManager
                role: role_string.to_string(),
                perm: permission,
                verified: true,
                permit_flags: None,
                deny_flags: None,
            }])),
            None, // tenants_ownership
        )
    }

    // ? -----------------------------------------------------------------------
    // ? Mock repositories
    // ? -----------------------------------------------------------------------

    struct MockAccountFetching {
        account: Option<Account>,
        should_fail: bool,
    }

    impl MockAccountFetching {
        fn with_account(account: Account) -> Self {
            Self {
                account: Some(account),
                should_fail: false,
            }
        }

        fn not_found() -> Self {
            Self {
                account: None,
                should_fail: false,
            }
        }
    }

    #[async_trait]
    impl AccountFetching for MockAccountFetching {
        async fn get(
            &self,
            _: Uuid,
            _: RelatedAccounts,
        ) -> Result<FetchResponseKind<Account, Uuid>, MappedErrors> {
            if self.should_fail {
                return use_case_err("Database error".to_string()).as_error();
            }

            match &self.account {
                Some(account) => Ok(FetchResponseKind::Found(account.clone())),
                None => Ok(FetchResponseKind::NotFound(Some(Uuid::new_v4()))),
            }
        }

        async fn list(
            &self,
            _: RelatedAccounts,
            _: Option<String>,
            _: Option<bool>,
            _: Option<bool>,
            _: Option<bool>,
            _: Option<bool>,
            _: Option<bool>,
            _: Option<Uuid>,
            _: Option<String>,
            _: Option<Uuid>,
            _: AccountType,
            _: Option<i32>,
            _: Option<i32>,
        ) -> Result<FetchManyResponseKind<Account>, MappedErrors> {
            unimplemented!()
        }

        async fn get_by_telegram_id(
            &self,
            _: TelegramUserId,
        ) -> Result<FetchResponseKind<Account, i64>, MappedErrors> {
            unimplemented!()
        }
    }

    struct MockGuestUserOnAccountFetching {
        records: Vec<GuestUserOnAccount>,
        should_fail: bool,
        return_paginated: bool,
        by_email: Vec<(String, GuestUserOnAccount)>,
    }

    impl MockGuestUserOnAccountFetching {
        fn with_single_record(record: GuestUserOnAccount) -> Self {
            Self {
                records: vec![record],
                should_fail: false,
                return_paginated: false,
                by_email: vec![],
            }
        }

        fn with_multiple_records(records: Vec<GuestUserOnAccount>) -> Self {
            Self {
                records,
                should_fail: false,
                return_paginated: false,
                by_email: vec![],
            }
        }

        fn with_paginated_response(records: Vec<GuestUserOnAccount>) -> Self {
            Self {
                records,
                should_fail: false,
                return_paginated: true,
                by_email: vec![],
            }
        }

        fn not_found() -> Self {
            Self {
                records: vec![],
                should_fail: false,
                return_paginated: false,
                by_email: vec![],
            }
        }

        fn with_guests_by_email(
            guests: Vec<(&str, GuestUserOnAccount)>,
        ) -> Self {
            Self {
                records: guests
                    .iter()
                    .map(|(_, record)| record.clone())
                    .collect(),
                should_fail: false,
                return_paginated: false,
                by_email: guests
                    .into_iter()
                    .map(|(email, record)| (email.to_string(), record))
                    .collect(),
            }
        }
    }

    #[async_trait]
    impl GuestUserOnAccountFetching for MockGuestUserOnAccountFetching {
        async fn list_by_guest_role_id(
            &self,
            _: Uuid,
            _: Uuid,
        ) -> Result<FetchManyResponseKind<GuestUserOnAccount>, MappedErrors>
        {
            if self.should_fail {
                return use_case_err("Database error".to_string()).as_error();
            }

            if self.should_fail {
                return use_case_err("Database error".to_string()).as_error();
            }

            if self.records.is_empty() {
                Ok(FetchManyResponseKind::NotFound)
            } else if self.return_paginated {
                Ok(FetchManyResponseKind::FoundPaginated {
                    count: self.records.len() as i64,
                    skip: None,
                    size: None,
                    records: self.records.clone(),
                })
            } else {
                // Always return Found, even for multiple records, so the use case can validate
                Ok(FetchManyResponseKind::Found(self.records.clone()))
            }
        }

        async fn get_by_guest_email(
            &self,
            email: Email,
            _: Uuid,
            _: Uuid,
        ) -> Result<FetchResponseKind<GuestUserOnAccount, String>, MappedErrors>
        {
            let found = self
                .by_email
                .iter()
                .find(|(guest_email, _)| *guest_email == email.email());

            match found {
                Some((_, record)) => {
                    Ok(FetchResponseKind::Found(record.clone()))
                }
                None => Ok(FetchResponseKind::NotFound(Some(email.email()))),
            }
        }
    }

    /// Answers every guest user with one email, or with none, and keeps the
    /// guest users asked for
    struct MockProfileSubjectsFetching {
        guest_email: Option<String>,
        calls: Mutex<Vec<Uuid>>,
    }

    impl MockProfileSubjectsFetching {
        fn new() -> Self {
            Self {
                guest_email: Some("guest-01@example.com".to_string()),
                calls: Mutex::new(vec![]),
            }
        }

        fn missing() -> Self {
            Self {
                guest_email: None,
                ..Self::new()
            }
        }

        fn calls(&self) -> Vec<Uuid> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl ProfileSubjectsFetching for MockProfileSubjectsFetching {
        async fn emails_of_account(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            panic!("no account subjects expected")
        }

        async fn emails_of_guest_role(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            panic!("no guest role subjects expected")
        }

        async fn emails_of_tenant_owners(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            panic!("no tenant owner subjects expected")
        }

        async fn email_of_user(
            &self,
            _: Uuid,
        ) -> Result<Option<String>, MappedErrors> {
            panic!("no user subject expected")
        }

        async fn email_of_guest_user(
            &self,
            guest_user_id: Uuid,
        ) -> Result<Option<String>, MappedErrors> {
            self.calls.lock().unwrap().push(guest_user_id);

            Ok(self.guest_email.clone())
        }

        async fn emails_sharing_account_with(
            &self,
            _: &[String],
        ) -> Result<Vec<String>, MappedErrors> {
            panic!("no account sharing subjects expected")
        }
    }

    /// Fails the test on any repository call
    struct UnreachableRepositories;

    #[async_trait]
    impl ProfileSubjectsFetching for UnreachableRepositories {
        async fn emails_of_account(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            panic!("no repository call expected")
        }

        async fn emails_of_guest_role(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            panic!("no repository call expected")
        }

        async fn emails_of_tenant_owners(
            &self,
            _: Uuid,
        ) -> Result<Vec<String>, MappedErrors> {
            panic!("no repository call expected")
        }

        async fn email_of_user(
            &self,
            _: Uuid,
        ) -> Result<Option<String>, MappedErrors> {
            panic!("no repository call expected")
        }

        async fn emails_sharing_account_with(
            &self,
            _: &[String],
        ) -> Result<Vec<String>, MappedErrors> {
            panic!("no repository call expected")
        }

        async fn email_of_guest_user(
            &self,
            _: Uuid,
        ) -> Result<Option<String>, MappedErrors> {
            panic!("no repository call expected")
        }
    }

    #[async_trait]
    impl AccountFetching for UnreachableRepositories {
        async fn get(
            &self,
            _: Uuid,
            _: RelatedAccounts,
        ) -> Result<FetchResponseKind<Account, Uuid>, MappedErrors> {
            panic!("no repository call expected")
        }

        async fn list(
            &self,
            _: RelatedAccounts,
            _: Option<String>,
            _: Option<bool>,
            _: Option<bool>,
            _: Option<bool>,
            _: Option<bool>,
            _: Option<bool>,
            _: Option<Uuid>,
            _: Option<String>,
            _: Option<Uuid>,
            _: AccountType,
            _: Option<i32>,
            _: Option<i32>,
        ) -> Result<FetchManyResponseKind<Account>, MappedErrors> {
            panic!("no repository call expected")
        }

        async fn get_by_telegram_id(
            &self,
            _: TelegramUserId,
        ) -> Result<FetchResponseKind<Account, i64>, MappedErrors> {
            panic!("no repository call expected")
        }
    }

    #[async_trait]
    impl GuestUserOnAccountFetching for UnreachableRepositories {
        async fn list_by_guest_role_id(
            &self,
            _: Uuid,
            _: Uuid,
        ) -> Result<FetchManyResponseKind<GuestUserOnAccount>, MappedErrors>
        {
            panic!("no repository call expected")
        }

        async fn get_by_guest_email(
            &self,
            _: Email,
            _: Uuid,
            _: Uuid,
        ) -> Result<FetchResponseKind<GuestUserOnAccount, String>, MappedErrors>
        {
            panic!("no repository call expected")
        }
    }

    #[async_trait]
    impl GuestUserOnAccountUpdating for UnreachableRepositories {
        async fn accept_invitation(
            &self,
            _: Vec<Email>,
            _: Uuid,
            _: Uuid,
        ) -> Result<UpdatingResponseKind<Uuid>, MappedErrors> {
            panic!("no repository call expected")
        }

        async fn update(
            &self,
            _: GuestUserOnAccount,
        ) -> Result<UpdatingResponseKind<GuestUserOnAccount>, MappedErrors>
        {
            panic!("no repository call expected")
        }

        async fn change_flags(
            &self,
            _: Uuid,
            _: Uuid,
            _: GuestFlagsChange,
            _: Option<GuestFlagsEtag>,
        ) -> Result<UpdatingResponseKind<GuestFlagsTransition>, MappedErrors>
        {
            panic!("no repository call expected")
        }
    }

    #[async_trait]
    impl ResourceAuditLogRegistration for UnreachableRepositories {
        async fn create(
            &self,
            _: NewResourceAuditLogEvent,
        ) -> Result<(), MappedErrors> {
            panic!("no audit event expected")
        }
    }

    /// Keeps the audit events the use case records
    #[derive(Default)]
    struct RecordedAuditEvents {
        events: Mutex<Vec<NewResourceAuditLogEvent>>,
    }

    impl RecordedAuditEvents {
        fn events(&self) -> Vec<NewResourceAuditLogEvent> {
            self.events.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl ResourceAuditLogRegistration for RecordedAuditEvents {
        async fn create(
            &self,
            event: NewResourceAuditLogEvent,
        ) -> Result<(), MappedErrors> {
            self.events.lock().unwrap().push(event);
            Ok(())
        }
    }

    /// Applies the change to `current_flags`, like the adapters do, and keeps
    /// the calls
    struct MockGuestUserOnAccountUpdating {
        current_flags: GuestFlags,
        should_fail: bool,
        calls: Mutex<Vec<(Uuid, Uuid, GuestFlagsChange)>>,
        expected_etags: Mutex<Vec<Option<GuestFlagsEtag>>>,
    }

    impl MockGuestUserOnAccountUpdating {
        fn new() -> Self {
            Self::with_current_flags(GuestFlags::default())
        }

        fn with_current_flags(current_flags: GuestFlags) -> Self {
            Self {
                current_flags,
                should_fail: false,
                calls: Mutex::new(vec![]),
                expected_etags: Mutex::new(vec![]),
            }
        }

        fn with_error() -> Self {
            Self {
                should_fail: true,
                ..Self::new()
            }
        }

        fn calls(&self) -> Vec<(Uuid, Uuid, GuestFlagsChange)> {
            self.calls.lock().unwrap().clone()
        }

        fn expected_etags(&self) -> Vec<Option<GuestFlagsEtag>> {
            self.expected_etags.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl GuestUserOnAccountUpdating for MockGuestUserOnAccountUpdating {
        async fn accept_invitation(
            &self,
            _: Vec<Email>,
            _: Uuid,
            _: Uuid,
        ) -> Result<UpdatingResponseKind<Uuid>, MappedErrors> {
            unimplemented!()
        }

        async fn update(
            &self,
            _: GuestUserOnAccount,
        ) -> Result<UpdatingResponseKind<GuestUserOnAccount>, MappedErrors>
        {
            unimplemented!()
        }

        async fn change_flags(
            &self,
            guest_user_id: Uuid,
            account_id: Uuid,
            change: GuestFlagsChange,
            expected_etag: Option<GuestFlagsEtag>,
        ) -> Result<UpdatingResponseKind<GuestFlagsTransition>, MappedErrors>
        {
            if self.should_fail {
                return use_case_err("Update failed".to_string()).as_error();
            }

            self.expected_etags
                .lock()
                .unwrap()
                .push(expected_etag.clone());

            if !GuestFlagsEtag::admits(
                expected_etag.as_ref(),
                &self.current_flags,
            ) {
                return Err(GuestFlagsEtag::stale_error());
            }

            self.calls.lock().unwrap().push((
                guest_user_id,
                account_id,
                change.clone(),
            ));

            let flags = change.apply_to(&self.current_flags);
            let record = create_guest_user_on_account(
                guest_user_id,
                account_id,
                flags.permit.clone(),
                flags.deny.clone(),
            );

            if flags == self.current_flags {
                return Ok(UpdatingResponseKind::NotUpdated(
                    GuestFlagsTransition::unchanged(record),
                    "unchanged".to_string(),
                ));
            }

            Ok(UpdatingResponseKind::Updated(GuestFlagsTransition {
                previous: self.current_flags.clone(),
                guest: record,
            }))
        }
    }

    fn replacing(
        permit_flags: Vec<String>,
        deny_flags: Vec<String>,
    ) -> GuestFlagsChangeRequest {
        GuestFlagsChangeRequest::replacing(Some(permit_flags), Some(deny_flags))
    }

    // ? -----------------------------------------------------------------------
    // ? Test cases
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_update_flags_success() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let guest_user_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Verified),
        );

        let guest_user_on_account = create_guest_user_on_account(
            guest_user_id,
            account_id,
            vec!["old_permit_flag".to_string()],
            vec!["old_deny_flag".to_string()],
        );

        let new_permit_flags = vec![
            "new-permit-flag1".to_string(),
            "new-permit-flag2".to_string(),
        ];
        let new_deny_flags = vec!["new-deny-flag1".to_string()];

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching =
            MockGuestUserOnAccountFetching::with_single_record(
                guest_user_on_account.clone(),
            );
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(new_permit_flags.clone(), new_deny_flags.clone()),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_ok());

        let update = result.unwrap();
        assert!(update.changed);
        let updated = update.guest;

        assert_eq!(updated.permit_flags, new_permit_flags);
        assert_eq!(updated.deny_flags, new_deny_flags);
        assert_eq!(updated.guest_user_id, guest_user_id);
        assert_eq!(updated.account_id, account_id);
    }

    #[tokio::test]
    async fn test_update_flags_account_not_found() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account_fetching = MockAccountFetching::not_found();
        let guest_user_fetching = MockGuestUserOnAccountFetching::not_found();
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.msg().contains("Target account not found"));
        assert!(error.has_str_code(NativeErrorCodes::MYC00013.as_str()));
    }

    #[tokio::test]
    async fn test_update_flags_account_not_subscription() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let mut account = Account::default();
        account.id = Some(account_id);
        account.account_type = AccountType::User;
        account.verbose_status = Some(VerboseStatus::Verified);

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching = MockGuestUserOnAccountFetching::not_found();
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.msg().contains("Only subscription accounts"));
    }

    #[tokio::test]
    async fn test_update_flags_account_not_verified() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Unverified),
        );

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching = MockGuestUserOnAccountFetching::not_found();
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.msg().contains("Only active accounts"));
    }

    #[tokio::test]
    async fn test_update_flags_account_no_status() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account = create_subscription_account(account_id, tenant_id, None);

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching = MockGuestUserOnAccountFetching::not_found();
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.msg().contains("Unable to check account status"));
    }

    #[tokio::test]
    async fn test_update_flags_no_guest_user_found() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Verified),
        );

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching = MockGuestUserOnAccountFetching::not_found();
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.msg().contains("No guest user on account found"));
        assert!(error.has_str_code(NativeErrorCodes::MYC00018.as_str()));
    }

    #[tokio::test]
    async fn test_update_flags_multiple_guest_users() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Verified),
        );

        let guest_user1 = create_guest_user_on_account(
            Uuid::new_v4(),
            account_id,
            vec![],
            vec![],
        );
        let guest_user2 = create_guest_user_on_account(
            Uuid::new_v4(),
            account_id,
            vec![],
            vec![],
        );

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching =
            MockGuestUserOnAccountFetching::with_multiple_records(vec![
                guest_user1,
                guest_user2,
            ]);
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.msg().contains("pass `email` to choose one"));
        assert!(error.has_str_code(NativeErrorCodes::MYC00018.as_str()));
    }

    #[tokio::test]
    async fn test_update_flags_paginated_response_error() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Verified),
        );

        let guest_user = create_guest_user_on_account(
            Uuid::new_v4(),
            account_id,
            vec![],
            vec![],
        );

        // Simular resposta paginada (que não deveria acontecer)
        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching =
            MockGuestUserOnAccountFetching::with_paginated_response(vec![
                guest_user.clone(),
                guest_user,
            ]);
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error
            .msg()
            .contains("Internal error on update permit and deny flags"));
    }

    #[tokio::test]
    async fn test_update_flags_empty_flags() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let guest_user_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Verified),
        );

        let guest_user_on_account = create_guest_user_on_account(
            guest_user_id,
            account_id,
            vec!["old_flag".to_string()],
            vec!["old_deny".to_string()],
        );

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching =
            MockGuestUserOnAccountFetching::with_single_record(
                guest_user_on_account.clone(),
            );
        let guest_user_updating =
            MockGuestUserOnAccountUpdating::with_current_flags(GuestFlags {
                permit: guest_user_on_account.permit_flags.clone(),
                deny: guest_user_on_account.deny_flags.clone(),
            });

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_ok());

        let update = result.unwrap();
        assert!(update.changed);
        let updated = update.guest;

        assert!(updated.permit_flags.is_empty());
        assert!(updated.deny_flags.is_empty());
    }

    #[tokio::test]
    async fn test_update_flags_with_tenant_manager_role() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let guest_user_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        // For TenantManager, we need to give access to the target account_id
        // The use case checks for SubscriptionsManager role on the account
        // So we need to add a licensed resource with SubscriptionsManager role
        use crate::domain::actors::SystemActor;
        use crate::domain::dtos::profile::{TenantOwnership, TenantsOwnership};
        use chrono::Local;

        let mut profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "TenantManager",
            Permission::Write,
        );

        // Add a licensed resource with SubscriptionsManager role for the target account
        if let Some(LicensedResources::Records(mut resources)) =
            profile.licensed_resources
        {
            resources.push(LicensedResource {
                acc_id: account_id, // Target account ID
                tenant_id,
                role_id: Uuid::new_v4(),
                acc_name: "Target Account".to_string(),
                sys_acc: true,
                role: SystemActor::SubscriptionsManager.str().to_string(),
                perm: Permission::Write,
                verified: true,
                permit_flags: None,
                deny_flags: None,
            });

            profile = Profile::new(
                profile.owners,
                profile.acc_id,
                profile.is_subscription,
                profile.is_manager,
                profile.is_staff,
                profile.owner_is_active,
                profile.account_is_active,
                profile.account_was_approved,
                profile.account_was_archived,
                profile.account_was_deleted,
                profile.verbose_status,
                Some(LicensedResources::Records(resources)),
                Some(TenantsOwnership::Records(vec![TenantOwnership {
                    id: tenant_id,
                    name: "Test Tenant".to_string(),
                    since: Local::now(),
                }])),
            );
        }

        let account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Verified),
        );

        let guest_user_on_account = create_guest_user_on_account(
            guest_user_id,
            account_id,
            vec![],
            vec![],
        );

        let new_permit_flags = vec!["flag1".to_string(), "flag2".to_string()];
        let new_deny_flags = vec!["deny1".to_string()];

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching =
            MockGuestUserOnAccountFetching::with_single_record(
                guest_user_on_account,
            );
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(new_permit_flags.clone(), new_deny_flags.clone()),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_ok());

        let update = result.unwrap();
        assert!(update.changed);
        let updated = update.guest;

        assert_eq!(updated.permit_flags, new_permit_flags);
        assert_eq!(updated.deny_flags, new_deny_flags);
    }

    #[tokio::test]
    async fn test_update_flags_account_id_none() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let mut account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Verified),
        );
        account.id = None; // Simular account sem ID

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching = MockGuestUserOnAccountFetching::not_found();
        let guest_user_updating = MockGuestUserOnAccountUpdating::new();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec![], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.msg().contains("Unable to find account id"));
    }

    #[tokio::test]
    async fn test_update_flags_update_repository_error() {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let guest_user_id = Uuid::new_v4();
        let role_id = Uuid::new_v4();

        let profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            role_id,
            "SubscriptionsManager",
            Permission::Write,
        );

        let account = create_subscription_account(
            account_id,
            tenant_id,
            Some(VerboseStatus::Verified),
        );

        let guest_user_on_account = create_guest_user_on_account(
            guest_user_id,
            account_id,
            vec![],
            vec![],
        );

        let account_fetching = MockAccountFetching::with_account(account);
        let guest_user_fetching =
            MockGuestUserOnAccountFetching::with_single_record(
                guest_user_on_account,
            );
        let guest_user_updating = MockGuestUserOnAccountUpdating::with_error();

        let account_fetching_repo =
            Box::new(&account_fetching as &dyn AccountFetching);
        let guest_user_fetching_repo =
            Box::new(&guest_user_fetching as &dyn GuestUserOnAccountFetching);
        let guest_user_updating_repo =
            Box::new(&guest_user_updating as &dyn GuestUserOnAccountUpdating);

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            replacing(vec!["flag1".to_string()], vec![]),
            account_fetching_repo,
            guest_user_fetching_repo,
            guest_user_updating_repo,
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.msg().contains("Update failed"));
    }

    // ? -----------------------------------------------------------------------
    // ? Addressing one guest by email and flag validation
    // ? -----------------------------------------------------------------------

    fn subscriptions_manager_on(tenant_id: Uuid, account_id: Uuid) -> Profile {
        create_profile_with_permissions(
            tenant_id,
            account_id,
            Uuid::new_v4(),
            "SubscriptionsManager",
            Permission::Write,
        )
    }

    async fn update_with_email(
        guest_fetching: &MockGuestUserOnAccountFetching,
        subjects: &MockProfileSubjectsFetching,
        guest_email: Option<&str>,
        permit_flags: Vec<String>,
    ) -> Result<GuestFlagsUpdate, MappedErrors> {
        let tenant_id = Uuid::new_v4();
        let account_id = guest_fetching
            .records
            .first()
            .map(|record| record.account_id)
            .unwrap_or_else(Uuid::new_v4);

        let account_fetching =
            MockAccountFetching::with_account(create_subscription_account(
                account_id,
                tenant_id,
                Some(VerboseStatus::Verified),
            ));
        let guest_updating = MockGuestUserOnAccountUpdating::new();

        update_flags_from_subscription_account(
            subscriptions_manager_on(tenant_id, account_id),
            tenant_id,
            Uuid::new_v4(),
            account_id,
            guest_email.map(|email| Email::from_string(email.into()).unwrap()),
            replacing(permit_flags, vec![]),
            Box::new(&account_fetching as &dyn AccountFetching),
            Box::new(guest_fetching as &dyn GuestUserOnAccountFetching),
            Box::new(&guest_updating as &dyn GuestUserOnAccountUpdating),
            Box::new(subjects as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await
    }

    fn two_guests_of_one_role() -> (Uuid, MockGuestUserOnAccountFetching) {
        let account_id = Uuid::new_v4();
        let guest_01 = create_guest_user_on_account(
            Uuid::new_v4(),
            account_id,
            vec![],
            vec![],
        );
        let guest_02 = create_guest_user_on_account(
            Uuid::new_v4(),
            account_id,
            vec![],
            vec![],
        );
        let guest_02_id = guest_02.guest_user_id;

        let fetching =
            MockGuestUserOnAccountFetching::with_guests_by_email(vec![
                ("guest-01@example.com", guest_01),
                ("guest-02@example.com", guest_02),
            ]);

        (guest_02_id, fetching)
    }

    #[tokio::test]
    async fn test_update_flags_by_email_updates_only_that_guest(
    ) -> Result<(), MappedErrors> {
        let (guest_02_id, fetching) = two_guests_of_one_role();

        let subjects = MockProfileSubjectsFetching::new();

        let response = update_with_email(
            &fetching,
            &subjects,
            Some("Guest-02@Example.com"),
            vec!["feature-01".to_string()],
        )
        .await?;

        assert!(response.changed);
        assert_eq!(response.guest_email, "guest-02@example.com");
        assert!(subjects.calls().is_empty());
        let updated = response.guest;
        assert_eq!(updated.guest_user_id, guest_02_id);
        assert_eq!(updated.permit_flags, vec!["feature-01"]);

        Ok(())
    }

    #[tokio::test]
    async fn test_update_flags_by_email_not_found() {
        let (_, fetching) = two_guests_of_one_role();

        let error = update_with_email(
            &fetching,
            &MockProfileSubjectsFetching::new(),
            Some("guest-03@example.com"),
            vec![],
        )
        .await
        .unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00018.as_str()));
        assert!(error.msg().contains("No guest"));
        assert!(!error.msg().contains("guest-03@example.com"));
    }

    #[tokio::test]
    async fn test_update_flags_without_email_on_several_guests_asks_for_email()
    {
        let (_, fetching) = two_guests_of_one_role();

        let error = update_with_email(
            &fetching,
            &MockProfileSubjectsFetching::new(),
            None,
            vec![],
        )
        .await
        .unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00018.as_str()));
        assert!(error.msg().contains("pass `email` to choose one"));
    }

    #[tokio::test]
    async fn test_update_flags_without_email_on_single_guest(
    ) -> Result<(), MappedErrors> {
        let account_id = Uuid::new_v4();
        let guest = create_guest_user_on_account(
            Uuid::new_v4(),
            account_id,
            vec![],
            vec![],
        );
        let guest_id = guest.guest_user_id;
        let fetching =
            MockGuestUserOnAccountFetching::with_single_record(guest);

        let subjects = MockProfileSubjectsFetching::new();

        let response = update_with_email(
            &fetching,
            &subjects,
            None,
            vec!["alpha".to_string()],
        )
        .await?;

        assert!(response.changed);
        assert_eq!(response.guest_email, "guest-01@example.com");
        assert_eq!(subjects.calls(), vec![guest_id]);
        let updated = response.guest;
        assert_eq!(updated.guest_user_id, guest_id);
        assert_eq!(updated.permit_flags, vec!["alpha"]);

        Ok(())
    }

    #[tokio::test]
    async fn test_update_flags_without_email_refuses_a_guest_without_email() {
        let tenant_id = Uuid::new_v4();
        let guest = create_guest_user_on_account(
            Uuid::new_v4(),
            Uuid::new_v4(),
            vec![],
            vec![],
        );
        let account_id = guest.account_id;
        let fetching =
            MockGuestUserOnAccountFetching::with_single_record(guest);
        let account_fetching =
            MockAccountFetching::with_account(create_subscription_account(
                account_id,
                tenant_id,
                Some(VerboseStatus::Verified),
            ));
        let guest_updating = MockGuestUserOnAccountUpdating::new();

        let error = update_flags_from_subscription_account(
            subscriptions_manager_on(tenant_id, account_id),
            tenant_id,
            Uuid::new_v4(),
            account_id,
            None,
            replacing(vec!["alpha".to_string()], vec![]),
            Box::new(&account_fetching as &dyn AccountFetching),
            Box::new(&fetching as &dyn GuestUserOnAccountFetching),
            Box::new(&guest_updating as &dyn GuestUserOnAccountUpdating),
            Box::new(&MockProfileSubjectsFetching::missing()
                as &dyn ProfileSubjectsFetching),
            Box::new(&RecordedAuditEvents::default()
                as &dyn ResourceAuditLogRegistration),
        )
        .await
        .unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00018.as_str()));
        assert!(guest_updating.calls().is_empty());
    }

    #[tokio::test]
    async fn test_update_flags_refuses_invalid_flags_before_any_repository_call(
    ) {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let repositories = UnreachableRepositories;

        for (permit_flags, deny_flags) in [
            (vec!["a,b".to_string()], vec![]),
            (vec!["alpha".to_string()], vec!["Beta".to_string()]),
        ] {
            let error = update_flags_from_subscription_account(
                subscriptions_manager_on(tenant_id, account_id),
                tenant_id,
                Uuid::new_v4(),
                account_id,
                Some(
                    Email::from_string("guest-01@example.com".into()).unwrap(),
                ),
                replacing(permit_flags, deny_flags),
                Box::new(&repositories as &dyn AccountFetching),
                Box::new(&repositories as &dyn GuestUserOnAccountFetching),
                Box::new(&repositories as &dyn GuestUserOnAccountUpdating),
                Box::new(&repositories as &dyn ProfileSubjectsFetching),
                Box::new(&repositories as &dyn ResourceAuditLogRegistration),
            )
            .await
            .unwrap_err();

            assert!(error.has_str_code(NativeErrorCodes::MYC00045.as_str()));
        }
    }

    #[tokio::test]
    async fn test_update_flags_unauthorised_caller_with_invalid_flags_gets_privilege_error(
    ) {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let repositories = UnreachableRepositories;
        let read_only_profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            Uuid::new_v4(),
            "SubscriptionsManager",
            Permission::Read,
        );

        let error = update_flags_from_subscription_account(
            read_only_profile,
            tenant_id,
            Uuid::new_v4(),
            account_id,
            None,
            replacing(vec!["a,b".to_string()], vec![]),
            Box::new(&repositories as &dyn AccountFetching),
            Box::new(&repositories as &dyn GuestUserOnAccountFetching),
            Box::new(&repositories as &dyn GuestUserOnAccountUpdating),
            Box::new(&repositories as &dyn ProfileSubjectsFetching),
            Box::new(&repositories as &dyn ResourceAuditLogRegistration),
        )
        .await
        .unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00019.as_str()));
        assert!(!error.has_str_code(NativeErrorCodes::MYC00045.as_str()));
    }

    // ? -----------------------------------------------------------------------
    // ? Partial changes and no-op updates
    // ? -----------------------------------------------------------------------

    struct SingleGuestUpdate {
        actor_id: Uuid,
        tenant_id: Uuid,
        guest_role_id: Uuid,
        guest_user_id: Uuid,
        account_id: Uuid,
        result: Result<GuestFlagsUpdate, MappedErrors>,
    }

    async fn update_single_guest(
        guest_updating: &MockGuestUserOnAccountUpdating,
        flags_change_request: GuestFlagsChangeRequest,
        audit: &RecordedAuditEvents,
    ) -> SingleGuestUpdate {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let guest_user_id = Uuid::new_v4();
        let guest_role_id = Uuid::new_v4();
        let mut profile = subscriptions_manager_on(tenant_id, account_id);
        profile.acc_id = Uuid::new_v4();
        let actor_id = profile.acc_id;

        let account_fetching =
            MockAccountFetching::with_account(create_subscription_account(
                account_id,
                tenant_id,
                Some(VerboseStatus::Verified),
            ));
        let guest_fetching = MockGuestUserOnAccountFetching::with_single_record(
            create_guest_user_on_account(
                guest_user_id,
                account_id,
                guest_updating.current_flags.permit.clone(),
                guest_updating.current_flags.deny.clone(),
            ),
        );

        let result = update_flags_from_subscription_account(
            profile,
            tenant_id,
            guest_role_id,
            account_id,
            None,
            flags_change_request,
            Box::new(&account_fetching as &dyn AccountFetching),
            Box::new(&guest_fetching as &dyn GuestUserOnAccountFetching),
            Box::new(guest_updating as &dyn GuestUserOnAccountUpdating),
            Box::new(&MockProfileSubjectsFetching::new()
                as &dyn ProfileSubjectsFetching),
            Box::new(audit as &dyn ResourceAuditLogRegistration),
        )
        .await;

        SingleGuestUpdate {
            actor_id,
            tenant_id,
            guest_role_id,
            guest_user_id,
            account_id,
            result,
        }
    }

    fn adding_permit_flags(values: &[&str]) -> GuestFlagsChangeRequest {
        GuestFlagsChangeRequest {
            add: RequestedGuestFlags {
                permit: Some(
                    values.iter().map(|value| value.to_string()).collect(),
                ),
                deny: None,
            },
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn test_update_flags_partial_add_calls_change_flags_with_partial(
    ) -> Result<(), MappedErrors> {
        let guest_updating =
            MockGuestUserOnAccountUpdating::with_current_flags(GuestFlags {
                permit: vec!["alpha".to_string()],
                deny: vec!["beta".to_string()],
            });

        let update = update_single_guest(
            &guest_updating,
            adding_permit_flags(&["gamma", "alpha"]),
            &RecordedAuditEvents::default(),
        )
        .await;
        let response = update.result?;

        assert_eq!(
            guest_updating.calls(),
            vec![(
                update.guest_user_id,
                update.account_id,
                GuestFlagsChange::Partial {
                    add: GuestFlags {
                        permit: vec!["gamma".to_string(), "alpha".to_string()],
                        deny: vec![],
                    },
                    remove: GuestFlags::default(),
                },
            )]
        );
        assert!(response.changed);
        assert_eq!(response.guest.permit_flags, vec!["alpha", "gamma"]);
        assert_eq!(response.guest.deny_flags, vec!["beta"]);

        Ok(())
    }

    #[tokio::test]
    async fn test_update_flags_no_op_succeeds_unchanged(
    ) -> Result<(), MappedErrors> {
        let guest_updating =
            MockGuestUserOnAccountUpdating::with_current_flags(GuestFlags {
                permit: vec!["alpha".to_string()],
                deny: vec![],
            });
        let removing_absent_flag = GuestFlagsChangeRequest {
            remove: RequestedGuestFlags {
                permit: Some(vec!["zzz".to_string()]),
                deny: None,
            },
            ..Default::default()
        };

        let audit = RecordedAuditEvents::default();

        let response =
            update_single_guest(&guest_updating, removing_absent_flag, &audit)
                .await
                .result?;

        assert!(!response.changed);
        assert_eq!(response.guest.permit_flags, vec!["alpha"]);
        assert!(response.guest.deny_flags.is_empty());
        assert!(audit.events().is_empty());

        Ok(())
    }

    // ? -----------------------------------------------------------------------
    // ? Audit trail
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_update_flags_records_one_audit_event_with_the_diff(
    ) -> Result<(), MappedErrors> {
        let guest_updating =
            MockGuestUserOnAccountUpdating::with_current_flags(GuestFlags {
                permit: vec!["alpha".to_string(), "beta".to_string()],
                deny: vec!["gamma".to_string()],
            });
        let audit = RecordedAuditEvents::default();

        let update = update_single_guest(
            &guest_updating,
            replacing(
                vec!["beta".to_string(), "delta".to_string()],
                vec!["alpha".to_string()],
            ),
            &audit,
        )
        .await;
        update.result?;

        let events = audit.events();
        assert_eq!(events.len(), 1);

        let event = &events[0];
        assert_eq!(event.resource_type, ResourceAuditResourceType::Account);
        assert_eq!(event.resource_id, update.account_id);
        assert_eq!(event.tenant_id, Some(update.tenant_id));
        assert_eq!(event.event, ResourceAuditEventKind::Updated);
        assert_eq!(event.performed_by.id, Some(update.actor_id));
        assert_ne!(update.actor_id, update.account_id);
        assert_eq!(
            event.metadata,
            serde_json::json!({
                "action": "update_guest_flags",
                "guestUserId": update.guest_user_id,
                "guestRoleId": update.guest_role_id,
                "added": { "permit": ["delta"], "deny": ["alpha"] },
                "removed": { "permit": ["alpha"], "deny": ["gamma"] },
            })
        );

        Ok(())
    }

    #[tokio::test]
    async fn test_update_flags_records_no_audit_event_on_a_failed_write() {
        let audit = RecordedAuditEvents::default();

        let update = update_single_guest(
            &MockGuestUserOnAccountUpdating::with_error(),
            adding_permit_flags(&["alpha"]),
            &audit,
        )
        .await;

        assert!(update.result.is_err());
        assert!(audit.events().is_empty());
    }

    // ? -----------------------------------------------------------------------
    // ? ifMatch precondition
    // ? -----------------------------------------------------------------------

    fn current_alpha_flags() -> GuestFlags {
        GuestFlags {
            permit: vec!["alpha".to_string()],
            deny: vec!["beta".to_string()],
        }
    }

    fn replacing_if_match(if_match: Option<String>) -> GuestFlagsChangeRequest {
        GuestFlagsChangeRequest {
            if_match,
            ..replacing(vec!["gamma".to_string()], vec![])
        }
    }

    #[tokio::test]
    async fn test_update_flags_stale_if_match_is_refused_with_myc00049() {
        let guest_updating = MockGuestUserOnAccountUpdating::with_current_flags(
            current_alpha_flags(),
        );
        let audit = RecordedAuditEvents::default();

        let update = update_single_guest(
            &guest_updating,
            replacing_if_match(Some("stale".to_string())),
            &audit,
        )
        .await;

        let error = update.result.unwrap_err();
        assert!(error.has_str_code(NativeErrorCodes::MYC00049.as_str()));
        assert!(guest_updating.calls().is_empty());
        assert_eq!(
            guest_updating.expected_etags(),
            vec![Some(GuestFlagsEtag::from_client("stale"))]
        );
        assert!(audit.events().is_empty());
    }

    #[tokio::test]
    async fn test_update_flags_matching_if_match_is_applied(
    ) -> Result<(), MappedErrors> {
        let guest_updating = MockGuestUserOnAccountUpdating::with_current_flags(
            current_alpha_flags(),
        );
        let etag = GuestFlagsEtag::of(&current_alpha_flags());
        let audit = RecordedAuditEvents::default();

        let response = update_single_guest(
            &guest_updating,
            replacing_if_match(Some(etag.as_str().to_string())),
            &audit,
        )
        .await
        .result?;

        assert!(response.changed);
        assert_eq!(response.guest.permit_flags, vec!["gamma"]);
        assert_eq!(guest_updating.expected_etags(), vec![Some(etag)]);
        assert_eq!(audit.events().len(), 1);

        Ok(())
    }

    #[tokio::test]
    async fn test_update_flags_matching_if_match_on_a_no_op_succeeds(
    ) -> Result<(), MappedErrors> {
        let guest_updating = MockGuestUserOnAccountUpdating::with_current_flags(
            current_alpha_flags(),
        );
        let etag = GuestFlagsEtag::of(&current_alpha_flags());
        let request = GuestFlagsChangeRequest {
            if_match: Some(etag.as_str().to_string()),
            ..replacing(vec!["alpha".to_string()], vec!["beta".to_string()])
        };

        let response = update_single_guest(
            &guest_updating,
            request,
            &RecordedAuditEvents::default(),
        )
        .await
        .result?;

        assert!(!response.changed);

        Ok(())
    }

    #[tokio::test]
    async fn test_update_flags_without_if_match_has_no_precondition(
    ) -> Result<(), MappedErrors> {
        let guest_updating = MockGuestUserOnAccountUpdating::with_current_flags(
            current_alpha_flags(),
        );

        let response = update_single_guest(
            &guest_updating,
            replacing_if_match(None),
            &RecordedAuditEvents::default(),
        )
        .await
        .result?;

        assert!(response.changed);
        assert_eq!(guest_updating.expected_etags(), vec![None]);

        Ok(())
    }

    #[tokio::test]
    async fn test_update_flags_refuses_mixed_forms_before_any_repository_call()
    {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let repositories = UnreachableRepositories;
        let mut mixed = adding_permit_flags(&["alpha"]);
        mixed.replace.deny = Some(vec![]);

        let error = update_flags_from_subscription_account(
            subscriptions_manager_on(tenant_id, account_id),
            tenant_id,
            Uuid::new_v4(),
            account_id,
            None,
            mixed,
            Box::new(&repositories as &dyn AccountFetching),
            Box::new(&repositories as &dyn GuestUserOnAccountFetching),
            Box::new(&repositories as &dyn GuestUserOnAccountUpdating),
            Box::new(&repositories as &dyn ProfileSubjectsFetching),
            Box::new(&repositories as &dyn ResourceAuditLogRegistration),
        )
        .await
        .unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00048.as_str()));
    }

    #[tokio::test]
    async fn test_update_flags_unauthorised_caller_with_mixed_forms_gets_privilege_error(
    ) {
        let tenant_id = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let repositories = UnreachableRepositories;
        let read_only_profile = create_profile_with_permissions(
            tenant_id,
            account_id,
            Uuid::new_v4(),
            "SubscriptionsManager",
            Permission::Read,
        );
        let mut mixed = adding_permit_flags(&["alpha"]);
        mixed.replace.permit = Some(vec!["beta".to_string()]);

        let error = update_flags_from_subscription_account(
            read_only_profile,
            tenant_id,
            Uuid::new_v4(),
            account_id,
            None,
            mixed,
            Box::new(&repositories as &dyn AccountFetching),
            Box::new(&repositories as &dyn GuestUserOnAccountFetching),
            Box::new(&repositories as &dyn GuestUserOnAccountUpdating),
            Box::new(&repositories as &dyn ProfileSubjectsFetching),
            Box::new(&repositories as &dyn ResourceAuditLogRegistration),
        )
        .await
        .unwrap_err();

        assert!(error.has_str_code(NativeErrorCodes::MYC00019.as_str()));
        assert!(!error.has_str_code(NativeErrorCodes::MYC00048.as_str()));
    }
}
