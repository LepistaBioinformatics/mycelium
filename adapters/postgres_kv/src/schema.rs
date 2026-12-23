diesel::table! {
    kv_artifact (key) {
        key -> diesel::sql_types::Text,
        value -> diesel::sql_types::Text,
        expires_at -> diesel::sql_types::Timestamptz,
    }
}

diesel::table! {
    rate_limit_state (key) {
        key -> diesel::sql_types::Text,
        tat_us -> diesel::sql_types::BigInt,
        expires_at -> diesel::sql_types::Timestamptz,
    }
}
