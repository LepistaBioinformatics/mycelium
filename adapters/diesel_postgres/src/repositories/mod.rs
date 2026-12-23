use shaku::module;

mod account;
mod account_tag;
mod config;
mod encryption_key;
mod error_code;
mod federation_assertion;
mod federation_link;
mod federation_link_request;
mod federation_namespace;
mod federation_peer;
mod federation_request_nonce;
mod federation_revocation;
mod federation_translation;
mod guest_role;
mod guest_user;
mod hosted_login;
mod instance_settings;
mod licensed_resources;
mod login_tracking;
mod message;
mod notification_dispatch;
mod optional_written_by_parser;
mod profile;
mod profile_subjects;
mod resource_audit_log;
mod tenant;
mod tenant_tag;
mod token;
mod user;
mod webhook;

use account::*;
use account_tag::*;
use encryption_key::*;
use error_code::*;
use federation_assertion::*;
use federation_link::*;
use federation_link_request::*;
use federation_namespace::*;
use federation_peer::*;
use federation_request_nonce::*;
use federation_revocation::*;
use federation_translation::*;
use guest_role::*;
use guest_user::*;
use hosted_login::*;
use instance_settings::*;
use licensed_resources::*;
use login_tracking::*;
pub use message::*;
use optional_written_by_parser::*;
use profile::*;
use profile_subjects::*;
use tenant::*;
use tenant_tag::*;
use token::*;
use user::*;
use webhook::*;

pub use config::*;
pub use notification_dispatch::*;
pub use resource_audit_log::*;

module! {
    pub SqlAppModule {
        components = [
            //
            // Provide the database pool
            //
            DieselDbPoolProvider,
            //
            // Provide repositories
            //
            AccountDeletionSqlDbRepository,
            AccountFetchingSqlDbRepository,
            AccountRegistrationSqlDbRepository,
            AccountUpdatingSqlDbRepository,
            AccountTagDeletionSqlDbRepository,
            AccountTagRegistrationSqlDbRepository,
            AccountTagUpdatingSqlDbRepository,
            EncryptionKeyFetchingSqlDbRepository,
            ErrorCodeDeletionSqlDbRepository,
            ErrorCodeFetchingSqlDbRepository,
            ErrorCodeRegistrationSqlDbRepository,
            ErrorCodeUpdatingSqlDbRepository,
            AssertionStoreReadSqlDbRepository,
            AssertionStoreWriteSqlDbRepository,
            IdentityLinkReadSqlDbRepository,
            IdentityLinkWriteSqlDbRepository,
            LinkRequestRegistrationSqlDbRepository,
            LinkConsentRegistrationSqlDbRepository,
            FederationPeerReadSqlDbRepository,
            FederationPeerWriteSqlDbRepository,
            FederationRequestNonceSqlDbRepository,
            LocalNamespaceProbeSqlDbRepository,
            NamespaceClaimRegistrationSqlDbRepository,
            GrantTranslationReadSqlDbRepository,
            GrantTranslationWriteSqlDbRepository,
            RevocationOutboxSqlDbRepository,
            ProfileSubjectsFetchingSqlDbRepository,
            SubjectStandingFetchingSqlDbRepository,
            TombstoneRegistrationSqlDbRepository,
            GuestRoleDeletionSqlDbRepository,
            GuestRoleFetchingSqlDbRepository,
            GuestRoleRegistrationSqlDbRepository,
            GuestRoleUpdatingSqlDbRepository,
            GuestUserDeletionSqlDbRepository,
            GuestUserFetchingSqlDbRepository,
            GuestUserOnAccountUpdatingSqlDbRepository,
            GuestUserOnAccountFetchingSqlDbRepository,
            GuestUserRegistrationSqlDbRepository,
            HostedLoginSessionFetchingSqlDbRepository,
            HostedLoginSessionInvalidationSqlDbRepository,
            HostedLoginSessionRegistrationSqlDbRepository,
            HostedLoginSessionUpdatingSqlDbRepository,
            InstanceSettingsFetchingSqlDbRepository,
            InstanceSettingsRegistrationSqlDbRepository,
            InstanceSettingsUpdatingSqlDbRepository,
            KnownDeviceFetchingSqlDbRepository,
            KnownDeviceRegistrationSqlDbRepository,
            ProfileFetchingSqlDbRepository,
            LicensedResourcesFetchingSqlDbRepository,
            LocalMessageReadSqlDbRepository,
            LocalMessageWriteSqlDbRepository,
            LoginEventFetchingSqlDbRepository,
            LoginEventRegistrationSqlDbRepository,
            NotificationDispatchRegistrationSqlDbRepository,
            ResourceAuditLogFetchingSqlDbRepository,
            ResourceAuditLogRegistrationSqlDbRepository,
            TenantDeletionSqlDbRepository,
            TenantFetchingSqlDbRepository,
            TenantRegistrationSqlDbRepository,
            TenantUpdatingSqlDbRepository,
            TenantTagDeletionSqlDbRepository,
            TenantTagRegistrationSqlDbRepository,
            TenantTagUpdatingSqlDbRepository,
            TokenDeletionSqlDbRepository,
            TokenFetchingSqlDbRepository,
            TokenInvalidationSqlDbRepository,
            TokenRegistrationSqlDbRepository,
            UserDeletionSqlDbRepository,
            UserFetchingSqlDbRepository,
            UserRegistrationSqlDbRepository,
            UserUpdatingSqlDbRepository,
            WebHookDeletionSqlDbRepository,
            WebHookExecutionFetchingSqlDbRepository,
            WebHookFetchingSqlDbRepository,
            WebHookRegistrationSqlDbRepository,
            WebHookUpdatingSqlDbRepository,
        ],
        providers = []
    }
}
