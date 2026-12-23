use crate::{
    license_verification_policy::apply_license_verification,
    models::{
        active_backend_modules::SqlAppModule,
        requester_identity::RequesterIdentity,
    },
    profile_cache::{
        read_cached_profile, write_cached_profile, CacheLookup,
        ProfileCacheEviction, ProfileCacheKeys,
    },
};

use actix_web::{web, HttpRequest};
use myc_core::{
    domain::dtos::security_group::PermissionedRole,
    use_cases::service::profile::{fetch_profile_from_email, ProfileResponse},
};
use myc_http_tools::{responses::GatewayError, Email, Profile};
use shaku::HasComponent;
use uuid::Uuid;

#[tracing::instrument(
    name = "recovery_profile_from_storage_engines",
    fields(email = %email.redacted_email()),
    skip(req, email)
)]
pub(crate) async fn recovery_profile_from_storage_engines(
    req: HttpRequest,
    email: Email,
    tenant: Option<Uuid>,
    roles: Option<Vec<PermissionedRole>>,
) -> Result<Profile, GatewayError> {
    tracing::debug!(stage = "identity.profile", "Resolving user profile");

    // ? -----------------------------------------------------------------------
    // ? Try to fetch profile from cache
    //
    // A miss or a stale entry carries the user's generation, observed before
    // the datastore read; only then may the profile be cached (PCE-04).
    // ? -----------------------------------------------------------------------

    let profile_cache = registered_profile_cache(&req);
    let keys = ProfileCacheKeys::for_request(&email, tenant, &roles);
    let lookup = lookup_cached_profile(profile_cache, &keys).await;

    if let CacheLookup::Hit(profile) = lookup {
        tracing::debug!(
            stage = "identity.profile",
            outcome = "from_cache",
            "Profile obtained from cache"
        );

        return Ok(finish_profile(profile, &req, &email).await);
    }

    // ? -----------------------------------------------------------------------
    // ? Fetch profile from datastore
    // ? -----------------------------------------------------------------------

    let profile = fetch_profile_from_datastore(
        req.clone(),
        email.to_owned(),
        tenant,
        roles,
    )
    .await
    .ok_or_else(|| {
        GatewayError::Forbidden(
            "User was authenticated but has not an account".to_string(),
        )
    })?;

    // ? -----------------------------------------------------------------------
    // ? Cache profile
    // ? -----------------------------------------------------------------------

    if let (Some(profile_cache), Some(generation)) =
        (profile_cache, lookup.observed_generation())
    {
        write_cached_profile(profile_cache, &keys, generation, &profile).await;
    }

    tracing::debug!(
        stage = "identity.profile",
        outcome = "resolved",
        "Profile resolved via datastore"
    );

    tracing::trace!("Profile: {:?}", profile.profile_redacted());

    Ok(finish_profile(profile, &req, &email).await)
}

/// The profile cache registered at boot; without it nothing is cached
fn registered_profile_cache(
    req: &HttpRequest,
) -> Option<&ProfileCacheEviction> {
    let profile_cache = req
        .app_data::<web::Data<ProfileCacheEviction>>()
        .map(|data| data.get_ref());

    if profile_cache.is_none() {
        tracing::error!("No profile cache registered; profiles are not cached");
    }

    profile_cache
}

async fn lookup_cached_profile(
    profile_cache: Option<&ProfileCacheEviction>,
    keys: &ProfileCacheKeys,
) -> CacheLookup {
    let Some(profile_cache) = profile_cache else {
        return CacheLookup::Unavailable;
    };

    let lookup = read_cached_profile(profile_cache.kv_module(), keys).await;

    profile_cache.record_lookup(&lookup);

    lookup
}

/// Record the account, then apply what is never cached: the instance license
/// verification policy (GLA-09) and the federated grants (FED-26)
async fn finish_profile(
    profile: Profile,
    req: &HttpRequest,
    email: &Email,
) -> Profile {
    RequesterIdentity::record_account(req, profile.acc_id);

    let profile = apply_license_verification(profile, req).await;

    with_federated_grants(profile, req, email).await
}

/// The grants peers asserted for the subject, attached after the cache so
/// they are never cached with the local profile (FED-26)
async fn with_federated_grants(
    profile: Profile,
    req: &HttpRequest,
    email: &Email,
) -> Profile {
    #[cfg(feature = "federation")]
    return crate::federation::attach_federated_grants(profile, req, email)
        .await;

    #[cfg(not(feature = "federation"))]
    {
        let _ = (req, email);
        profile
    }
}

/// Fetch profile from datastore
///
/// This function is used to fetch the profile from the datastore. If the profile
/// is not found, the function returns `None`.
///
#[tracing::instrument(name = "fetch_profile_from_datastore", skip_all)]
async fn fetch_profile_from_datastore(
    req: HttpRequest,
    email: Email,
    tenant: Option<Uuid>,
    roles: Option<Vec<PermissionedRole>>,
) -> Option<Profile> {
    tracing::trace!("Fetching profile from datastore");

    let app_module = match req.app_data::<web::Data<SqlAppModule>>() {
        Some(app_module) => app_module,
        None => {
            tracing::error!(
                "Unable to extract profile fetching module from request"
            );

            return None;
        }
    };

    match fetch_profile_from_email(
        email.to_owned(),
        None,
        tenant,
        roles,
        Box::new(&*app_module.resolve_ref()),
        Box::new(&*app_module.resolve_ref()),
    )
    .await
    {
        Ok(ProfileResponse::RegisteredUser(res)) => Some(res),
        Ok(ProfileResponse::UnregisteredUser(_)) => None,
        Err(err) => {
            tracing::warn!(
                "Unexpected error on fetch profile from email: {err}"
            );

            None
        }
    }
}
