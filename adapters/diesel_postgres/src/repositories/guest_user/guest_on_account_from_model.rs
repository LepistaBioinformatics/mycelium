use crate::models::guest_user_on_account::GuestUserOnAccount as GuestUserOnAccountModel;

use chrono::Local;
use myc_core::domain::dtos::guest_user_on_account::GuestUserOnAccount;
use mycelium_base::utils::errors::{updating_err, MappedErrors};

/// Map a stored guest-on-account row to its DTO; `NULL` lists become empty
pub(super) fn guest_on_account_from_model(
    model: GuestUserOnAccountModel,
) -> Result<GuestUserOnAccount, MappedErrors> {
    let Some(created) = model.created.and_local_timezone(Local).single() else {
        return updating_err(format!(
            "Ambiguous creation time of guest user on account: {}",
            model.created
        ))
        .as_error();
    };

    Ok(GuestUserOnAccount {
        guest_user_id: model.guest_user_id,
        account_id: model.account_id,
        created,
        permit_flags: model.permit_flags.unwrap_or_default(),
        deny_flags: model.deny_flags.unwrap_or_default(),
    })
}
