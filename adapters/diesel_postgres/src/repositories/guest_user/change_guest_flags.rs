use crate::{
    models::guest_user_on_account::GuestUserOnAccount as GuestUserOnAccountModel,
    schema::guest_user_on_account,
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
/// The row is locked with `FOR UPDATE` before the read, so concurrent changes
/// of the same guest are applied one after another and never lose a flag.
/// With `expected_etag`, the lists read under the lock must still have that
/// tag, or nothing is written and `Stale` is returned. Returns `None` when the
/// guest is not on the account. An empty list is stored as `NULL`.
pub(super) fn change_guest_flags(
    conn: &mut PgConnection,
    guest_user_id: Uuid,
    account_id: Uuid,
    change: &GuestFlagsChange,
    expected_etag: Option<&GuestFlagsEtag>,
) -> Result<Option<GuestFlagsRow>, Error> {
    conn.transaction(|conn| {
        let guest_on_account = guest_user_on_account::table.filter(
            guest_user_on_account::guest_user_id
                .eq(guest_user_id)
                .and(guest_user_on_account::account_id.eq(account_id)),
        );

        let Some(current_row) = guest_on_account
            .select(GuestUserOnAccountModel::as_select())
            .for_update()
            .first::<GuestUserOnAccountModel>(conn)
            .optional()?
        else {
            return Ok(None);
        };

        let current = GuestFlags {
            permit: current_row.permit_flags.clone().unwrap_or_default(),
            deny: current_row.deny_flags.clone().unwrap_or_default(),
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
                    .eq(stored_list(changed.permit)),
                guest_user_on_account::deny_flags.eq(stored_list(changed.deny)),
            ))
            .get_result::<GuestUserOnAccountModel>(conn)?;

        Ok(Some(GuestFlagsRow::Written {
            previous: current,
            updated,
        }))
    })
}

fn stored_list(flags: Vec<String>) -> Option<Vec<String>> {
    if flags.is_empty() {
        return None;
    }

    Some(flags)
}
