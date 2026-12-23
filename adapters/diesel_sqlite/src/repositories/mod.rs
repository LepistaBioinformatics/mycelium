pub(crate) mod internal_error;
mod optional_written_by_parser;

pub mod account;
pub mod account_tag;
pub mod encryption_key;
pub mod error_code;
pub mod guest_role;
pub mod guest_user;
pub mod hosted_login;
pub mod instance_settings;
pub mod licensed_resources;
pub mod login_tracking;
pub mod message;
pub mod notification_dispatch;
pub mod profile;
pub mod profile_subjects;
pub mod resource_audit_log;
pub mod tenant;
pub mod tenant_tag;
pub mod token;
pub mod user;
pub mod webhook;

use shaku::module;

use account::*;
use account_tag::*;
use encryption_key::*;
use error_code::*;
use guest_role::*;
use guest_user::*;
use hosted_login::*;
use instance_settings::*;
use licensed_resources::*;
use login_tracking::*;
use message::*;
use notification_dispatch::*;
use optional_written_by_parser::*;
use profile::*;
use profile_subjects::*;
use resource_audit_log::*;
use tenant::*;
use tenant_tag::*;
use token::*;
use user::*;
use webhook::*;

use crate::config::DieselSqliteDbPoolProvider;

module! {
    pub SqlAppModule {
        components = [
            //
            // Provide the database pool
            //
            DieselSqliteDbPoolProvider,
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
            ProfileSubjectsFetchingSqlDbRepository,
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
