use crate::domain::{
    dtos::hosted_login::HostedLoginSession,
    entities::HostedLoginSessionFetching,
};

use mycelium_base::{entities::FetchResponseKind, utils::errors::MappedErrors};

/// The session waiting for its TOTP second factor, to render its page.
/// `None` when the session is unknown, expired, has no pending second
/// factor or no attempt left.
#[tracing::instrument(
    name = "fetch_pending_hosted_login_second_factor",
    skip_all
)]
pub async fn fetch_pending_hosted_login_second_factor(
    session_id: String,
    session_fetching_repo: Box<&dyn HostedLoginSessionFetching>,
) -> Result<Option<HostedLoginSession>, MappedErrors> {
    let FetchResponseKind::Found(session) =
        session_fetching_repo.get_by_session_id(&session_id).await?
    else {
        return Ok(None);
    };

    if session.pending_second_factor().is_none() {
        return Ok(None);
    }

    Ok(Some(session))
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::{
            email::Email,
            hosted_login::{
                HostedLoginEmailCode, HostedLoginRequest,
                HostedLoginSecondFactorStage,
            },
        },
        entities::MockHostedLoginSessionFetching,
    };

    fn session_with_code() -> HostedLoginSession {
        let mut session = HostedLoginSession::new(HostedLoginRequest {
            client_id: "webapp".to_string(),
            redirect_uri: "https://app.example.com/callback".to_string(),
            state: "xyz".to_string(),
            code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
                .to_string(),
        });
        session.email_code = Some(HostedLoginEmailCode::new(
            Email::from_string("user-01@example.com".to_string()).unwrap(),
        ));
        session
    }

    async fn fetch(
        session: HostedLoginSession,
    ) -> Result<Option<HostedLoginSession>, MappedErrors> {
        let mut repo = MockHostedLoginSessionFetching::new();
        repo.expect_get_by_session_id()
            .returning(move |_| Ok(FetchResponseKind::Found(session.clone())));

        fetch_pending_hosted_login_second_factor(
            "session".to_string(),
            Box::new(&repo),
        )
        .await
    }

    #[tokio::test]
    async fn returns_session_with_pending_second_factor(
    ) -> Result<(), MappedErrors> {
        let mut session = session_with_code();
        let code = session.email_code.as_ref().unwrap().code.clone();
        session.check_code(
            &code,
            "unused".to_string(),
            Some(HostedLoginSecondFactorStage::Challenge),
        );

        assert_eq!(fetch(session.clone()).await?, Some(session));
        Ok(())
    }

    #[tokio::test]
    async fn session_without_second_factor_is_none() -> Result<(), MappedErrors>
    {
        assert_eq!(fetch(session_with_code()).await?, None);
        Ok(())
    }
}
