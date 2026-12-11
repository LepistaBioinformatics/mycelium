use crate::domain::dtos::native_error_codes::NativeErrorCodes;

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// MYC00038 (422): the send request content breaks a service rule
///
/// `message` must never repeat request values (addresses, variables, file
/// names): it reaches the caller and the logs.
pub(crate) fn invalid_notification_content(message: &str) -> MappedErrors {
    use_case_err(message)
        .with_code(NativeErrorCodes::MYC00038)
        .with_exp_true()
}
