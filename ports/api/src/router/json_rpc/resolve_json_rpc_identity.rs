//! Resolve the caller once, for the strongest need of the request.

use crate::middleware::{
    fetch_and_inject_email_to_forward, fetch_connection_string_from_request,
    fetch_profile_for_connection_string, fetch_profile_to_forward,
    record_profile,
};

use actix_web::HttpRequest;
use awc::ClientRequest;
use myc_core::{
    domain::dtos::{
        callback::UserInfo,
        json_rpc::{
            caller_identity::CallerIdentity, identity_need::IdentityNeed,
            profile_filter::ProfileFilter,
        },
        security_group::PermissionedRole,
        token::UserAccountConnectionString,
    },
    use_cases::gateway::json_rpc::restrict_roles_to_connection_string,
};
use myc_http_tools::{
    responses::GatewayError, settings::DEFAULT_CONNECTION_STRING_KEY, Email,
    Profile,
};

const OUT_OF_SCOPE: &str =
    "Connection string does not reach any of the asked roles";

pub(super) enum ResolvedIdentity {
    Anonymous,
    Email(Email),
    TokenProfile(Box<Profile>),
    ConnectionStringProfile {
        profile: Box<Profile>,
        scope: Option<Vec<PermissionedRole>>,
    },
}

impl ResolvedIdentity {
    pub(super) fn caller(&self) -> CallerIdentity<'_> {
        match self {
            Self::Anonymous => CallerIdentity::Anonymous,
            Self::Email(_) => CallerIdentity::Email,
            Self::TokenProfile(profile) => {
                CallerIdentity::TokenProfile(profile)
            }
            Self::ConnectionStringProfile { profile, scope } => {
                CallerIdentity::ConnectionStringProfile {
                    profile,
                    scope: scope.as_deref(),
                }
            }
        }
    }

    pub(super) fn profile(&self) -> Option<&Profile> {
        match self {
            Self::Anonymous | Self::Email(_) => None,
            Self::TokenProfile(profile)
            | Self::ConnectionStringProfile { profile, .. } => Some(profile),
        }
    }

    pub(super) fn user_info(self) -> Option<UserInfo> {
        match self {
            Self::Anonymous => None,
            Self::Email(email) => Some(UserInfo::new_email(email)),
            Self::TokenProfile(profile)
            | Self::ConnectionStringProfile { profile, .. } => {
                Some(UserInfo::new_profile(*profile))
            }
        }
    }
}

/// The email header is added here; the profile is only fetched, and injected
/// by the caller once every call is allowed.
pub(super) async fn resolve_json_rpc_identity(
    req: &HttpRequest,
    downstream_request: ClientRequest,
    need: &IdentityNeed,
    service_name: &str,
) -> Result<(ClientRequest, ResolvedIdentity), GatewayError> {
    match need {
        IdentityNeed::Nothing => {
            Ok((downstream_request, ResolvedIdentity::Anonymous))
        }
        IdentityNeed::Login => {
            let (downstream_request, email) =
                fetch_and_inject_email_to_forward(
                    req.clone(),
                    downstream_request,
                    service_name.to_owned(),
                )
                .await?;

            Ok((downstream_request, ResolvedIdentity::Email(email)))
        }
        IdentityNeed::Profile(filter) => {
            let identity = resolve_profile(req, filter).await?;

            Ok((downstream_request, identity))
        }
    }
}

async fn resolve_profile(
    req: &HttpRequest,
    filter: &ProfileFilter,
) -> Result<ResolvedIdentity, GatewayError> {
    let roles = match filter {
        ProfileFilter::Everything => None,
        ProfileFilter::Roles(roles) => Some(roles.clone()),
    };

    if req.headers().get(DEFAULT_CONNECTION_STRING_KEY).is_none() {
        let profile =
            fetch_profile_to_forward(req.clone(), None, roles).await?;

        return Ok(ResolvedIdentity::TokenProfile(Box::new(profile)));
    }

    resolve_connection_string_profile(req, roles).await
}

/// The connection string is read once, so its scope also bounds each call.
async fn resolve_connection_string_profile(
    req: &HttpRequest,
    roles: Option<Vec<PermissionedRole>>,
) -> Result<ResolvedIdentity, GatewayError> {
    let connection_string =
        fetch_connection_string_from_request(req.clone()).await?;

    profile_within_scope(req, connection_string.connection_string(), roles)
        .await
}

async fn profile_within_scope(
    req: &HttpRequest,
    connection_string: &UserAccountConnectionString,
    roles: Option<Vec<PermissionedRole>>,
) -> Result<ResolvedIdentity, GatewayError> {
    let scope = connection_string.get_roles().to_owned();
    roles_within_scope(roles.as_deref(), scope.as_deref())?;

    let profile = fetch_profile_for_connection_string(
        req.clone(),
        connection_string,
        None,
        roles,
    )
    .await?
    .to_profile();
    record_profile(&tracing::Span::current(), &profile);

    Ok(ResolvedIdentity::ConnectionStringProfile {
        profile: Box::new(profile),
        scope,
    })
}

/// Stop before the lookup when no asked role is inside the scope: the lookup
/// would read that as "no filter" and load the whole profile.
fn roles_within_scope(
    roles: Option<&[PermissionedRole]>,
    scope: Option<&[PermissionedRole]>,
) -> Result<(), GatewayError> {
    let Some(roles) = roles else {
        return Ok(());
    };
    if !restrict_roles_to_connection_string(roles, scope).is_empty() {
        return Ok(());
    }

    Err(GatewayError::Forbidden(OUT_OF_SCOPE.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    use actix_web::test::TestRequest;
    use uuid::Uuid;

    fn role(name: &str) -> PermissionedRole {
        PermissionedRole {
            name: name.to_string(),
            permission: None,
        }
    }

    #[test]
    fn a_scope_has_to_reach_one_of_the_asked_roles() {
        let (a, b) = ([role("a")], [role("b")]);
        let both = [role("a"), role("b")];

        assert!(matches!(
            roles_within_scope(Some(&b), Some(&a)),
            Err(GatewayError::Forbidden(_))
        ));
        assert!(roles_within_scope(Some(&both), Some(&a)).is_ok());
        assert!(roles_within_scope(Some(&b), None).is_ok());
        assert!(roles_within_scope(None, Some(&a)).is_ok());
    }

    fn stopped_by_the_scope(
        result: Result<ResolvedIdentity, GatewayError>,
    ) -> bool {
        matches!(
            result,
            Err(GatewayError::Forbidden(message)) if message == OUT_OF_SCOPE
        )
    }

    /// The request has nothing a lookup needs, so one that started would fail
    /// in another way.
    #[actix_web::test]
    async fn a_key_out_of_reach_stops_before_the_lookup() {
        let key: UserAccountConnectionString =
            serde_json::from_value(serde_json::json!({
                "scope": [{ "rls": [{ "name": "a" }] }],
                "accountId": Uuid::new_v4(),
                "email": { "username": "user", "domain": "example.com" },
                "token": "",
            }))
            .unwrap();
        let req = TestRequest::default().to_http_request();
        let ask = |name: &str| Some(vec![role(name)]);

        let refused = profile_within_scope(&req, &key, ask("b")).await;
        let looked_up = profile_within_scope(&req, &key, ask("a")).await;

        assert!(stopped_by_the_scope(refused));
        assert!(!stopped_by_the_scope(looked_up));
    }
}
