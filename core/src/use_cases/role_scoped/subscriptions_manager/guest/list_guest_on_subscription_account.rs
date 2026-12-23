use mycelium_base::{
    entities::{FetchManyResponseKind, FetchResponseKind},
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

use crate::domain::{
    actors::SystemActor,
    dtos::{
        account_type::AccountType, guest_role::Permission,
        guest_user::GuestUser, native_error_codes::NativeErrorCodes,
        profile::Profile,
    },
    entities::{AccountFetching, GuestUserFetching},
};

/// List guests on subscription account
///
/// Fetch a list of the guest accounts associated with a single subscription
/// account.
#[tracing::instrument(
    name = "list_guest_on_subscription_account",
    fields(profile_id = %profile.acc_id),
    skip_all
)]
pub async fn list_guest_on_subscription_account(
    profile: Profile,
    tenant_id: Uuid,
    account_id: Uuid,
    page_size: Option<i32>,
    skip: Option<i32>,
    account_fetching_repo: Box<&dyn AccountFetching>,
    guest_user_fetching_repo: Box<&dyn GuestUserFetching>,
) -> Result<FetchManyResponseKind<GuestUser>, MappedErrors> {
    // ? -----------------------------------------------------------------------
    // ? Check if the current account has sufficient privileges
    // ? -----------------------------------------------------------------------

    let related_accounts = profile
        .on_tenant(tenant_id)
        .with_system_accounts_access()
        .with_read_access()
        .with_roles(vec![
            SystemActor::TenantManager,
            SystemActor::SubscriptionsManager,
        ])
        .get_related_accounts_or_tenant_wide_permission_or_error(
            tenant_id,
            Permission::Read,
        )?;

    // ? -----------------------------------------------------------------------
    // ? Fetch the target subscription account
    // ? -----------------------------------------------------------------------

    let account = match account_fetching_repo
        .get(account_id, related_accounts)
        .await?
    {
        FetchResponseKind::NotFound(id) => {
            return use_case_err(format!("Invalid account ID: {}", id.unwrap()))
                .with_code(NativeErrorCodes::MYC00013)
                .as_error()
        }
        FetchResponseKind::Found(res) => res,
    };

    // ? -----------------------------------------------------------------------
    // ? Check if the account is a valid subscription account
    // ? -----------------------------------------------------------------------

    match account.account_type {
        AccountType::ActorAssociated { .. }
        | AccountType::TenantManager { .. }
        | AccountType::RoleAssociated { .. }
        | AccountType::Subscription { .. } => (),
        _ => {
            return use_case_err(
                "Operation restricted to subscription, tenant manager, role associated and actor associated accounts.",
            )
            .with_exp_true()
            .with_code(NativeErrorCodes::MYC00019)
            .as_error()
        }
    }

    // ? -----------------------------------------------------------------------
    // ? Fetch guest users
    // ? -----------------------------------------------------------------------

    let guests = guest_user_fetching_repo
        .list(account_id, page_size, skip)
        .await?;

    Ok(with_flags_etags(guests))
}

/// Tag each listed guest's flag lists, so a caller can send `ifMatch` back
fn with_flags_etags(
    guests: FetchManyResponseKind<GuestUser>,
) -> FetchManyResponseKind<GuestUser> {
    match guests {
        FetchManyResponseKind::Found(records) => FetchManyResponseKind::Found(
            records
                .into_iter()
                .map(GuestUser::with_flags_etag)
                .collect(),
        ),
        FetchManyResponseKind::FoundPaginated {
            count,
            skip,
            size,
            records,
        } => FetchManyResponseKind::FoundPaginated {
            count,
            skip,
            size,
            records: records
                .into_iter()
                .map(GuestUser::with_flags_etag)
                .collect(),
        },
        FetchManyResponseKind::NotFound => FetchManyResponseKind::NotFound,
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::{
        email::Email, guest_flags_change::GuestFlags,
        guest_flags_etag::GuestFlagsEtag,
    };

    use mycelium_base::dtos::Parent;

    fn listed_guest(
        permit_flags: Option<Vec<String>>,
        deny_flags: Option<Vec<String>>,
    ) -> GuestUser {
        GuestUser {
            permit_flags,
            deny_flags,
            ..GuestUser::new_unverified(
                Email::from_string("guest@example.com".to_string()).unwrap(),
                Parent::Id(Uuid::new_v4()),
                None,
            )
        }
    }

    fn etags_of(
        guests: FetchManyResponseKind<GuestUser>,
    ) -> Vec<Option<String>> {
        let records = match guests {
            FetchManyResponseKind::Found(records) => records,
            FetchManyResponseKind::FoundPaginated { records, .. } => records,
            FetchManyResponseKind::NotFound => vec![],
        };

        records
            .into_iter()
            .map(|guest| guest.flags_etag.map(|etag| etag.as_str().to_string()))
            .collect()
    }

    #[test]
    fn listed_guests_carry_the_etag_of_their_lists() {
        let permit = vec!["alpha".to_string()];
        let guests = FetchManyResponseKind::FoundPaginated {
            count: 2,
            skip: None,
            size: None,
            records: vec![
                listed_guest(Some(permit.clone()), Some(vec![])),
                listed_guest(Some(vec![]), Some(vec![])),
            ],
        };

        let expected = vec![
            Some(
                GuestFlagsEtag::of(&GuestFlags {
                    permit,
                    deny: vec![],
                })
                .as_str()
                .to_string(),
            ),
            Some(
                GuestFlagsEtag::of(&GuestFlags::default())
                    .as_str()
                    .to_string(),
            ),
        ];

        assert_eq!(etags_of(with_flags_etags(guests)), expected);
    }

    #[test]
    fn guests_without_lists_carry_no_etag() {
        let guests =
            FetchManyResponseKind::Found(vec![listed_guest(None, None)]);

        assert_eq!(etags_of(with_flags_etags(guests)), vec![None]);
    }

    #[test]
    fn the_etag_is_omitted_from_the_json_when_absent() {
        let guest = listed_guest(None, None).with_flags_etag();

        let json = serde_json::to_value(&guest).unwrap();

        assert!(json.get("flagsEtag").is_none());
    }
}
