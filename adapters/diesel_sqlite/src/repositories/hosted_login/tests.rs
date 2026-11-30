use super::*;
use crate::{
    models::token::Token as TokenModel, test_support::setup_temp_db,
    types::naive_timestamp_from_text,
};

use chrono::{Duration, Local, Utc};
use diesel::{sql_types::Text, RunQueryDsl};
use myc_core::domain::{
    dtos::{
        email::Email,
        hosted_login::{
            HostedLoginCodeAttachment, HostedLoginCodeCheck,
            HostedLoginEmailCode, HostedLoginRequest,
            HostedLoginSecondFactorStage, HostedLoginSession,
            MAX_FAILED_HOSTED_LOGIN_ATTEMPTS,
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        },
        login_tracking::LoginClientContext,
        totp_secret_digest::TotpSecretDigest,
    },
    entities::{
        HostedLoginSessionFetching, HostedLoginSessionInvalidation,
        HostedLoginSessionRegistration, HostedLoginSessionUpdating,
    },
};
use mycelium_base::{
    entities::{CreateResponseKind, FetchResponseKind},
    utils::errors::MappedErrors,
};

struct Repos {
    _db: crate::test_support::TempDb,
    registration: HostedLoginSessionRegistrationSqlDbRepository,
    fetching: HostedLoginSessionFetchingSqlDbRepository,
    updating: HostedLoginSessionUpdatingSqlDbRepository,
    invalidation: HostedLoginSessionInvalidationSqlDbRepository,
}

fn repos() -> Repos {
    let db = setup_temp_db();

    Repos {
        registration: HostedLoginSessionRegistrationSqlDbRepository {
            db_config: db.provider.clone(),
        },
        fetching: HostedLoginSessionFetchingSqlDbRepository {
            db_config: db.provider.clone(),
        },
        updating: HostedLoginSessionUpdatingSqlDbRepository {
            db_config: db.provider.clone(),
        },
        invalidation: HostedLoginSessionInvalidationSqlDbRepository {
            db_config: db.provider.clone(),
        },
        _db: db,
    }
}

fn email() -> Email {
    Email::from_string("user@example.com".to_string()).unwrap()
}

async fn open_session(
    repos: &Repos,
) -> Result<HostedLoginSession, MappedErrors> {
    let session = HostedLoginSession::new(HostedLoginRequest {
        client_id: "webapp".to_string(),
        redirect_uri: "https://app.example.com/callback".to_string(),
        state: "xyz".to_string(),
        code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
            .to_string(),
    });

    match repos
        .registration
        .create(session, Local::now() + Duration::minutes(15))
        .await?
    {
        CreateResponseKind::Created(session) => Ok(session),
        CreateResponseKind::NotCreated(_, msg) => panic!("{msg}"),
    }
}

/// Open a session and attach a code; returns the session id and the code.
async fn session_with_code(
    repos: &Repos,
) -> Result<(String, String), MappedErrors> {
    let session = open_session(repos).await?;
    let email_code = HostedLoginEmailCode::new(email());
    let code = email_code.code.clone();

    let attachment = repos
        .updating
        .attach_email_code(
            &session.session_id,
            email_code,
            LoginClientContext::default(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;
    assert_eq!(attachment, HostedLoginCodeAttachment::Attached);

    Ok((session.session_id, code))
}

#[tokio::test]
async fn attached_code_keeps_the_client_context() -> Result<(), MappedErrors> {
    let repos = repos();
    let session = open_session(&repos).await?;
    let context = LoginClientContext {
        ip: Some("203.0.113.7".parse().unwrap()),
        ..LoginClientContext::default()
    };

    repos
        .updating
        .attach_email_code(
            &session.session_id,
            HostedLoginEmailCode::new(email()),
            context.clone(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;

    let FetchResponseKind::Found(stored) = repos
        .fetching
        .get_by_session_id(&session.session_id)
        .await?
    else {
        panic!("session not found");
    };
    assert_eq!(stored.client_context, Some(context));

    Ok(())
}

fn wrong_code(code: &str) -> String {
    format!("{:06}", (code.parse::<u32>().unwrap() + 1) % 1_000_000)
}

async fn check(
    repos: &Repos,
    session_id: &str,
    code: &str,
    expires: chrono::DateTime<Local>,
) -> Result<HostedLoginCodeCheck, MappedErrors> {
    repos
        .invalidation
        .check_code_and_issue_authorization_code(
            session_id,
            code,
            "auth-code".to_string(),
            expires,
            None,
            Local::now() + Duration::seconds(600),
        )
        .await
}

/// Verify the emailed code with a second-factor stage pending.
async fn session_in_stage(
    repos: &Repos,
    stage: HostedLoginSecondFactorStage,
    second_factor_expires: chrono::DateTime<Local>,
) -> Result<String, MappedErrors> {
    let (session_id, code) = session_with_code(repos).await?;

    let checked = repos
        .invalidation
        .check_code_and_issue_authorization_code(
            &session_id,
            &code,
            "unused-auth-code".to_string(),
            Local::now() + Duration::seconds(60),
            Some(stage),
            second_factor_expires,
        )
        .await?;
    assert!(matches!(
        checked,
        HostedLoginCodeCheck::SecondFactorRequired(_)
    ));

    Ok(session_id)
}

async fn fetch(repos: &Repos, session_id: &str) -> HostedLoginSession {
    match repos.fetching.get_by_session_id(session_id).await.unwrap() {
        FetchResponseKind::Found(session) => session,
        FetchResponseKind::NotFound(_) => panic!("expected an active session"),
    }
}

/// Seconds until the session row expires.
fn seconds_to_expiration(repos: &Repos, session_id: &str) -> i64 {
    let conn = &mut repos._db.provider.get_pool().get().unwrap();
    let record = diesel::sql_query(
        "SELECT id, expiration, meta FROM token \
         WHERE json_extract(meta, '$.sessionId') = ?",
    )
    .bind::<Text, _>(session_id)
    .get_result::<TokenModel>(conn)
    .unwrap();

    let expiration = naive_timestamp_from_text(&record.expiration).unwrap();
    (expiration - Utc::now().naive_utc()).num_seconds()
}

#[tokio::test]
async fn session_round_trips() -> Result<(), MappedErrors> {
    let repos = repos();
    let session = open_session(&repos).await?;

    let fetched = repos
        .fetching
        .get_by_session_id(&session.session_id)
        .await?;

    let FetchResponseKind::Found(fetched) = fetched else {
        panic!("expected the session to be found");
    };
    assert_eq!(fetched, session);
    assert!(matches!(
        repos.fetching.get_by_session_id("unknown").await?,
        FetchResponseKind::NotFound(_)
    ));

    Ok(())
}

#[tokio::test]
async fn a_session_receives_a_single_code() -> Result<(), MappedErrors> {
    let repos = repos();
    let (session_id, _) = session_with_code(&repos).await?;

    let second = repos
        .updating
        .attach_email_code(
            &session_id,
            HostedLoginEmailCode::new(email()),
            LoginClientContext::default(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;

    assert_eq!(second, HostedLoginCodeAttachment::AlreadySent);

    Ok(())
}

#[tokio::test]
async fn pending_codes_per_email_are_capped() -> Result<(), MappedErrors> {
    let repos = repos();

    for _ in 0..MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL {
        session_with_code(&repos).await?;
    }

    let session = open_session(&repos).await?;
    let attachment = repos
        .updating
        .attach_email_code(
            &session.session_id,
            HostedLoginEmailCode::new(email()),
            LoginClientContext::default(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;

    assert_eq!(attachment, HostedLoginCodeAttachment::EmailCapReached);

    // Another address is not affected
    let other = repos
        .updating
        .attach_email_code(
            &session.session_id,
            HostedLoginEmailCode::new(Email::from_string(
                "other@example.com".to_string(),
            )?),
            LoginClientContext::default(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;
    assert_eq!(other, HostedLoginCodeAttachment::Attached);

    Ok(())
}

#[tokio::test]
async fn email_case_variants_share_the_cap() -> Result<(), MappedErrors> {
    let repos = repos();

    for _ in 0..MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL {
        session_with_code(&repos).await?;
    }

    // Same mailbox, different case: still capped
    let session = open_session(&repos).await?;
    let attachment = repos
        .updating
        .attach_email_code(
            &session.session_id,
            HostedLoginEmailCode::new(Email::from_string(
                "USER@Example.com".to_string(),
            )?),
            LoginClientContext::default(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;

    assert_eq!(attachment, HostedLoginCodeAttachment::EmailCapReached);

    Ok(())
}

#[tokio::test]
async fn right_code_after_wrong_ones_issues_authorization(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let (session_id, code) = session_with_code(&repos).await?;
    let expires = Local::now() + Duration::seconds(60);

    for _ in 1..MAX_FAILED_HOSTED_LOGIN_ATTEMPTS {
        let rejected =
            check(&repos, &session_id, &wrong_code(&code), expires).await?;
        assert!(matches!(rejected, HostedLoginCodeCheck::Rejected(_)));
    }

    let HostedLoginCodeCheck::Verified(session) =
        check(&repos, &session_id, &code, expires).await?
    else {
        panic!("expected the right code to be verified");
    };

    let authorization = session.authorization.unwrap();
    assert_eq!(authorization.code, "auth-code");
    assert_eq!(authorization.email, email());
    assert!(session.email_code.is_none());

    // The emailed code cannot be used twice
    let reused = check(&repos, &session_id, &code, expires).await?;
    assert_eq!(reused, HostedLoginCodeCheck::NotFound);

    Ok(())
}

#[tokio::test]
async fn session_is_discarded_after_max_failed_attempts(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let (session_id, code) = session_with_code(&repos).await?;
    let expires = Local::now() + Duration::seconds(60);

    for _ in 1..MAX_FAILED_HOSTED_LOGIN_ATTEMPTS {
        check(&repos, &session_id, &wrong_code(&code), expires).await?;
    }

    let last = check(&repos, &session_id, &wrong_code(&code), expires).await?;
    assert_eq!(last, HostedLoginCodeCheck::NotFound);

    // The right code no longer works
    let right = check(&repos, &session_id, &code, expires).await?;
    assert_eq!(right, HostedLoginCodeCheck::NotFound);

    Ok(())
}

#[tokio::test]
async fn session_without_code_cannot_be_checked() -> Result<(), MappedErrors> {
    let repos = repos();
    let session = open_session(&repos).await?;

    let result = check(
        &repos,
        &session.session_id,
        "123456",
        Local::now() + Duration::seconds(60),
    )
    .await?;

    assert_eq!(result, HostedLoginCodeCheck::NotFound);

    Ok(())
}

#[tokio::test]
async fn authorization_code_is_single_use() -> Result<(), MappedErrors> {
    let repos = repos();
    let (session_id, code) = session_with_code(&repos).await?;
    check(
        &repos,
        &session_id,
        &code,
        Local::now() + Duration::seconds(60),
    )
    .await?;

    let first = repos
        .invalidation
        .consume_authorization_code("auth-code")
        .await?;
    let FetchResponseKind::Found(session) = first else {
        panic!("expected the authorization code to be found");
    };
    assert_eq!(session.session_id, session_id);

    let second = repos
        .invalidation
        .consume_authorization_code("auth-code")
        .await?;
    assert!(matches!(second, FetchResponseKind::NotFound(_)));

    Ok(())
}

#[tokio::test]
async fn expired_authorization_code_is_rejected() -> Result<(), MappedErrors> {
    let repos = repos();
    let (session_id, code) = session_with_code(&repos).await?;
    check(
        &repos,
        &session_id,
        &code,
        Local::now() - Duration::seconds(1),
    )
    .await?;

    let consumed = repos
        .invalidation
        .consume_authorization_code("auth-code")
        .await?;

    assert!(matches!(consumed, FetchResponseKind::NotFound(_)));

    Ok(())
}

#[tokio::test]
async fn exhausted_sessions_keep_counting_against_the_email_cap(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let expires = Local::now() + Duration::seconds(60);

    for _ in 0..MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL {
        let (session_id, code) = session_with_code(&repos).await?;

        for _ in 0..MAX_FAILED_HOSTED_LOGIN_ATTEMPTS {
            check(&repos, &session_id, &wrong_code(&code), expires).await?;
        }
    }

    let session = open_session(&repos).await?;
    let attachment = repos
        .updating
        .attach_email_code(
            &session.session_id,
            HostedLoginEmailCode::new(email()),
            LoginClientContext::default(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;

    assert_eq!(attachment, HostedLoginCodeAttachment::EmailCapReached);

    Ok(())
}

#[tokio::test]
async fn second_factor_stage_persists_with_its_own_ttl(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let session_id = session_in_stage(
        &repos,
        HostedLoginSecondFactorStage::Enrollment,
        Local::now() + Duration::seconds(600),
    )
    .await?;

    let session = fetch(&repos, &session_id).await;
    let second_factor = session.second_factor.unwrap();
    assert_eq!(
        second_factor.stage,
        HostedLoginSecondFactorStage::Enrollment
    );
    assert_eq!(second_factor.email, email());
    assert_eq!(second_factor.failed_attempts, 0);
    assert!(session.email_code.is_none());
    assert!(session.authorization.is_none());

    let ttl = seconds_to_expiration(&repos, &session_id);
    assert!((590..=600).contains(&ttl), "ttl was {ttl}");

    Ok(())
}

#[tokio::test]
async fn pending_second_factor_session_is_not_usable_as_authorized(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let session_id = session_in_stage(
        &repos,
        HostedLoginSecondFactorStage::Challenge,
        Local::now() + Duration::seconds(600),
    )
    .await?;

    // No authorization code was issued
    assert!(matches!(
        repos
            .invalidation
            .consume_authorization_code("unused-auth-code")
            .await?,
        FetchResponseKind::NotFound(_)
    ));

    // The emailed code cannot be checked again, and the stage survives
    assert_eq!(
        check(
            &repos,
            &session_id,
            "123456",
            Local::now() + Duration::seconds(60)
        )
        .await?,
        HostedLoginCodeCheck::NotFound
    );
    assert!(fetch(&repos, &session_id).await.second_factor.is_some());

    // No new code can be attached
    let attachment = repos
        .updating
        .attach_email_code(
            &session_id,
            HostedLoginEmailCode::new(email()),
            LoginClientContext::default(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;
    assert_eq!(attachment, HostedLoginCodeAttachment::AlreadySent);

    Ok(())
}

#[tokio::test]
async fn reserving_second_factor_attempts_counts_and_exhausts(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let session_id = session_in_stage(
        &repos,
        HostedLoginSecondFactorStage::Challenge,
        Local::now() + Duration::seconds(600),
    )
    .await?;

    for attempt in 1..=MAX_FAILED_HOSTED_LOGIN_ATTEMPTS {
        let FetchResponseKind::Found(session) = repos
            .invalidation
            .reserve_second_factor_attempt(&session_id)
            .await?
        else {
            panic!("expected attempt {attempt} to be reserved");
        };

        assert_eq!(session.second_factor.unwrap().failed_attempts, attempt);
        let persisted = fetch(&repos, &session_id).await;
        assert_eq!(persisted.second_factor.unwrap().failed_attempts, attempt);
    }

    assert!(matches!(
        repos
            .invalidation
            .reserve_second_factor_attempt(&session_id)
            .await?,
        FetchResponseKind::NotFound(_)
    ));

    // The last reserved attempt may still complete the login
    assert!(matches!(
        repos
            .invalidation
            .complete_second_factor(
                &session_id,
                "auth-code".to_string(),
                Local::now() + Duration::seconds(60),
            )
            .await?,
        FetchResponseKind::Found(_)
    ));

    Ok(())
}

#[tokio::test]
async fn completing_second_factor_issues_authorization(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let session_id = session_in_stage(
        &repos,
        HostedLoginSecondFactorStage::Challenge,
        Local::now() + Duration::seconds(600),
    )
    .await?;
    repos
        .invalidation
        .reserve_second_factor_attempt(&session_id)
        .await?;

    let FetchResponseKind::Found(session) = repos
        .invalidation
        .complete_second_factor(
            &session_id,
            "auth-code".to_string(),
            Local::now() + Duration::seconds(60),
        )
        .await?
    else {
        panic!("expected the second factor to be completed");
    };

    let authorization = session.authorization.unwrap();
    assert_eq!(authorization.code, "auth-code");
    assert_eq!(authorization.email, email());
    assert!(session.second_factor.is_none());

    let ttl = seconds_to_expiration(&repos, &session_id);
    assert!((50..=60).contains(&ttl), "ttl was {ttl}");

    // Completing twice finds nothing pending
    assert!(matches!(
        repos
            .invalidation
            .complete_second_factor(
                &session_id,
                "other".to_string(),
                Local::now() + Duration::seconds(60),
            )
            .await?,
        FetchResponseKind::NotFound(_)
    ));

    let consumed = repos
        .invalidation
        .consume_authorization_code("auth-code")
        .await?;
    assert!(matches!(consumed, FetchResponseKind::Found(_)));

    Ok(())
}

#[tokio::test]
async fn session_without_second_factor_cannot_reserve_or_complete(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let (session_id, _) = session_with_code(&repos).await?;

    assert!(matches!(
        repos
            .invalidation
            .reserve_second_factor_attempt(&session_id)
            .await?,
        FetchResponseKind::NotFound(_)
    ));
    assert!(matches!(
        repos
            .invalidation
            .complete_second_factor(
                &session_id,
                "auth-code".to_string(),
                Local::now() + Duration::seconds(60),
            )
            .await?,
        FetchResponseKind::NotFound(_)
    ));
    assert!(matches!(
        repos
            .invalidation
            .reserve_second_factor_attempt("unknown")
            .await?,
        FetchResponseKind::NotFound(_)
    ));

    Ok(())
}

#[tokio::test]
async fn expired_second_factor_stage_is_not_found() -> Result<(), MappedErrors>
{
    let repos = repos();
    let session_id = session_in_stage(
        &repos,
        HostedLoginSecondFactorStage::Challenge,
        Local::now() - Duration::seconds(1),
    )
    .await?;

    assert!(matches!(
        repos
            .invalidation
            .reserve_second_factor_attempt(&session_id)
            .await?,
        FetchResponseKind::NotFound(_)
    ));

    Ok(())
}

#[tokio::test]
async fn enrollment_digest_is_stored_only_during_enrollment(
) -> Result<(), MappedErrors> {
    let repos = repos();
    let far = Local::now() + Duration::seconds(600);
    let digest = TotpSecretDigest::of_secret("JBSWY3DPEHPK3PXP");

    let challenge =
        session_in_stage(&repos, HostedLoginSecondFactorStage::Challenge, far)
            .await?;
    assert!(matches!(
        repos
            .updating
            .set_enrollment_secret_digest(&challenge, digest.clone())
            .await?,
        FetchResponseKind::NotFound(_)
    ));

    let enrollment =
        session_in_stage(&repos, HostedLoginSecondFactorStage::Enrollment, far)
            .await?;
    assert!(matches!(
        repos
            .updating
            .set_enrollment_secret_digest(&enrollment, digest.clone())
            .await?,
        FetchResponseKind::Found(_)
    ));

    let stored = fetch(&repos, &enrollment).await.second_factor.unwrap();
    assert_eq!(stored.enrollment_secret_digest, Some(digest));

    Ok(())
}

#[tokio::test]
async fn pending_second_factors_count_against_the_email_cap(
) -> Result<(), MappedErrors> {
    let repos = repos();

    for _ in 0..MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL {
        session_in_stage(
            &repos,
            HostedLoginSecondFactorStage::Challenge,
            Local::now() + Duration::seconds(600),
        )
        .await?;
    }

    let session = open_session(&repos).await?;
    let attachment = repos
        .updating
        .attach_email_code(
            &session.session_id,
            HostedLoginEmailCode::new(email()),
            LoginClientContext::default(),
            MAX_PENDING_HOSTED_LOGIN_CODES_PER_EMAIL,
        )
        .await?;

    assert_eq!(attachment, HostedLoginCodeAttachment::EmailCapReached);

    Ok(())
}
