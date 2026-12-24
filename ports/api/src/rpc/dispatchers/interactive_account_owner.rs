use super::super::{errors::forbidden_interactive_owner, types::JsonRpcError};
use crate::{
    dtos::MyceliumProfileData,
    middleware::{require_interactive_account_owner, InteractiveOwnerRefusal},
};

use actix_web::HttpRequest;
use myc_core::domain::dtos::email::Email;

/// The address of the interactive session behind the call, when it belongs
/// to the profile's account; connection strings are refused
#[tracing::instrument(name = "interactive_account_owner", skip_all)]
pub(super) async fn interactive_account_owner(
    req: Option<&HttpRequest>,
    profile: &MyceliumProfileData,
) -> Result<Email, JsonRpcError> {
    let Some(req) = req else {
        return Err(forbidden_interactive_owner(
            InteractiveOwnerRefusal::NoCredential,
        ));
    };

    require_interactive_account_owner(req, &profile.owners)
        .await
        .map_err(forbidden_interactive_owner)
}
