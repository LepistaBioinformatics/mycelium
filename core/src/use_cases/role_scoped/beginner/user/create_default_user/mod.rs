use crate::{
    domain::{
        dtos::{
            email::Email,
            native_error_codes::NativeErrorCodes,
            resource_audit_log::{
                ResourceAuditEventKind, ResourceAuditResourceType,
            },
            user::{Provider, User},
            written_by::WrittenBy,
        },
        entities::{ResourceAuditLogRegistration, UserRegistration},
    },
    use_cases::shared::audit::emit_resource_audit_event,
};

use mycelium_base::{
    entities::GetOrCreateResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};
use uuid::Uuid;

/// Create a new user bound to an external identity provider
///
/// The provider name is the issuer of the Bearer token informed in the
/// request and is mandatory: local (`Provider::Internal`) users are created
/// only by the hosted login, which proves the email ownership first. Users
/// created here are active.
///
#[tracing::instrument(name = "create_default_user", skip_all)]
pub async fn create_default_user(
    email: String,
    first_name: Option<String>,
    last_name: Option<String>,
    provider_name: Option<String>,
    user_registration_repo: Box<&dyn UserRegistration>,
    audit_repo: Box<&dyn ResourceAuditLogRegistration>,
) -> Result<Uuid, MappedErrors> {
    tracing::trace!("Creating user");

    // ? -----------------------------------------------------------------------
    // ? Build and validate email
    //
    // Build the Email object, case an error is returned, the email is
    // possibly invalid.
    //
    // ? -----------------------------------------------------------------------

    let email_instance = Email::from_string(email.to_lowercase())?;

    // ? -----------------------------------------------------------------------
    // ? Build local user object
    // ? -----------------------------------------------------------------------

    let Some(provider_name) = provider_name else {
        return use_case_err(
            "A Bearer token issued by an external identity provider is \
required to register a user"
                .to_string(),
        )
        .with_code(NativeErrorCodes::MYC00013)
        .with_exp_true()
        .as_error();
    };

    let user = User::new_principal_with_provider(
        None,
        email_instance.to_owned(),
        Provider::External(provider_name),
        first_name,
        last_name,
    )?;

    // ? -----------------------------------------------------------------------
    // ? Register the user
    // ? -----------------------------------------------------------------------

    let (new_user, was_created) = match user_registration_repo
        .get_or_create(user.to_owned())
        .await?
    {
        GetOrCreateResponseKind::NotCreated(user, _) => {
            if let Some(Provider::Internal) = user.provider() {
                if user.is_active {
                    return use_case_err(
                        "You are trying to re-create an active user. Log in \
with your email instead"
                            .to_string(),
                    )
                    .with_code(NativeErrorCodes::MYC00002)
                    .with_exp_true()
                    .as_error();
                }
            }

            (user, false)
        }
        GetOrCreateResponseKind::Created(user) => (user, true),
    };

    let new_user_id = match new_user.id {
        None => {
            return use_case_err(
                "Unable to create user. Invalid user ID".to_string(),
            )
            .as_error()
        }
        Some(id) => id,
    };

    // ? -----------------------------------------------------------------------
    // ? Emit the audit event
    //
    // Only a real `Created` branch above represents a new row in the
    // database -- re-registering an existing inactive user does not.
    // ? -----------------------------------------------------------------------

    if was_created {
        emit_resource_audit_event(
            audit_repo.to_owned(),
            ResourceAuditResourceType::User,
            new_user_id,
            None,
            ResourceAuditEventKind::Created,
            WrittenBy::new_from_user_with_email(
                new_user_id,
                &email_instance.email(),
            ),
            serde_json::json!({ "action": "create_default_user" }),
        )
        .await;
    }

    // ? -----------------------------------------------------------------------
    // ? Return a positive response
    // ? -----------------------------------------------------------------------

    Ok(new_user_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::MockResourceAuditLogRegistration;

    use async_trait::async_trait;

    // ? -----------------------------------------------------------------------
    // ? Mock repositories
    // ? -----------------------------------------------------------------------

    struct MockUserRegistrationRepo;

    #[async_trait]
    impl UserRegistration for MockUserRegistrationRepo {
        async fn get_or_create(
            &self,
            user: User,
        ) -> Result<GetOrCreateResponseKind<User>, MappedErrors> {
            let mut created = user;
            created.id = Some(Uuid::new_v4());

            Ok(GetOrCreateResponseKind::Created(created))
        }

        async fn attach_secondary_user(
            &self,
            _: uuid::Uuid,
            _: crate::domain::dtos::email::Email,
        ) -> Result<
            crate::domain::dtos::secondary_user_attachment::SecondaryUserAttachment,
            mycelium_base::utils::errors::MappedErrors,
        >{
            unimplemented!()
        }
    }

    // ? -----------------------------------------------------------------------
    // ? Test cases
    // ? -----------------------------------------------------------------------

    #[tokio::test]
    async fn create_default_user_emits_audit_event_on_success() {
        let user_registration_repo = MockUserRegistrationRepo;

        let mut audit_mock = MockResourceAuditLogRegistration::new();
        audit_mock
            .expect_create()
            .times(1)
            .withf(move |event| {
                event.resource_type == ResourceAuditResourceType::User
                    && event.tenant_id.is_none()
                    && event.event == ResourceAuditEventKind::Created
            })
            .returning(|_| Ok(()));

        let result = create_default_user(
            "test@example.com".to_string(),
            None,
            None,
            Some("google".to_string()),
            Box::new(&user_registration_repo),
            Box::new(&audit_mock),
        )
        .await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn create_default_user_without_provider_is_rejected() {
        let user_registration_repo = MockUserRegistrationRepo;

        let mut audit_mock = MockResourceAuditLogRegistration::new();
        audit_mock.expect_create().times(0);

        // ? Without a provider name the request is rejected before any
        // ? repository is touched.
        let result = create_default_user(
            "test@example.com".to_string(),
            None,
            None,
            None,
            Box::new(&user_registration_repo),
            Box::new(&audit_mock),
        )
        .await;

        let error = result.expect_err("missing provider must be rejected");
        assert!(error.has_str_code(NativeErrorCodes::MYC00013.as_str()));
        assert!(error.expected());
    }
}
