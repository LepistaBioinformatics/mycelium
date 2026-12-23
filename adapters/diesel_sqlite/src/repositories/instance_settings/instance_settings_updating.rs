use super::shared::map_instance_settings_row_to_dto;
use crate::{
    config::SqliteDbPoolProvider,
    models::instance_settings::InstanceSettingsRow,
    schema::instance_settings as instance_settings_model,
    types::{json_to_text, naive_timestamp_to_text},
};

use async_trait::async_trait;
use chrono::Local;
use diesel::{prelude::*, upsert::excluded};
use myc_core::domain::{
    dtos::{instance_settings::InstanceSetting, written_by::WrittenBy},
    entities::InstanceSettingsUpdating,
};
use mycelium_base::{
    entities::{FetchManyResponseKind, UpdatingResponseKind},
    utils::errors::{fetching_err, updating_err, MappedErrors},
};
use shaku::Component;
use std::sync::Arc;

#[derive(Component)]
#[shaku(interface = InstanceSettingsUpdating)]
pub struct InstanceSettingsUpdatingSqlDbRepository {
    #[shaku(inject)]
    pub db_config: Arc<dyn SqliteDbPoolProvider>,
}

#[async_trait]
impl InstanceSettingsUpdating for InstanceSettingsUpdatingSqlDbRepository {
    #[tracing::instrument(name = "instance_settings_set", skip_all)]
    async fn set(
        &self,
        key: String,
        value: serde_json::Value,
        updated_by: Option<WrittenBy>,
    ) -> Result<UpdatingResponseKind<InstanceSetting>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            updating_err(format!("Failed to get DB connection: {}", e))
        })?;

        let value_text = json_to_text(&value)?;
        let written_by = updated_by
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| {
                updating_err(format!("Failed to serialize updated_by: {}", e))
            })?;
        let now = naive_timestamp_to_text(&Local::now().naive_utc());

        // A new key records the writer as its creator; an existing key keeps
        // its creator and records the writer and the time of the update.
        let row = diesel::insert_into(instance_settings_model::table)
            .values((
                instance_settings_model::key.eq(&key),
                instance_settings_model::value.eq(&value_text),
                instance_settings_model::created_by.eq(&written_by),
                instance_settings_model::created.eq(&now),
            ))
            .on_conflict(instance_settings_model::key)
            .do_update()
            .set((
                instance_settings_model::value
                    .eq(excluded(instance_settings_model::value)),
                instance_settings_model::updated_by.eq(&written_by),
                instance_settings_model::updated.eq(Some(&now)),
            ))
            .returning(InstanceSettingsRow::as_returning())
            .get_result::<InstanceSettingsRow>(conn)
            .map_err(|e| {
                updating_err(format!(
                    "Unexpected error detected on setting instance settings: {}",
                    e
                ))
            })?;

        Ok(UpdatingResponseKind::Updated(
            map_instance_settings_row_to_dto(row)?,
        ))
    }

    #[tracing::instrument(name = "instance_settings_list", skip_all)]
    async fn list(
        &self,
    ) -> Result<FetchManyResponseKind<InstanceSetting>, MappedErrors> {
        let conn = &mut self.db_config.get_pool().get().map_err(|e| {
            fetching_err(format!("Failed to get DB connection: {}", e))
        })?;

        let records = instance_settings_model::table
            .order(instance_settings_model::key.asc())
            .select(InstanceSettingsRow::as_select())
            .load::<InstanceSettingsRow>(conn)
            .map_err(|e| {
                fetching_err(format!(
                    "Unexpected error detected on listing instance settings: {}",
                    e
                ))
            })?;

        if records.is_empty() {
            return Ok(FetchManyResponseKind::NotFound);
        }

        Ok(FetchManyResponseKind::Found(
            records
                .into_iter()
                .map(map_instance_settings_row_to_dto)
                .collect::<Result<Vec<_>, _>>()?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        repositories::instance_settings::InstanceSettingsFetchingSqlDbRepository,
        test_support::setup_temp_db,
    };
    use myc_core::domain::entities::InstanceSettingsFetching;
    use mycelium_base::entities::FetchResponseKind;
    use uuid::Uuid;

    fn updated(
        response: UpdatingResponseKind<InstanceSetting>,
    ) -> InstanceSetting {
        match response {
            UpdatingResponseKind::Updated(setting) => setting,
            UpdatingResponseKind::NotUpdated(_, reason) => {
                panic!("set was not applied: {reason}")
            }
        }
    }

    fn writer(email: &str) -> WrittenBy {
        WrittenBy::new_from_user_with_email(Uuid::new_v4(), email)
    }

    #[tokio::test]
    async fn set_and_list_round_trip_through_sqlite() -> Result<(), MappedErrors>
    {
        let db = setup_temp_db();
        let updating = InstanceSettingsUpdatingSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let fetching = InstanceSettingsFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        };
        let key = "account.requireVerifiedLicenses".to_string();

        assert!(matches!(
            updating.list().await?,
            FetchManyResponseKind::NotFound
        ));

        // First write creates the row with its writer as creator.
        let first_writer = writer("staff-01@example.com");
        let first = updated(
            updating
                .set(
                    key.clone(),
                    serde_json::json!(false),
                    Some(first_writer.clone()),
                )
                .await?,
        );
        assert_eq!(first.value, serde_json::json!(false));
        assert_eq!(first.created_by, Some(first_writer.clone()));
        assert!(first.updated.is_none());
        assert!(first.updated_by.is_none());

        // Second write replaces the value, keeps the creator, records the
        // update.
        let second_writer = writer("staff-02@example.com");
        let second = updated(
            updating
                .set(
                    key.clone(),
                    serde_json::json!(true),
                    Some(second_writer.clone()),
                )
                .await?,
        );
        assert_eq!(second.value, serde_json::json!(true));
        assert_eq!(second.created, first.created);
        assert_eq!(second.created_by, Some(first_writer));
        assert_eq!(second.updated_by, Some(second_writer));
        assert!(second.updated.is_some());

        // The fetching repository sees the stored value.
        let FetchResponseKind::Found(found) = fetching.get(key.clone()).await?
        else {
            panic!("the key just set must be found");
        };
        assert_eq!(found.value, serde_json::json!(true));

        // List returns every key, ordered.
        updating
            .set("another.setting".to_string(), serde_json::json!({}), None)
            .await?;
        let FetchManyResponseKind::Found(settings) = updating.list().await?
        else {
            panic!("list must find the keys just set");
        };
        let keys: Vec<&str> = settings
            .iter()
            .map(|setting| setting.key.as_str())
            .collect();
        assert_eq!(keys, vec![key.as_str(), "another.setting"]);

        Ok(())
    }
}
