use actix_web::web;
use myc_core::domain::dtos::native_error_codes::NativeErrorCodes;
use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// Read the send request body, refusing more than `limit` bytes (MYC00038)
///
/// The body is a raw `web::Payload` so nothing is buffered before the
/// connection string is verified and the service limit is known: an
/// extractor such as `web::Bytes` would read it before the handler runs.
pub(super) async fn read_send_request_body(
    payload: web::Payload,
    limit: u64,
) -> Result<web::Bytes, MappedErrors> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);

    match payload.to_bytes_limited(limit).await {
        Ok(Ok(body)) => Ok(body),
        Ok(Err(_)) => Err(invalid_body("Could not read the request body")),
        Err(_) => Err(invalid_body(&format!(
            "Request body exceeds {limit} bytes for this service"
        ))),
    }
}

fn invalid_body(message: &str) -> MappedErrors {
    use_case_err(message)
        .with_code(NativeErrorCodes::MYC00038)
        .with_exp_true()
}
