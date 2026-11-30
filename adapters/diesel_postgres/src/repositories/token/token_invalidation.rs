use crate::{
    models::{config::DbPoolProvider, token::Token as TokenModel},
    schema::token as token_model,
};

use async_trait::async_trait;
use diesel::{
    sql_types::Text, Connection, ExpressionMethods, PgConnection, QueryDsl,
    RunQueryDsl,
};
use myc_core::domain::{
    dtos::{
        email::Email, native_error_codes::NativeErrorCodes,
        token::EmailOwnershipTokenMeta,
    },
    entities::TokenInvalidation,
};
use mycelium_base::{
    entities::FetchResponseKind,
    utils::errors::{fetching_err, MappedErrors},
};
use serde_json::{from_value, to_value};
use shaku::Component;
use std::sync::Arc;
use tracing::error;

#[derive(Component)]
#[shaku(interface = TokenInvalidation)]
pub struct TokenInvalidationSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn DbPoolProvider>,
}

#[async_trait]
impl TokenInvalidation for TokenInvalidationSqlDbRepository {
    #[tracing::instrument(
        name = "get_and_invalidate_email_ownership_code",
        skip_all
    )]
    async fn get_and_invalidate_email_ownership_code(
        &self,
        email: &Email,
        code: &str,
    ) -> Result<FetchResponseKind<(), String>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
                .with_code(NativeErrorCodes::MYC00001)
        })?;

        let username = email.username.to_owned();
        let domain = email.domain.to_owned();
        let code_val = code.to_owned();

        let result: Result<bool, diesel::result::Error> =
            conn.transaction(|conn| {
                // ? -----------------------------------------------------------
                // ? Lock the active code records of the email, so concurrent
                // ? guesses queue on the counter. Records still holding a
                // ? legacy display token (token not null) are
                // ? never accepted.
                // ? -----------------------------------------------------------

                let sql = r#"
                    SELECT id, expiration, meta
                    FROM token
                    WHERE meta->>'code' IS NOT NULL
                    AND meta->'email'->>'username' = $1
                    AND meta->'email'->>'domain' = $2
                    AND (meta->>'token') IS NULL
                    AND expiration > now()
                    FOR UPDATE
                    "#;

                let tokens = diesel::sql_query(sql)
                    .bind::<Text, _>(&username)
                    .bind::<Text, _>(&domain)
                    .load::<TokenModel>(conn)
                    .map_err(|e| {
                        error!(
                            "Error fetching email ownership code token: {}",
                            e
                        );
                        diesel::result::Error::RollbackTransaction
                    })?;

                consume_or_penalize_email_ownership_codes(
                    conn, tokens, &code_val,
                )
            });

        match result {
            Ok(true) => Ok(FetchResponseKind::Found(())),
            Ok(false) => Ok(FetchResponseKind::NotFound(Some(
                "Code not found, expired or already used".to_string(),
            ))),
            Err(e) => fetching_err(format!(
                "Unexpected error on fetching email ownership code: {}",
                e
            ))
            .as_error(),
        }
    }
}

// ? ---------------------------------------------------------------------------
// ? Email ownership code check
// ? ---------------------------------------------------------------------------

/// Delete the record holding `code` and return `true`. When no record holds
/// it, count a failed attempt on every record and delete the exhausted ones.
fn consume_or_penalize_email_ownership_codes(
    conn: &mut PgConnection,
    tokens: Vec<TokenModel>,
    code: &str,
) -> Result<bool, diesel::result::Error> {
    let mut records = Vec::with_capacity(tokens.len());

    for token in tokens {
        let meta: EmailOwnershipTokenMeta =
            from_value(token.meta).map_err(|e| {
                error!("Error deserializing email ownership meta: {}", e);
                diesel::result::Error::RollbackTransaction
            })?;

        records.push((token.id, meta));
    }

    if let Some((id, _)) =
        records.iter().find(|(_, meta)| meta.code_matches(code))
    {
        let deleted =
            diesel::delete(token_model::table.find(*id)).execute(conn)?;

        return Ok(deleted > 0);
    }

    for (id, mut meta) in records {
        penalize_email_ownership_record(conn, id, &mut meta)?;
    }

    Ok(false)
}

fn penalize_email_ownership_record(
    conn: &mut PgConnection,
    id: i32,
    meta: &mut EmailOwnershipTokenMeta,
) -> Result<(), diesel::result::Error> {
    if meta.register_failed_attempt() {
        diesel::delete(token_model::table.find(id)).execute(conn)?;
        return Ok(());
    }

    let meta_value = to_value(&*meta).map_err(|e| {
        error!("Error serializing email ownership meta: {}", e);
        diesel::result::Error::RollbackTransaction
    })?;

    diesel::update(token_model::table.find(id))
        .set(token_model::meta.eq(meta_value))
        .execute(conn)?;

    Ok(())
}
