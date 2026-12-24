use super::super::{
    errors::{invalid_params, mapped_errors_to_jsonrpc_error, params_required},
    method_names,
    params::{
        AddAccountEmailParams, ConfirmAccountEmailParams,
        MakeAccountEmailPrincipalParams, RemoveAccountEmailParams,
    },
    types::{self, JsonRpcError},
};
use super::authenticated_email::authenticated_email;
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
/// (issue #315). A caller without an account is refused by the use cases as
/// a user not found (MYC00009).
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
            let p: RemoveAccountEmailParams = parse(params)?;
            let life_cycle = required_life_cycle(life_cycle_settings)?;
            let session_email = authenticated_email(req).await?;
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
            let p: MakeAccountEmailPrincipalParams = parse(params)?;
            let affected = AffectedProfiles::of_account_emails(
                app_module.get_ref(),
                profile.acc_id,
            )
            .await;
            make_account_email_principal(
                profile.to_profile(),
                p.user_id,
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
