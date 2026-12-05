use super::{KeySetRefetchThrottle, ProviderKeySet};
use crate::models::{
    active_backend_modules::KVAppModule, api_config::ApiConfig,
};

use actix_web::{web, HttpRequest};
use base64::{engine::general_purpose::STANDARD, Engine};
use myc_core::domain::entities::{KVArtifactRead, KVArtifactWrite};
use myc_http_tools::responses::GatewayError;
use mycelium_base::entities::FetchResponseKind;
use shaku::HasComponent;
use std::{sync::LazyLock, time::Duration};

/// Largest provider JWKS document accepted, in bytes
pub(crate) const PROVIDER_JWKS_MAX_BYTES: usize = 512 * 1024;

/// Upper bound of one JWKS download, connection and body included
const PROVIDER_JWKS_FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// How often one provider's key set may be fetched again because a token
/// named an unknown `kid`
const KEY_SET_REFETCH_WINDOW: Duration = Duration::from_secs(60);

/// Cache lifetime when the configuration gives none, in seconds
const DEFAULT_KEY_SET_TTL_SECS: u64 = 60;

static KEY_SET_REFETCH_THROTTLE: LazyLock<KeySetRefetchThrottle> =
    LazyLock::new(KeySetRefetchThrottle::default);

/// The provider's key set: from the cache when it holds a usable document,
/// otherwise from the provider
#[tracing::instrument(name = "fetch_provider_key_set", skip_all)]
pub(crate) async fn fetch_provider_key_set(
    jwks_uri: &str,
    req: &HttpRequest,
) -> Result<ProviderKeySet, GatewayError> {
    if let Some(key_set) = read_cached_key_set(jwks_uri, req).await {
        tracing::debug!(
            stage = "identity.jwks",
            outcome = "from_cache",
            jwks_uri = %jwks_uri,
            "JWKS obtained from cache"
        );

        return Ok(key_set);
    }

    download_provider_key_set(jwks_uri, req).await
}

/// Fetch the key set again after a token named a `kid` it does not have
///
/// `None` when this provider's key set was refetched too recently: the
/// token is then refused with the set already in hand.
///
#[tracing::instrument(name = "refetch_provider_key_set", skip_all)]
pub(crate) async fn refetch_provider_key_set(
    jwks_uri: &str,
    req: &HttpRequest,
) -> Result<Option<ProviderKeySet>, GatewayError> {
    if !KEY_SET_REFETCH_THROTTLE.admit(jwks_uri, KEY_SET_REFETCH_WINDOW) {
        return Ok(None);
    }

    tracing::info!(
        stage = "identity.jwks",
        outcome = "refetch_after_unknown_kid",
        jwks_uri = %jwks_uri,
        "Token named a key the cached JWKS does not have; fetching it again"
    );

    download_provider_key_set(jwks_uri, req).await.map(Some)
}

/// Download, check and cache the provider's JWKS document
///
/// The raw document is cached, so members the gateway does not understand
/// today survive. A document with no usable key is never cached: the
/// previous one stays in place until it expires.
///
async fn download_provider_key_set(
    jwks_uri: &str,
    req: &HttpRequest,
) -> Result<ProviderKeySet, GatewayError> {
    let document = download_document(jwks_uri).await?;
    let key_set = ProviderKeySet::from_document(&document).map_err(|err| {
        tracing::error!(jwks_uri = %jwks_uri, "Unusable JWKS: {err:?}");

        GatewayError::InternalServerError(
            "Unexpected error on parse JWKS".to_string(),
        )
    })?;

    if key_set.skipped_entries() > 0 {
        tracing::warn!(
            stage = "identity.jwks",
            jwks_uri = %jwks_uri,
            skipped_entries = key_set.skipped_entries(),
            "JWKS entries the gateway cannot verify tokens with were skipped"
        );
    }

    cache_document(jwks_uri, &document, req).await;
    tracing::debug!(
        stage = "identity.jwks",
        outcome = "resolved",
        jwks_uri = %jwks_uri,
        "JWKS resolved via URI"
    );

    Ok(key_set)
}

/// Download the document, never holding more than the accepted size
///
/// The body is read chunk by chunk and abandoned as soon as it outgrows
/// `PROVIDER_JWKS_MAX_BYTES`: neither the declared length nor a check after
/// buffering bounds what a provider can make the gateway allocate.
///
async fn download_document(jwks_uri: &str) -> Result<Vec<u8>, GatewayError> {
    let failure = |step: &str, detail: String| {
        tracing::error!("Error on {step} JWKS: {detail}");

        GatewayError::InternalServerError(
            "Unexpected error on fetch JWKS".to_string(),
        )
    };

    let client = reqwest::Client::builder()
        .timeout(PROVIDER_JWKS_FETCH_TIMEOUT)
        .build()
        .map_err(|err| failure("fetch", err.to_string()))?;
    let mut response = client
        .get(jwks_uri)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|err| failure("fetch", err.to_string()))?;

    let mut document = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| failure("read", err.to_string()))?
    {
        if !fits_in_document(document.len(), chunk.len()) {
            return Err(failure("read", "document too large".to_string()));
        }

        document.extend_from_slice(&chunk);
    }

    Ok(document)
}

/// Whether one more chunk keeps the document within the accepted size
fn fits_in_document(received: usize, incoming: usize) -> bool {
    received
        .checked_add(incoming)
        .is_some_and(|total| total <= PROVIDER_JWKS_MAX_BYTES)
}

fn cache_key(jwks_uri: &str) -> String {
    format!("jwks_{jwks_uri}")
}

async fn read_cached_key_set(
    jwks_uri: &str,
    req: &HttpRequest,
) -> Option<ProviderKeySet> {
    let app_module = req.app_data::<web::Data<KVAppModule>>()?;
    let kv_artifact_read: &dyn KVArtifactRead = app_module.resolve_ref();

    let cached = kv_artifact_read
        .get_encoded_artifact(cache_key(jwks_uri))
        .await
        .map_err(|err| {
            tracing::warn!("Unexpected error on fetch JWKS from cache: {err}")
        })
        .ok()?;
    let FetchResponseKind::Found(encoded) = cached else {
        return None;
    };

    decode_cached_key_set(&encoded)
}

/// A cached document that no longer decodes is treated as a cache miss
fn decode_cached_key_set(encoded: &str) -> Option<ProviderKeySet> {
    let document = STANDARD.decode(encoded).ok()?;

    ProviderKeySet::from_document(&document).ok()
}

async fn cache_document(jwks_uri: &str, document: &[u8], req: &HttpRequest) {
    let Some(app_module) = req.app_data::<web::Data<KVAppModule>>() else {
        tracing::error!("Unable to extract the cache module from request");
        return;
    };
    let ttl = req
        .app_data::<web::Data<ApiConfig>>()
        .and_then(|config| config.cache.jwks_ttl)
        .unwrap_or(DEFAULT_KEY_SET_TTL_SECS);

    let kv_artifact_write: &dyn KVArtifactWrite = app_module.resolve_ref();
    if let Err(err) = kv_artifact_write
        .set_encoded_artifact(
            cache_key(jwks_uri),
            STANDARD.encode(document),
            ttl,
        )
        .await
    {
        tracing::error!("Unexpected error on cache JWKS: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity_provider_keys::provider_token_test_doubles::TestProviderKey;
    use serde_json::json;

    #[test]
    fn a_document_stops_growing_at_the_accepted_size() {
        assert!(fits_in_document(0, PROVIDER_JWKS_MAX_BYTES));
        assert!(!fits_in_document(1, PROVIDER_JWKS_MAX_BYTES));
        assert!(!fits_in_document(PROVIDER_JWKS_MAX_BYTES, 1));
        assert!(!fits_in_document(usize::MAX, 1));
    }

    #[test]
    fn a_cached_raw_document_is_read_back_with_every_key_family() {
        let document = json!({ "keys": [
            TestProviderKey::rsa("rsa").jwk,
            TestProviderKey::ml_dsa_65("akp").jwk,
        ]});
        let cached = STANDARD.encode(document.to_string());

        let key_set = decode_cached_key_set(&cached).unwrap();

        assert!(key_set.key_for("rsa").is_some());
        assert!(key_set.key_for("akp").is_some());
    }

    /// What gateway 10 wrote to the cache (its RSA-only shape) still reads
    #[test]
    fn a_document_cached_by_the_previous_format_is_still_usable() {
        let mut legacy = TestProviderKey::rsa("rsa").jwk;
        legacy["alg"] = json!("RS256");
        legacy["x5c"] = json!(null);
        let cached = STANDARD.encode(json!({ "keys": [legacy] }).to_string());

        assert!(decode_cached_key_set(&cached)
            .unwrap()
            .key_for("rsa")
            .is_some());
    }

    #[test]
    fn an_undecodable_cache_entry_is_a_miss() {
        let no_usable_key = STANDARD.encode(r#"{"keys": []}"#);

        for cached in ["***", "bm90IGpzb24", no_usable_key.as_str()] {
            assert!(decode_cached_key_set(cached).is_none());
        }
    }
}
