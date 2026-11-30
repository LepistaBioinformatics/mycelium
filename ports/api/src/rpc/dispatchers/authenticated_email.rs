use super::super::{errors::invalid_params, types};
use crate::middleware::check_credentials_with_multi_identity_provider;

use actix_web::HttpRequest;
use myc_core::domain::dtos::email::Email;
use tracing::warn;

/// Email of the credential that authenticated the request.
///
/// Methods acting on the caller's own user must use this email, never one
/// sent in the params (a profile may list several owners).
pub(super) async fn authenticated_email(
    req: Option<&HttpRequest>,
) -> Result<Email, types::JsonRpcError> {
    let req = req.ok_or_else(|| invalid_params("Request context required"))?;

    let (email, _) =
        check_credentials_with_multi_identity_provider(req.to_owned())
            .await
            .map_err(|err| {
                warn!("check_credentials err: {:?}", err);
                types::JsonRpcError {
                    code: types::codes::INVALID_REQUEST,
                    message: err.to_string(),
                    data: None,
                }
            })?;

    Ok(email)
}
