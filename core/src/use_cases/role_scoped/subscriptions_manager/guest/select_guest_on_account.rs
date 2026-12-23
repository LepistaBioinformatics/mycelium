use crate::domain::{
    dtos::{
        email::Email, guest_user_on_account::GuestUserOnAccount,
        native_error_codes::NativeErrorCodes,
    },
    entities::GuestUserOnAccountFetching,
};

use mycelium_base::{
    entities::{FetchManyResponseKind, FetchResponseKind},
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

/// The one guest of a role on an account whose flags are to be replaced
///
/// With `guest_email`, the guest with that email; without it, the only guest
/// of the role. Refused with `MYC00018` when no guest matches, or when the
/// role has several guests and no email chooses one.
pub(super) async fn select_guest_on_account(
    guest_email: Option<Email>,
    guest_role_id: Uuid,
    account_id: Uuid,
    guest_user_on_account_fetching_repo: &dyn GuestUserOnAccountFetching,
) -> Result<GuestUserOnAccount, MappedErrors> {
    let Some(email) = guest_email else {
        let response = guest_user_on_account_fetching_repo
            .list_by_guest_role_id(guest_role_id, account_id)
            .await?;

        return only_guest_of_role(response);
    };

    let redacted_email = email.redacted_email();
    let response = guest_user_on_account_fetching_repo
        .get_by_guest_email(email, guest_role_id, account_id)
        .await?;

    guest_with_email(response, redacted_email)
}

fn guest_with_email(
    response: FetchResponseKind<GuestUserOnAccount, String>,
    redacted_email: String,
) -> Result<GuestUserOnAccount, MappedErrors> {
    match response {
        FetchResponseKind::Found(record) => Ok(record),
        FetchResponseKind::NotFound(_) => use_case_err(format!(
            "No guest {redacted_email} found for the given guest role id and \
             account id."
        ))
        .with_code(NativeErrorCodes::MYC00018)
        .with_exp_true()
        .as_error(),
    }
}

fn only_guest_of_role(
    response: FetchManyResponseKind<GuestUserOnAccount>,
) -> Result<GuestUserOnAccount, MappedErrors> {
    let records = match response {
        FetchManyResponseKind::Found(records) => records,
        FetchManyResponseKind::FoundPaginated { .. } => {
            tracing::error!("Paginated response is not supported on update permit and deny flags to subscription account.");

            return use_case_err("Internal error on update permit and deny flags to subscription account. Contact support.")
                .as_error();
        }
        FetchManyResponseKind::NotFound => vec![],
    };

    if records.len() > 1 {
        return use_case_err(
            "Several guests share this role on the account; pass `email` to \
             choose one.",
        )
        .with_code(NativeErrorCodes::MYC00018)
        .with_exp_true()
        .as_error();
    }

    records.into_iter().next().ok_or_else(|| {
        use_case_err("No guest user on account found for the given guest role id and account id.")
            .with_code(NativeErrorCodes::MYC00018)
            .with_exp_true()
    })
}
