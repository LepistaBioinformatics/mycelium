use crate::federation::{
    describe_this_instance, role_catalog_published, PreparedFederation,
};

use actix_web::{web, HttpResponse};
use myc_core::{
    domain::entities::InstanceSettingsFetching,
    use_cases::federation::is_federation_enabled,
};
use myc_http_tools::settings::INSTANCE_SELF_DESCRIPTION_PATH;

// ? ---------------------------------------------------------------------------
// ? Configure application
// ? ---------------------------------------------------------------------------

pub fn configure(config: &mut web::ServiceConfig) {
    config.route(
        INSTANCE_SELF_DESCRIPTION_PATH,
        web::get().to(get_instance_self_description),
    );
}

// ? ---------------------------------------------------------------------------
// ? Define API paths
// ? ---------------------------------------------------------------------------

/// The public self-description of this instance
///
/// Instance id, display name, canonical base URL, gateway version, supported
/// assertion kinds and every valid federation public key. Public and
/// unauthenticated by design, like `/app-config`; never private material.
/// `404` when `[core.federation]` is absent or federation is switched off.
///
#[tracing::instrument(name = "get_instance_self_description", skip_all)]
pub async fn get_instance_self_description(
    prepared: web::Data<Option<PreparedFederation>>,
    instance_settings: web::Data<dyn InstanceSettingsFetching>,
) -> HttpResponse {
    let Some(prepared) = prepared.get_ref() else {
        return HttpResponse::NotFound().finish();
    };

    match is_federation_enabled(Box::new(instance_settings.get_ref())).await {
        Ok(true) => {}
        Ok(false) => return HttpResponse::NotFound().finish(),
        Err(err) => {
            tracing::error!(%err, "federation switch unreadable");
            return HttpResponse::InternalServerError().finish();
        }
    }

    let published = role_catalog_published(instance_settings.get_ref()).await;

    HttpResponse::Ok().json(describe_this_instance(prepared, published))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::federation::federation_signing_for_tests;

    use actix_web::{dev::ServiceResponse, http::StatusCode, test, App};
    use async_trait::async_trait;
    use chrono::Local;
    use myc_core::{
        domain::dtos::{
            instance_settings::InstanceSetting,
            profile_signature::PostQuantumSignatureMode,
        },
        models::FederationConfig,
    };
    use mycelium_base::{
        entities::FetchResponseKind, utils::errors::MappedErrors,
    };
    use serde_json::Value;
    use std::sync::Arc;
    use uuid::Uuid;

    struct Switch(Option<bool>);

    #[async_trait]
    impl InstanceSettingsFetching for Switch {
        async fn get(
            &self,
            key: String,
        ) -> Result<FetchResponseKind<InstanceSetting, ()>, MappedErrors>
        {
            Ok(match self.0 {
                None => FetchResponseKind::NotFound(None),
                Some(on) => FetchResponseKind::Found(InstanceSetting {
                    key,
                    value: serde_json::json!(on),
                    created_by: None,
                    updated_by: None,
                    created: Local::now(),
                    updated: None,
                }),
            })
        }
    }

    fn prepared() -> PreparedFederation {
        prepared_signing_in(PostQuantumSignatureMode::Off)
    }

    fn prepared_signing_in(
        mode: PostQuantumSignatureMode,
    ) -> PreparedFederation {
        PreparedFederation {
            config: serde_json::from_value::<FederationConfig>(
                serde_json::json!({
                    "displayName": "Instance 01",
                    "baseUrl": "https://myc-01.example.com",
                }),
            )
            .unwrap(),
            instance_id: Uuid::new_v4(),
            signing: federation_signing_for_tests(b"test-only-secret", mode),
        }
    }

    async fn call(
        prepared: Option<PreparedFederation>,
        switch: Option<bool>,
    ) -> ServiceResponse {
        let instance_settings: Arc<dyn InstanceSettingsFetching> =
            Arc::new(Switch(switch));
        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(prepared))
                .app_data(web::Data::from(instance_settings))
                .configure(configure),
        )
        .await;
        let request =
            test::TestRequest::get().uri(INSTANCE_SELF_DESCRIPTION_PATH);

        test::call_service(&app, request.to_request()).await
    }

    #[actix_web::test]
    async fn serves_the_document_when_enabled_without_credentials() {
        let prepared = prepared();
        let response = call(Some(prepared.clone()), Some(true)).await;

        assert_eq!(response.status(), StatusCode::OK);

        let document: Value = test::read_body_json(response).await;
        assert_eq!(document["instanceId"], prepared.instance_id.to_string());
        assert_eq!(document["baseUrl"], "https://myc-01.example.com");
        assert_eq!(document["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(document["keys"][0]["kid"], "1");
        assert_eq!(
            document["keys"][0]["x"],
            prepared.signing.public_keys[0].x()
        );
        assert!(document["keys"][0].get("d").is_none());
        assert_eq!(document["keys"].as_array().unwrap().len(), 1);
    }

    #[actix_web::test]
    async fn dual_serves_the_ml_dsa_key_beside_the_ed25519_one() {
        let prepared = prepared_signing_in(PostQuantumSignatureMode::Dual);
        let response = call(Some(prepared.clone()), Some(true)).await;

        assert_eq!(response.status(), StatusCode::OK);

        let document: Value = test::read_body_json(response).await;
        let keys = document["keys"].as_array().unwrap();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0]["x"], prepared.signing.public_keys[0].x());
        assert_eq!(keys[1]["kty"], "AKP");
        assert_eq!(keys[1]["alg"], "ML-DSA-65");
        assert_eq!(keys[1]["kid"], "1");
        assert_eq!(keys[1]["pub"].as_str().unwrap().len(), 2603);
        assert!(keys[1].get("priv").is_none());
    }

    #[actix_web::test]
    async fn not_found_when_switched_off() {
        for switch in [None, Some(false)] {
            let response = call(Some(prepared()), switch).await;

            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
    }

    #[actix_web::test]
    async fn not_found_without_the_config_section() {
        let response = call(None, Some(true)).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
