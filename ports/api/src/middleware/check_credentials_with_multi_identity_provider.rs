use crate::{
    dtos::Audience,
    identity_provider_keys::{
        fetch_provider_key_set, refetch_provider_key_set,
        verify_provider_token, ProviderKeySet, ProviderTokenRejection,
        SeenProviderAlgorithms, VerifiedProviderToken,
    },
    middleware::{
        get_email_or_provider_from_request, sign_in_blocked_by_staff_bootstrap,
        STAFF_BOOTSTRAP_PENDING_MESSAGE,
    },
    models::api_config::ApiConfig,
};

use crate::models::{
    active_backend_modules::KVAppModule, requester_identity::RequesterIdentity,
};
use actix_web::{web, HttpRequest};
use base64::{engine::general_purpose, Engine};
use chrono::Utc;
use myc_core::domain::{
    dtos::email::Email,
    entities::{KVArtifactRead, KVArtifactWrite},
};
use myc_http_tools::{
    models::{
        external_providers_config::ExternalProviderConfig,
        TokenSignatureAlgorithm,
    },
    responses::GatewayError,
};
use mycelium_base::entities::FetchResponseKind;
use serde::Deserialize;
use shaku::HasComponent;
use std::sync::LazyLock;
use tracing::Instrument;

/// The algorithms each provider's tokens have used, to announce a change
static SEEN_PROVIDER_ALGORITHMS: LazyLock<SeenProviderAlgorithms> =
    LazyLock::new(SeenProviderAlgorithms::default);

#[derive(Deserialize)]
struct UserInfo {
    email: Option<String>,
}

/// Try to populate profile to request header
///
/// This function is used to check credentials from multiple identity providers.
/// It returns a tuple with the email and the provider config if the provider is
/// a external one. If the provider is a internal one, the second element is
/// None.
///
#[tracing::instrument(
    name = "check_credentials_with_multi_identity_provider",
    skip_all,
    fields(
        myc.router.email = tracing::field::Empty,
        myc.router.provider = tracing::field::Empty,
    )
)]
pub(crate) async fn check_credentials_with_multi_identity_provider(
    req: HttpRequest,
) -> Result<(Email, Option<ExternalProviderConfig>), GatewayError> {
    let span = tracing::Span::current();

    tracing::trace!("Checking credentials with multiple identity providers");

    // ? -----------------------------------------------------------------------
    // ? Refuse every authenticated request until the staff bootstrap is
    // ? claimed (covers internal, external-IdP and already-issued tokens)
    // ? -----------------------------------------------------------------------

    if sign_in_blocked_by_staff_bootstrap(&req).await {
        return Err(GatewayError::Forbidden(
            STAFF_BOOTSTRAP_PENDING_MESSAGE.to_string(),
        ));
    }

    // ? -----------------------------------------------------------------------
    // ? Extract issuer and token from request
    //
    // If the function get_email_or_provider_from_request found an valid email
    // from internal provider, the found email is returned. Otherwise, the
    // function will return a vector of external providers. If the internal and
    // external providers are not found, the function will return an
    // Unauthorized error.
    //
    // ? -----------------------------------------------------------------------

    let (
        optional_email_from_internal_provider,
        optional_external_provider_config,
        token,
    ) = get_email_or_provider_from_request(req.clone())
        .instrument(span.to_owned())
        .await?;

    // ? -----------------------------------------------------------------------
    // ? If email from internal provider was found, return it
    //
    // An email response indicates that the request is coming from the internal
    // provider. Then, the function will return the email.
    //
    // ? -----------------------------------------------------------------------

    if let Some(email) = optional_email_from_internal_provider {
        span.record("myc.router.email", &Some(email.redacted_email()));
        RequesterIdentity::record_email(&req, &email);

        tracing::debug!(
            stage = "identity.email",
            outcome = "from_token",
            "Email obtained from internal token"
        );

        return Ok((email, None));
    }

    // ? -----------------------------------------------------------------------
    // ? Proceed to the external providers
    //
    // If the email is not found, the function will proceed to the external
    // providers.
    //
    // ? -----------------------------------------------------------------------

    if let Some(provider) = optional_external_provider_config {
        if let Ok(issuer) = provider.issuer.async_get_or_error().await {
            span.record("myc.router.provider", &Some(issuer));
        }

        return match get_email_from_external_provider(&provider, &token, &req)
            .instrument(span.to_owned())
            .await
        {
            Ok(email) => {
                RequesterIdentity::record_email(&req, &email);
                Ok((email, Some(provider)))
            }
            Err(err) => Err(err),
        };
    }

    // ? -----------------------------------------------------------------------
    // ? If no provider is found, return an error
    // ? -----------------------------------------------------------------------

    tracing::error!("Unable to check user email or provider. Unauthorized");

    Err(GatewayError::Unauthorized(
        "Could not check issuer.".to_string(),
    ))
}

#[tracing::instrument(
    name = "get_email_from_external_provider",
    skip_all,
    fields(myc.router.token_alg = tracing::field::Empty)
)]
async fn get_email_from_external_provider(
    provider: &ExternalProviderConfig,
    token: &str,
    req: &HttpRequest,
) -> Result<Email, GatewayError> {
    tracing::debug!(
        stage = "identity.external",
        "Identity resolution via external provider started"
    );

    // ? -----------------------------------------------------------------------
    // ? Collect public keys from provider
    //
    // The public keys are collected from the provider. If the public keys are
    // not found, return an error. Public keys should be used to verify the
    // token signature.
    //
    // ? -----------------------------------------------------------------------

    let jwks_uri =
        provider.jwks_uri.async_get_or_error().await.map_err(|e| {
            GatewayError::InternalServerError(format!(
                "Error fetching JWKS: {e}"
            ))
        })?;

    let expected_audience =
        provider.audience.async_get_or_error().await.map_err(|e| {
            tracing::error!("Error getting audience: {e}");

            GatewayError::Unauthorized("JWT audience not found".to_string())
        })?;

    // ? -----------------------------------------------------------------------
    // ? Verify the token against the provider's own key set
    //
    // The token only names a key (`kid`) and claims an algorithm. The key
    // found in the provider's key set decides which algorithm may verify,
    // so a provider that rotates to another algorithm keeps working while
    // the token can never pick its own verification.
    //
    // ? -----------------------------------------------------------------------

    let token_data = verify_with_provider_keys(
        provider,
        &jwks_uri,
        &expected_audience,
        token,
        req,
    )
    .await?;

    announce_token_algorithm(provider, token_data.algorithm).await;

    // ? -----------------------------------------------------------------------
    // ? Try to extract email from token
    //
    // In some the claims must include the email, upn or unique_name. Try to
    // extract the email from the token. If the email is not found, return an
    // error.
    //
    // ? -----------------------------------------------------------------------

    let token_email = {
        if let Some(email) = token_data.claims.email {
            Some(email)
        } else {
            None
        }
    };

    if let Some(email) = token_email {
        let parsed_email = Email::from_string(email).map_err(|err| {
            tracing::error!("Error on extract email from token: {err}");

            GatewayError::Unauthorized(
                "Error on extract email from token".to_string(),
            )
        })?;

        tracing::debug!(
            stage = "identity.external",
            outcome = "ok",
            "Identity via external provider completed"
        );

        return Ok(parsed_email);
    };

    // ? -----------------------------------------------------------------------
    // ? Try to extract email from user info url
    //
    // Try to request the user info from the declared user info url. If the
    // user info is not found, return an error.
    //
    // ? -----------------------------------------------------------------------

    let token_identifier =
        if let Some(jid) = token_data.claims.json_web_token_id {
            jid
        } else {
            format!(
                "{sub}_{iat}",
                sub = token_data.claims.subject,
                iat = token_data.claims.issued_at
            )
        };

    if let Some(user_info_url) = &provider.user_info_url {
        let user_info_url =
            user_info_url.async_get_or_error().await.map_err(|e| {
                GatewayError::InternalServerError(format!(
                    "Error getting user info url: {e}"
                ))
            })?;

        let email = get_user_info_from_url(
            &user_info_url,
            token,
            token_identifier.to_owned(),
            req,
        )
        .await?;

        if let Some(email) = email {
            tracing::debug!(
                stage = "identity.external",
                outcome = "ok",
                "Identity via external provider completed"
            );

            return Ok(email);
        }
    }

    // ? -----------------------------------------------------------------------
    // ? Try to extract user info url the authority
    // ? -----------------------------------------------------------------------

    if let Audience::Multiple(auds) = token_data.claims.audience {
        if let Some(user_info_url) =
            auds.iter().find(|aud| aud.ends_with("/userinfo"))
        {
            let email = get_user_info_from_url(
                &user_info_url,
                token,
                token_identifier,
                req,
            )
            .await?;

            if let Some(email) = email {
                tracing::debug!(
                    stage = "identity.external",
                    outcome = "ok",
                    "Identity via external provider completed"
                );

                return Ok(email);
            }
        }
    }

    // ? -----------------------------------------------------------------------
    // ? If no email is found, return an error
    // ? -----------------------------------------------------------------------

    Err(GatewayError::Unauthorized("Email not found".to_string()))
}

/// Verify the token with the provider's key set, fetching the set once
/// more when the token names a key the cached set does not have
async fn verify_with_provider_keys(
    provider: &ExternalProviderConfig,
    jwks_uri: &str,
    expected_audience: &str,
    token: &str,
    req: &HttpRequest,
) -> Result<VerifiedProviderToken, GatewayError> {
    let allowed = provider.allowed_algorithms.as_deref();
    let now = Utc::now().timestamp().max(0) as u64;
    let verify = |key_set: &ProviderKeySet| {
        verify_provider_token(token, key_set, allowed, expected_audience, now)
    };

    let key_set = fetch_provider_key_set(jwks_uri, req).await?;
    let outcome = verify(&key_set);
    if outcome.as_ref().err() != Some(&ProviderTokenRejection::UnknownKid) {
        return outcome.map_err(refuse_provider_token);
    }

    match refetch_provider_key_set(jwks_uri, req).await {
        Ok(Some(fresh_key_set)) => verify(&fresh_key_set),
        _ => outcome,
    }
    .map_err(refuse_provider_token)
}

/// The 401 of a refused token: the reason, never any part of the token
fn refuse_provider_token(rejection: ProviderTokenRejection) -> GatewayError {
    tracing::warn!(
        stage = "identity.external",
        outcome = "refused",
        rejection = ?rejection,
        "External provider token refused"
    );

    GatewayError::Unauthorized(format!("Token refused: {}", rejection.reason()))
}

/// Record the algorithm on the span and announce the first token of an
/// algorithm this provider had not used before in this process
async fn announce_token_algorithm(
    provider: &ExternalProviderConfig,
    algorithm: TokenSignatureAlgorithm,
) {
    tracing::Span::current()
        .record("myc.router.token_alg", algorithm.jose_name());

    let Ok(issuer) = provider.issuer.async_get_or_error().await else {
        return;
    };
    let Some(seen_before) =
        SEEN_PROVIDER_ALGORITHMS.first_use(&issuer, algorithm)
    else {
        return;
    };

    tracing::info!(
        event = "identity.provider_algorithm_changed",
        provider = %issuer,
        algorithm = %algorithm,
        seen_before = ?seen_before,
        "First token of this signature algorithm accepted for the provider"
    );
}

#[tracing::instrument(name = "fetch_email_from_cache", skip_all)]
async fn fetch_email_from_cache(
    token_identifier: String,
    req: &HttpRequest,
) -> Option<Email> {
    let app_module = match req.app_data::<web::Data<KVAppModule>>() {
        Some(app_module) => app_module,
        None => {
            tracing::error!(
                "Unable to extract profile fetching module from request"
            );

            return None;
        }
    };

    let kv_artifact_read: &dyn KVArtifactRead = app_module.resolve_ref();

    let profile_response = match kv_artifact_read
        .get_encoded_artifact(token_identifier)
        .await
    {
        Err(err) => {
            tracing::error!(
                "Unexpected error on fetch profile from cache: {err}"
            );

            return None;
        }
        Ok(res) => res,
    };

    let profile_base64 = match profile_response {
        FetchResponseKind::NotFound(_) => {
            tracing::debug!(
                stage = "identity.email.cache",
                cache_hit = false,
                "Email cache: miss"
            );
            return None;
        }
        FetchResponseKind::Found(payload) => payload,
    };

    let profile_slice = match general_purpose::STANDARD.decode(profile_base64) {
        Ok(res) => res,
        Err(err) => {
            tracing::warn!(
                "Unexpected error on fetch profile from cache: {err}"
            );

            return None;
        }
    };

    match serde_json::from_slice::<Email>(&profile_slice) {
        Ok(email) => {
            tracing::debug!(
                stage = "identity.email.cache",
                cache_hit = true,
                "Email cache: hit"
            );
            tracing::trace!("Cache email: {:?}", email.redacted_email());

            Some(email)
        }
        Err(err) => {
            tracing::warn!(
                "Unexpected error on fetch profile from cache: {err}"
            );

            return None;
        }
    }
}

#[tracing::instrument(name = "set_email_in_cache", skip_all)]
async fn set_email_in_cache(
    token_identifier: String,
    email: Email,
    req: &HttpRequest,
) {
    let app_module = match req.app_data::<web::Data<KVAppModule>>() {
        Some(app_module) => app_module,
        None => {
            tracing::error!(
                "Unable to extract profile caching module from request"
            );

            return;
        }
    };

    let ttl = if let Some(api_config) = req.app_data::<web::Data<ApiConfig>>() {
        api_config.cache.email_ttl.unwrap_or(60)
    } else {
        60
    };

    let kv_artifact_write: &dyn KVArtifactWrite = app_module.resolve_ref();

    let serialized_email = match serde_json::to_string(&email) {
        Ok(serialized_email) => serialized_email,
        Err(err) => {
            tracing::error!("Unexpected error on serialize email: {err}");

            return;
        }
    };

    let encoded_email =
        general_purpose::STANDARD.encode(serialized_email.as_bytes());

    match kv_artifact_write
        .set_encoded_artifact(token_identifier, encoded_email, ttl)
        .await
    {
        Ok(_) => (),
        Err(err) => {
            tracing::error!("Unexpected error on cache profile: {err}");

            return;
        }
    }
}

async fn get_user_info_from_url(
    user_info_url: &str,
    token: &str,
    token_identifier: String,
    req: &HttpRequest,
) -> Result<Option<Email>, GatewayError> {
    tracing::debug!(
        stage = "identity.email",
        user_info_url = %user_info_url,
        "Resolving user email"
    );

    // ? -----------------------------------------------------------------------
    // ? Try to fetch email from cache
    //
    // If the email is found in the cache, return it. Otherwise, proceed to the
    // user info url request.
    //
    // ? -----------------------------------------------------------------------

    let email = fetch_email_from_cache(token_identifier.to_owned(), req).await;

    if let Some(email) = email {
        tracing::debug!(
            stage = "identity.email",
            outcome = "from_cache",
            "Email obtained from cache"
        );
        return Ok(Some(email));
    }

    // ? -----------------------------------------------------------------------
    // ? Request user info url
    //
    // Request the user info url and extract the email from the response. If the
    // email is not found, return an error.
    //
    // ? -----------------------------------------------------------------------

    let res = reqwest::Client::new()
        .get(user_info_url)
        .header("Authorization", format!("Bearer {}", token))
        .send()
        .await
        .map_err(|e| {
            tracing::error!("Error fetching user info url: {e}");

            GatewayError::Unauthorized(
                "Error on fetch user info url".to_string(),
            )
        })?;

    let user_info = res.json::<UserInfo>().await.map_err(|e| {
        tracing::error!("Error parsing user info url: {e}");

        GatewayError::Unauthorized("Error on parse user info url".to_string())
    })?;

    let email = user_info.email.ok_or(GatewayError::Unauthorized(
        "Email not found in user info".to_string(),
    ))?;

    let parsed_email = Email::from_string(email).map_err(|err| {
        tracing::error!("Error on extract email from token: {err}");

        GatewayError::Unauthorized(
            "Error on extract email from token".to_string(),
        )
    })?;

    // ? -----------------------------------------------------------------------
    // ? Cache email
    //
    // Cache the email in the cache.
    //
    // ? -----------------------------------------------------------------------

    set_email_in_cache(token_identifier, parsed_email.to_owned(), req).await;

    tracing::debug!(
        stage = "identity.email",
        outcome = "resolved",
        "Email resolved via userinfo"
    );

    // ? -----------------------------------------------------------------------
    // ? Return email
    //
    // Return the email found in the user info url.
    //
    // ? -----------------------------------------------------------------------

    Ok(Some(parsed_email))
}
