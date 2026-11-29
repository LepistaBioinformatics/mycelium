use crate::{
    domain::{
        dtos::{
            email::Email, native_error_codes::NativeErrorCodes,
            token::EmailOwnershipTokenMeta,
        },
        entities::{LocalMessageWrite, TenantFetching, TokenRegistration},
    },
    models::AccountLifeCycle,
    use_cases::support::dispatch_notification,
};

use chrono::{Duration, Local};
use mycelium_base::{
    entities::CreateResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// Email a one-time code proving ownership of the address that will claim
/// the staff bootstrap.
///
/// The code is stored for `token_expiration` seconds and is only accepted by
/// `verify_bootstrap_email_code`.
#[tracing::instrument(name = "request_bootstrap_email_code", skip_all)]
pub async fn request_bootstrap_email_code(
    email: Email,
    life_cycle_settings: AccountLifeCycle,
    token_registration_repo: Box<&dyn TokenRegistration>,
    message_sending_repo: Box<&dyn LocalMessageWrite>,
    tenant_fetching_repo: Box<&dyn TenantFetching>,
) -> Result<(), MappedErrors> {
    // ? -----------------------------------------------------------------------
    // ? Persist the code
    // ? -----------------------------------------------------------------------

    let meta = EmailOwnershipTokenMeta::new(email.clone());

    let expiration = Local::now()
        + Duration::seconds(
            life_cycle_settings
                .token_expiration
                .async_get_or_error()
                .await?,
        );

    if let CreateResponseKind::NotCreated(_, msg) = token_registration_repo
        .create_email_ownership_token(meta.clone(), expiration)
        .await?
    {
        return use_case_err(msg).as_error();
    }

    // ? -----------------------------------------------------------------------
    // ? Dispatch the code by email
    // ? -----------------------------------------------------------------------

    if let Err(err) = dispatch_notification(
        vec![("code", meta.code)],
        "email/bootstrap-email-code",
        life_cycle_settings,
        email,
        None,
        message_sending_repo,
        tenant_fetching_repo,
    )
    .await
    {
        return use_case_err(format!(
            "Unable to send bootstrap email code: {err}"
        ))
        .with_code(NativeErrorCodes::MYC00010)
        .as_error();
    };

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::token::{MultiTypeMeta, Token},
            entities::{
                MockLocalMessageWrite, MockTenantFetching,
                MockTokenRegistration,
            },
        },
        models::{HmacSecretEntry, HmacSecretSet},
    };

    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::entities::FetchResponseKind;
    use std::sync::{Arc, Mutex};

    const OPERATOR_EMAIL: &str = "operator@example.com";

    // ? -----------------------------------------------------------------------
    // ? Fixtures
    // ? -----------------------------------------------------------------------

    fn life_cycle() -> AccountLifeCycle {
        AccountLifeCycle {
            domain_url: None,
            domain_name: SecretResolver::Value("Test Domain".to_string()),
            locale: None,
            token_expiration: SecretResolver::Value(900),
            noreply_name: None,
            noreply_email: SecretResolver::Value("noreply@test.com".into()),
            support_name: None,
            support_email: SecretResolver::Value("support@test.com".into()),
            token_secret: SecretResolver::Value("test-secret".to_string()),
            hmac_primary_version: 1,
            hmac_secrets: HmacSecretSet::new(vec![HmacSecretEntry {
                version: 1,
                secret: SecretResolver::Value("test-hmac".to_string()),
            }]),
            staff_bootstrap_secret: None,
        }
    }

    fn tenant_repo() -> MockTenantFetching {
        let mut tenant_repo = MockTenantFetching::new();
        tenant_repo
            .expect_get_tenant_public_by_id()
            .returning(|_| Ok(FetchResponseKind::NotFound(None)));

        tenant_repo
    }

    // ? -----------------------------------------------------------------------
    // ? Test cases
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn stores_code_only_token_and_emails_the_code(
    ) -> Result<(), MappedErrors> {
        let stored_code = Arc::new(Mutex::new(String::new()));
        let stored_code_writer = stored_code.clone();

        let mut token_repo = MockTokenRegistration::new();
        token_repo
            .expect_create_email_ownership_token()
            .withf(|meta, _| {
                meta.token.is_none() && meta.email.email() == OPERATOR_EMAIL
            })
            .times(1)
            .returning(move |meta, expires| {
                *stored_code_writer.lock().unwrap() = meta.code.clone();

                Ok(CreateResponseKind::Created(Token::new(
                    Some(1),
                    expires,
                    MultiTypeMeta::EmailOwnership(meta),
                )))
            });

        let sent_subject = Arc::new(Mutex::new(String::new()));
        let sent_subject_writer = sent_subject.clone();

        let mut message_repo = MockLocalMessageWrite::new();
        message_repo
            .expect_send()
            .withf(|event| event.message.to.email() == OPERATOR_EMAIL)
            .times(1)
            .returning(move |event| {
                *sent_subject_writer.lock().unwrap() = event.message.subject;

                Ok(CreateResponseKind::Created(None))
            });

        request_bootstrap_email_code(
            Email::from_string(OPERATOR_EMAIL.to_string())?,
            life_cycle(),
            Box::new(&token_repo),
            Box::new(&message_repo),
            Box::new(&tenant_repo()),
        )
        .await?;

        let code = stored_code.lock().unwrap().clone();
        let subject = sent_subject.lock().unwrap().clone();

        assert_eq!(code.len(), 6);
        assert!(subject.contains("bootstrap"), "subject: {subject}");
        assert!(subject.contains(&code), "subject: {subject}");

        Ok(())
    }

    #[tokio::test]
    async fn refuses_and_sends_nothing_when_token_is_not_created(
    ) -> Result<(), MappedErrors> {
        let mut token_repo = MockTokenRegistration::new();
        token_repo
            .expect_create_email_ownership_token()
            .times(1)
            .returning(|_, _| {
                Ok(CreateResponseKind::NotCreated(
                    Token::new(
                        None,
                        Local::now(),
                        MultiTypeMeta::EmailOwnership(
                            EmailOwnershipTokenMeta::new(Email::from_string(
                                OPERATOR_EMAIL.to_string(),
                            )?),
                        ),
                    ),
                    "not created".to_string(),
                ))
            });

        let mut message_repo = MockLocalMessageWrite::new();
        message_repo.expect_send().never();

        let result = request_bootstrap_email_code(
            Email::from_string(OPERATOR_EMAIL.to_string())?,
            life_cycle(),
            Box::new(&token_repo),
            Box::new(&message_repo),
            Box::new(&tenant_repo()),
        )
        .await;

        assert!(result.is_err());

        Ok(())
    }
}
