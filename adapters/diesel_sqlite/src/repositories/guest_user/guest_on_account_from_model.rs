use crate::{
    models::guest_user_on_account::GuestUserOnAccount as GuestUserOnAccountModel,
    types::{
        naive_timestamp_from_text, string_array_from_text, uuid_from_text,
    },
};

use chrono::Local;
use myc_core::domain::dtos::guest_user_on_account::GuestUserOnAccount;
use mycelium_base::utils::errors::{updating_err, MappedErrors};

/// Map a stored guest-on-account row to its DTO; `NULL` lists become empty
pub(super) fn guest_on_account_from_model(
    model: GuestUserOnAccountModel,
) -> Result<GuestUserOnAccount, MappedErrors> {
    let created = naive_timestamp_from_text(&model.created)?;

    let Some(created) = created.and_local_timezone(Local).single() else {
        return updating_err(format!(
            "Ambiguous creation time of guest user on account: {created}"
        ))
        .as_error();
    };

    Ok(GuestUserOnAccount {
        guest_user_id: uuid_from_text(&model.guest_user_id)?,
        account_id: uuid_from_text(&model.account_id)?,
        created,
        permit_flags: list_from_text(model.permit_flags)?,
        deny_flags: list_from_text(model.deny_flags)?,
    })
}

fn list_from_text(stored: Option<String>) -> Result<Vec<String>, MappedErrors> {
    match stored {
        Some(text) => string_array_from_text(&text),
        None => Ok(vec![]),
    }
}
