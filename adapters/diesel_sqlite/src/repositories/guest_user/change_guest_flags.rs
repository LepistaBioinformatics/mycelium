use crate::{
    models::guest_user_on_account::GuestUserOnAccount as GuestUserOnAccountModel,
    schema::guest_user_on_account,
    types::{string_array_from_text, string_array_to_text, uuid_to_text},
};

use diesel::{prelude::*, result::Error};
use myc_core::domain::dtos::{
    guest_flags_change::{GuestFlags, GuestFlagsChange},
    guest_flags_etag::GuestFlagsEtag,
};
use uuid::Uuid;

/// The guest's row after a flags change
pub(super) enum GuestFlagsRow {
    /// The lists changed and were written; `previous` holds the lists read
    /// under the lock
    Written {
        previous: GuestFlags,
        updated: GuestUserOnAccountModel,
    },

    /// The change left the lists as they were; nothing was written
    Unchanged(GuestUserOnAccountModel),

    /// The lists no longer have the expected tag; nothing was written
    Stale,
}

/// Apply a flags change to the guest's row inside one transaction
///
/// `BEGIN IMMEDIATE` takes the single write lock before the read, so
/// concurrent changes of the same guest are applied one after another and
/// never lose a flag. With `expected_etag`, the lists read under the lock
/// must still have that tag, or nothing is written and `Stale` is returned.
/// Returns `None` when the guest is not on the account. An empty list is
/// stored as `NULL`.
pub(super) fn change_guest_flags(
    conn: &mut SqliteConnection,
    guest_user_id: Uuid,
    account_id: Uuid,
    change: &GuestFlagsChange,
    expected_etag: Option<&GuestFlagsEtag>,
) -> Result<Option<GuestFlagsRow>, Error> {
    let guest_user_id = uuid_to_text(&guest_user_id);
    let account_id = uuid_to_text(&account_id);

    conn.immediate_transaction(|conn| {
        let guest_on_account = guest_user_on_account::table.filter(
            guest_user_on_account::guest_user_id
                .eq(&guest_user_id)
                .and(guest_user_on_account::account_id.eq(&account_id)),
        );

        let Some(current_row) = guest_on_account
            .select(GuestUserOnAccountModel::as_select())
            .first::<GuestUserOnAccountModel>(conn)
            .optional()?
        else {
            return Ok(None);
        };

        let current = GuestFlags {
            permit: read_list(current_row.permit_flags.as_deref())?,
            deny: read_list(current_row.deny_flags.as_deref())?,
        };

        if !GuestFlagsEtag::admits(expected_etag, &current) {
            return Ok(Some(GuestFlagsRow::Stale));
        }

        let changed = change.apply_to(&current);

        if changed == current {
            return Ok(Some(GuestFlagsRow::Unchanged(current_row)));
        }

        let updated = diesel::update(guest_on_account)
            .set((
                guest_user_on_account::permit_flags
                    .eq(stored_list(&changed.permit)?),
                guest_user_on_account::deny_flags
                    .eq(stored_list(&changed.deny)?),
            ))
            .returning(GuestUserOnAccountModel::as_returning())
            .get_result::<GuestUserOnAccountModel>(conn)?;

        Ok(Some(GuestFlagsRow::Written {
            previous: current,
            updated,
        }))
    })
}

fn read_list(stored: Option<&str>) -> Result<Vec<String>, Error> {
    let Some(text) = stored else {
        return Ok(vec![]);
    };

    string_array_from_text(text)
        .map_err(|e| Error::DeserializationError(e.to_string().into()))
}

fn stored_list(flags: &[String]) -> Result<Option<String>, Error> {
    if flags.is_empty() {
        return Ok(None);
    }

    string_array_to_text(flags)
        .map(Some)
        .map_err(|e| Error::SerializationError(e.to_string().into()))
}
