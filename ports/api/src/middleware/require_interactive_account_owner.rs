use crate::middleware::check_credentials_with_multi_identity_provider;

use actix_web::HttpRequest;
use myc_core::domain::{dtos::email::Email, dtos::profile::Owner};
use myc_http_tools::settings::DEFAULT_CONNECTION_STRING_KEY;
use tracing::warn;

/// Why a request was refused by `require_interactive_account_owner`
#[derive(Debug, PartialEq)]
pub(crate) enum InteractiveOwnerRefusal {
    /// The request carries a connection string
    ConnectionString,

    /// The request carries no valid interactive credential
    NoCredential,

    /// The credential belongs to an address outside the profile's account
    NotAnOwner,
}

impl InteractiveOwnerRefusal {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::ConnectionString => {
                "This operation requires an interactive sign-in; connection strings are refused."
            }
            Self::NoCredential => {
                "This operation requires an interactive sign-in."
            }
            Self::NotAnOwner => {
                "The signed-in address does not belong to this account."
            }
        }
    }
}

/// The address of the interactive session behind the request, when it is
/// one of the profile's owners
///
/// Operations that change the addresses of an account must come from a
/// person signed in to it: a profile resolved from a connection string (a
/// service token) is refused, so a leaked string cannot add an address and
/// take the account over.
#[tracing::instrument(name = "require_interactive_account_owner", skip_all)]
pub(crate) async fn require_interactive_account_owner(
    req: &HttpRequest,
    owners: &[Owner],
) -> Result<Email, InteractiveOwnerRefusal> {
    if req.headers().contains_key(DEFAULT_CONNECTION_STRING_KEY) {
        warn!("Account address operation refused: connection string");
        return Err(InteractiveOwnerRefusal::ConnectionString);
    }

    let (email, _) =
        check_credentials_with_multi_identity_provider(req.to_owned())
            .await
            .map_err(|err| {
                warn!("Account address operation refused: {err:?}");
                InteractiveOwnerRefusal::NoCredential
            })?;

    let session = email.email();

    if !owners
        .iter()
        .any(|owner| owner.email.to_lowercase() == session)
    {
        warn!(
            "Account address operation refused: {} is not an owner",
            email.redacted_email()
        );
        return Err(InteractiveOwnerRefusal::NotAnOwner);
    }

    Ok(email)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::middleware::interactive_credential_test_fixtures::*;

    use uuid::Uuid;

    fn owner(email: &str) -> Owner {
        Owner {
            id: Uuid::new_v4(),
            email: email.to_string(),
            first_name: None,
            last_name: None,
            username: None,
            is_principal: true,
        }
    }

    #[actix_web::test]
    async fn an_owner_signed_in_is_accepted_whatever_the_case() {
        let req = request_signed_in_as("User-01@Example.com").to_http_request();

        let email = require_interactive_account_owner(
            &req,
            &[owner("user-02@example.com"), owner("USER-01@example.com")],
        )
        .await
        .unwrap();

        assert_eq!(email.email(), "user-01@example.com");
    }

    #[actix_web::test]
    async fn a_connection_string_is_refused_even_with_an_owner_bearer() {
        for value in ["a-connection-string", ""] {
            let req = request_signed_in_as("user-01@example.com")
                .insert_header((DEFAULT_CONNECTION_STRING_KEY, value))
                .to_http_request();

            assert_eq!(
                require_interactive_account_owner(
                    &req,
                    &[owner("user-01@example.com")]
                )
                .await,
                Err(InteractiveOwnerRefusal::ConnectionString)
            );
        }
    }

    #[actix_web::test]
    async fn a_request_without_a_credential_is_refused() {
        let req = request_verifying_bearers().to_http_request();

        assert_eq!(
            require_interactive_account_owner(
                &req,
                &[owner("user-01@example.com")]
            )
            .await,
            Err(InteractiveOwnerRefusal::NoCredential)
        );
    }

    #[actix_web::test]
    async fn a_forged_bearer_is_refused() {
        let req = request_verifying_bearers()
            .insert_header((
                "Authorization",
                format!("Bearer {}x", internal_bearer("user-01@example.com")),
            ))
            .to_http_request();

        assert_eq!(
            require_interactive_account_owner(
                &req,
                &[owner("user-01@example.com")]
            )
            .await,
            Err(InteractiveOwnerRefusal::NoCredential)
        );
    }

    #[actix_web::test]
    async fn a_bearer_outside_the_account_is_refused() {
        let req = request_signed_in_as("user-09@example.com").to_http_request();

        assert_eq!(
            require_interactive_account_owner(
                &req,
                &[owner("user-01@example.com")]
            )
            .await,
            Err(InteractiveOwnerRefusal::NotAnOwner)
        );
    }

    #[actix_web::test]
    async fn a_profile_without_owners_is_refused() {
        let req = request_signed_in_as("user-01@example.com").to_http_request();

        assert_eq!(
            require_interactive_account_owner(&req, &[]).await,
            Err(InteractiveOwnerRefusal::NotAnOwner)
        );
    }
}
