//! Fixtures shared by the account email use case tests

use crate::{
    domain::{
        dtos::{
            email::Email,
            message::MessageSendingEvent,
            profile::Profile,
            user::{Provider, User},
        },
        entities::{MockLocalMessageWrite, MockTenantFetching},
    },
    models::{AccountLifeCycle, HmacSecretEntry, HmacSecretSet},
};

use myc_config::secret_resolver::SecretResolver;
use mycelium_base::{
    dtos::Parent,
    entities::{CreateResponseKind, FetchResponseKind},
};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

pub(super) const PRINCIPAL_EMAIL: &str = "user-01@example.com";

pub(super) const SECONDARY_EMAIL: &str = "user-02@example.com";

pub(super) const NEW_EMAIL: &str = "user-03@example.com";

pub(super) fn life_cycle() -> AccountLifeCycle {
    AccountLifeCycle {
        domain_url: None,
        domain_name: SecretResolver::Value("Test Domain".to_string()),
        locale: None,
        token_expiration: SecretResolver::Value(900),
        noreply_name: None,
        noreply_email: SecretResolver::Value("noreply@example.com".into()),
        support_name: None,
        support_email: SecretResolver::Value("support@example.com".into()),
        token_secret: SecretResolver::Value("test-secret".to_string()),
        hmac_primary_version: 1,
        hmac_secrets: HmacSecretSet::new(vec![HmacSecretEntry {
            version: 1,
            secret: SecretResolver::Value("test-hmac".to_string()),
        }]),
        staff_bootstrap_secret: None,
        post_quantum_signatures: Default::default(),
    }
}

pub(super) fn email(address: &str) -> Email {
    Email::from_string(address.to_string()).unwrap()
}

pub(super) fn account_user(
    address: &str,
    is_principal: bool,
    account_id: Uuid,
) -> User {
    let mut user = User::new_secondary_with_provider(
        None,
        email(address),
        Provider::Internal,
        None,
        None,
    )
    .unwrap()
    .with_principal(is_principal);

    user.id = Some(Uuid::new_v4());
    user.account = Some(Parent::Id(account_id));

    user
}

/// The caller's profile and the users of its account: the principal and
/// one secondary address
pub(super) fn account_with_two_users() -> (Profile, Vec<User>) {
    let profile = Profile::default();
    let users = vec![
        account_user(PRINCIPAL_EMAIL, true, profile.acc_id),
        account_user(SECONDARY_EMAIL, false, profile.acc_id),
    ];

    (profile, users)
}

pub(super) fn tenant_repo() -> MockTenantFetching {
    let mut tenant_repo = MockTenantFetching::new();
    tenant_repo
        .expect_get_tenant_public_by_id()
        .returning(|_| Ok(FetchResponseKind::NotFound(None)));

    tenant_repo
}

/// A message sink that records every message sent
pub(super) fn recording_message_repo(
) -> (MockLocalMessageWrite, Arc<Mutex<Vec<MessageSendingEvent>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let writer = sent.clone();

    let mut message_repo = MockLocalMessageWrite::new();
    message_repo.expect_send().returning(move |event| {
        writer.lock().unwrap().push(event);

        Ok(CreateResponseKind::Created(None))
    });

    (message_repo, sent)
}
