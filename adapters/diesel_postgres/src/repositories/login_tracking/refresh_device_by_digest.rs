use crate::{
    models::known_device::KnownDeviceRow,
    schema::known_device as known_device_model,
};

use diesel::{
    prelude::*,
    upsert::{excluded, DecoratableTarget},
    PgConnection,
};

/// Insert the device, or refresh the user's row with the same cookie digest
///
/// The conflict target carries the predicate of the partial unique index
/// `known_device_user_digest_idx`; without it Postgres finds no matching
/// index. The refresh keeps `id`, `channel` and `first_seen_at`.
pub(super) fn refresh_device_by_digest(
    conn: &mut PgConnection,
    row: &KnownDeviceRow,
) -> QueryResult<KnownDeviceRow> {
    diesel::insert_into(known_device_model::table)
        .values(row)
        .on_conflict((
            known_device_model::user_id,
            known_device_model::device_id_digest,
        ))
        .filter_target(known_device_model::device_id_digest.is_not_null())
        .do_update()
        .set((
            known_device_model::fingerprint
                .eq(excluded(known_device_model::fingerprint)),
            known_device_model::last_seen_at
                .eq(excluded(known_device_model::last_seen_at)),
            known_device_model::last_country_code
                .eq(excluded(known_device_model::last_country_code)),
        ))
        .returning(KnownDeviceRow::as_returning())
        .get_result(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    use chrono::Utc;
    use diesel::{debug_query, pg::Pg};
    use uuid::Uuid;

    #[test]
    fn conflict_target_carries_the_partial_index_predicate() {
        let row = KnownDeviceRow {
            id: Uuid::nil(),
            user_id: Uuid::nil(),
            device_id_digest: Some("digest-01".into()),
            fingerprint: "chrome/windows".into(),
            channel: "hostedLogin".into(),
            first_seen_at: Utc::now(),
            last_seen_at: Utc::now(),
            last_country_code: None,
        };

        let query = diesel::insert_into(known_device_model::table)
            .values(&row)
            .on_conflict((
                known_device_model::user_id,
                known_device_model::device_id_digest,
            ))
            .filter_target(known_device_model::device_id_digest.is_not_null())
            .do_update()
            .set(
                known_device_model::fingerprint
                    .eq(excluded(known_device_model::fingerprint)),
            );

        let sql = debug_query::<Pg, _>(&query).to_string();

        assert!(sql.contains(
            "ON CONFLICT (\"user_id\", \"device_id_digest\") WHERE \
             (\"known_device\".\"device_id_digest\" IS NOT NULL)"
        ));
    }
}
