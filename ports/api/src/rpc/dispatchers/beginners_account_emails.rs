use super::super::{
    errors::{invalid_params, mapped_errors_to_jsonrpc_error, params_required},
    method_names,
    params::{
        AddAccountEmailParams, ConfirmAccountEmailParams,
        MakeAccountEmailPrincipalParams, RemoveAccountEmailParams,
    },
    types::{self, JsonRpcError},
};
use super::interactive_account_owner::interactive_account_owner;
use crate::{
    affected_profiles::AffectedProfiles, dtos::MyceliumProfileData,
    models::active_backend_modules::SqlAppModule,
    profile_cache::ProfileCacheEviction,
};

use actix_web::{web, HttpRequest};
use myc_core::{
    domain::dtos::{account_email_entry::AccountEmailEntry, email::Email},
    models::AccountLifeCycle,
    use_cases::role_scoped::beginner::account_email::{
        confirm_account_email_addition, list_account_emails,
        make_account_email_principal, remove_account_email,
        request_account_email_addition,
    },
};
use serde::{de::DeserializeOwned, Serialize};
use shaku::HasComponent;

fn parse<T: DeserializeOwned>(
    params: Option<serde_json::Value>,
) -> Result<T, JsonRpcError> {
    serde_json::from_value(params.ok_or_else(params_required)?)
        .map_err(|e| invalid_params(e.to_string()))
}

fn parse_email(email: String) -> Result<Email, JsonRpcError> {
    Email::from_string(email).map_err(|e| invalid_params(e.to_string()))
}

fn to_result<T: Serialize>(
    value: T,
) -> Result<serde_json::Value, JsonRpcError> {
    serde_json::to_value(value).map_err(|e| JsonRpcError {
        code: types::codes::INTERNAL_ERROR,
        message: e.to_string(),
        data: None,
    })
}

fn required_life_cycle(
    life_cycle_settings: Option<&web::Data<AccountLifeCycle>>,
) -> Result<AccountLifeCycle, JsonRpcError> {
    life_cycle_settings
        .map(|settings| settings.get_ref().to_owned())
        .ok_or_else(|| invalid_params("Life cycle config required"))
}

/// `beginners.accounts.emails.*`: the addresses of the caller's own account
/// (issue #315). Every method requires an interactive sign-in by an address
/// of the account. A caller without an account is refused by the use cases
/// as a user not found (MYC00009).
pub async fn dispatch_beginners_account_emails(
    profile: &MyceliumProfileData,
    app_module: &web::Data<SqlAppModule>,
    eviction: Option<&ProfileCacheEviction>,
    req: Option<&HttpRequest>,
    life_cycle_settings: Option<&web::Data<AccountLifeCycle>>,
    method: &str,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, JsonRpcError> {
    match method {
        method_names::BEGINNERS_ACCOUNTS_EMAILS_ADD => {
            interactive_account_owner(req, profile).await?;
            let p: AddAccountEmailParams = parse(params)?;
            request_account_email_addition(
                profile.to_profile(),
                parse_email(p.email)?,
                required_life_cycle(life_cycle_settings)?,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            Ok(serde_json::Value::Null)
        }
        method_names::BEGINNERS_ACCOUNTS_EMAILS_CONFIRM => {
            interactive_account_owner(req, profile).await?;
            let p: ConfirmAccountEmailParams = parse(params)?;
            let email = parse_email(p.email)?;
            let life_cycle = required_life_cycle(life_cycle_settings)?;
            let affected = AffectedProfiles::of_account_emails(
                app_module.get_ref(),
                profile.acc_id,
            )
            .await;
            let added = confirm_account_email_addition(
                profile.to_profile(),
                email,
                p.code,
                life_cycle,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .and_then(AccountEmailEntry::try_from)
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            to_result(added)
        }
        method_names::BEGINNERS_ACCOUNTS_EMAILS_LIST => {
            interactive_account_owner(req, profile).await?;
            let entries = list_account_emails(
                profile.to_profile(),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .and_then(AccountEmailEntry::from_users)
            .map_err(mapped_errors_to_jsonrpc_error)?;
            to_result(entries)
        }
        method_names::BEGINNERS_ACCOUNTS_EMAILS_REMOVE => {
            let session_email = interactive_account_owner(req, profile).await?;
            let p: RemoveAccountEmailParams = parse(params)?;
            let life_cycle = required_life_cycle(life_cycle_settings)?;
            let affected = AffectedProfiles::of_account_emails(
                app_module.get_ref(),
                profile.acc_id,
            )
            .await;
            remove_account_email(
                profile.to_profile(),
                session_email,
                p.user_id,
                life_cycle,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            affected
                .queue_federated_revocation(app_module.get_ref())
                .await;
            Ok(serde_json::Value::Null)
        }
        method_names::BEGINNERS_ACCOUNTS_EMAILS_MAKE_PRINCIPAL => {
            interactive_account_owner(req, profile).await?;
            let p: MakeAccountEmailPrincipalParams = parse(params)?;
            let life_cycle = required_life_cycle(life_cycle_settings)?;
            let affected = AffectedProfiles::of_account_emails(
                app_module.get_ref(),
                profile.acc_id,
            )
            .await;
            make_account_email_principal(
                profile.to_profile(),
                p.user_id,
                life_cycle,
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
                Box::new(&*app_module.resolve_ref()),
            )
            .await
            .map_err(mapped_errors_to_jsonrpc_error)?;
            affected.evict_if_registered(eviction).await;
            Ok(serde_json::Value::Null)
        }
        _ => Err(JsonRpcError {
            code: types::codes::METHOD_NOT_FOUND,
            message: format!("Method not found: {}", method),
            data: None,
        }),
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// *
// * The SQL module's pool fails the test if anything asks it for a
// * connection, so a refusal proves the use case never ran.
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::super::guest_flags_audit_test_doubles::{
        sql_module, StoredGuest,
    };
    use super::*;
    use crate::middleware::{
        interactive_credential_test_fixtures::*, InteractiveOwnerRefusal,
    };

    use actix_web::test::TestRequest;
    use myc_core::domain::dtos::{
        guest_flags_change::GuestFlags,
        profile::{Owner, Profile},
    };
    use myc_http_tools::settings::DEFAULT_CONNECTION_STRING_KEY;
    use serde_json::json;
    use uuid::Uuid;

    const OWNER_EMAIL: &str = "user-01@example.com";

    fn profile() -> MyceliumProfileData {
        let mut profile = Profile::default();
        profile.owners = vec![Owner {
            id: Uuid::new_v4(),
            email: OWNER_EMAIL.to_string(),
            first_name: None,
            last_name: None,
            username: None,
            is_principal: true,
        }];

        MyceliumProfileData::from_profile(profile)
    }

    /// Every method with valid params
    fn calls() -> Vec<(&'static str, serde_json::Value)> {
        let user_id = Uuid::new_v4();

        vec![
            (
                method_names::BEGINNERS_ACCOUNTS_EMAILS_ADD,
                json!({ "email": "user-02@example.com" }),
            ),
            (
                method_names::BEGINNERS_ACCOUNTS_EMAILS_CONFIRM,
                json!({ "email": "user-02@example.com", "code": "12345678" }),
            ),
            (method_names::BEGINNERS_ACCOUNTS_EMAILS_LIST, json!({})),
            (
                method_names::BEGINNERS_ACCOUNTS_EMAILS_REMOVE,
                json!({ "userId": user_id }),
            ),
            (
                method_names::BEGINNERS_ACCOUNTS_EMAILS_MAKE_PRINCIPAL,
                json!({ "userId": user_id }),
            ),
        ]
    }

    async fn assert_every_method_refused(
        req: Option<&HttpRequest>,
        refusal: InteractiveOwnerRefusal,
    ) {
        let app_module = web::Data::new(sql_module(StoredGuest::with_flags(
            GuestFlags::default(),
        )));
        let life_cycle = web::Data::new(
            crate::middleware::connection_string_test_fixtures::life_cycle(),
        );

        for (method, params) in calls() {
            let Err(err) = dispatch_beginners_account_emails(
                &profile(),
                &app_module,
                None,
                req,
                Some(&life_cycle),
                method,
                Some(params),
            )
            .await
            else {
                panic!("{method} was not refused");
            };

            assert_eq!(err.code, types::codes::FORBIDDEN, "{method}");
            assert_eq!(err.message, refusal.message(), "{method}");
        }
    }

    #[actix_web::test]
    async fn a_connection_string_is_refused_before_the_use_case() {
        let req = request_signed_in_as(OWNER_EMAIL)
            .insert_header((DEFAULT_CONNECTION_STRING_KEY, "a-string"))
            .to_http_request();

        assert_every_method_refused(
            Some(&req),
            InteractiveOwnerRefusal::ConnectionString,
        )
        .await;
    }

    #[actix_web::test]
    async fn a_call_without_a_credential_is_refused_before_the_use_case() {
        let req = request_verifying_bearers().to_http_request();

        assert_every_method_refused(
            Some(&req),
            InteractiveOwnerRefusal::NoCredential,
        )
        .await;
        assert_every_method_refused(
            None,
            InteractiveOwnerRefusal::NoCredential,
        )
        .await;
    }

    #[actix_web::test]
    async fn a_bearer_outside_the_account_is_refused_before_the_use_case() {
        let req = request_signed_in_as("user-09@example.com").to_http_request();

        assert_every_method_refused(
            Some(&req),
            InteractiveOwnerRefusal::NotAnOwner,
        )
        .await;
    }

    #[actix_web::test]
    async fn a_plain_request_is_refused() {
        let req = TestRequest::default().to_http_request();

        assert_every_method_refused(
            Some(&req),
            InteractiveOwnerRefusal::NoCredential,
        )
        .await;
    }
}
