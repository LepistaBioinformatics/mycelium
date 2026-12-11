use crate::{
    domain::{
        dtos::{
            native_error_codes::NativeErrorCodes,
            token::UserAccountConnectionString,
        },
        entities::ServiceRead,
    },
    use_cases::support::fetch_service_notification_config,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Largest send request body the service bound to the string may post
///
/// Called after the string is verified and before the body is read, so the
/// gateway never buffers more than the service can legitimately need: the
/// historical 256 KiB when attachments are off, plus the base64 size of
/// `maxAttachmentBytes` when they are on. MYC00036 when the service no
/// longer enables notifications.
#[tracing::instrument(name = "resolve_send_request_body_limit", skip_all)]
pub async fn resolve_send_request_body_limit(
    connection_string: &UserAccountConnectionString,
    service_read_repo: Box<&dyn ServiceRead>,
) -> Result<u64, MappedErrors> {
    let Some(sender_tag) = connection_string.scope.get_sender_tag() else {
        return use_case_err("Service notifications not enabled")
            .with_code(NativeErrorCodes::MYC00036)
            .with_exp_true()
            .as_error();
    };

    let config =
        fetch_service_notification_config(&sender_tag, service_read_repo)
            .await?;

    Ok(config.attachments.max_request_body_bytes())
}
