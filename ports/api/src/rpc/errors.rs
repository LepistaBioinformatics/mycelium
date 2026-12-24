use super::types::{self, JsonRpcError};
use crate::middleware::InteractiveOwnerRefusal;
use mycelium_base::utils::errors::MappedErrors;

/// Builds a JSON-RPC "invalid params" error (-32602).
pub fn invalid_params(message: impl Into<String>) -> JsonRpcError {
    JsonRpcError {
        code: types::codes::INVALID_PARAMS,
        message: message.into(),
        data: None,
    }
}

/// "params required" invalid params error.
pub fn params_required() -> JsonRpcError {
    invalid_params("params required")
}

/// Forbidden error for operations restricted to account owners.
pub fn forbidden_owner_only() -> JsonRpcError {
    JsonRpcError {
        code: types::codes::FORBIDDEN,
        message: "Invalid operation. Operation restricted to account owners."
            .to_string(),
        data: None,
    }
}

/// Forbidden error for account address operations refused by
/// `require_interactive_account_owner`.
pub fn forbidden_interactive_owner(
    refusal: InteractiveOwnerRefusal,
) -> JsonRpcError {
    JsonRpcError {
        code: types::codes::FORBIDDEN,
        message: refusal.message().to_string(),
        data: None,
    }
}

pub fn mapped_errors_to_jsonrpc_error(err: MappedErrors) -> JsonRpcError {
    let code_string = err.code().to_string();
    let message = err.to_string();

    use myc_core::domain::dtos::native_error_codes::NativeErrorCodes::*;

    let code = if err
        .is_in(vec![MYC00001, MYC00004, MYC00007, MYC00010, MYC00012])
    {
        types::codes::INTERNAL_ERROR
    } else if err.is_in(vec![
        MYC00002, MYC00003, MYC00014, MYC00015, MYC00017, MYC00018, MYC00049,
        MYC00050, MYC00053, MYC00054, MYC00056, MYC00057, MYC00058,
    ]) {
        409
    } else if err.is_in(vec![
        MYC00005, MYC00006, MYC00008, MYC00009, MYC00011, MYC00013, MYC00016,
        MYC00021, MYC00022, MYC00023, MYC00035, MYC00045, MYC00048, MYC00051,
        MYC00052, MYC00055,
    ]) {
        types::codes::INVALID_PARAMS
    } else if err.is_in(vec![MYC00019, MYC00020, MYC00036, MYC00037]) {
        types::codes::FORBIDDEN
    } else if err.is_in(vec![MYC00059]) {
        429
    } else {
        types::codes::INTERNAL_ERROR
    };

    JsonRpcError {
        code,
        message: message.clone(),
        data: Some(serde_json::json!({ "code": code_string })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myc_core::domain::dtos::native_error_codes::NativeErrorCodes;
    use mycelium_base::utils::errors::use_case_err;

    fn rpc_code_of(code: NativeErrorCodes) -> i32 {
        let error: Result<(), MappedErrors> =
            use_case_err("failure").with_code(code).as_error();

        mapped_errors_to_jsonrpc_error(error.unwrap_err()).code
    }

    #[test]
    fn notification_issuance_errors_are_not_internal_errors() {
        assert_eq!(
            rpc_code_of(NativeErrorCodes::MYC00035),
            types::codes::INVALID_PARAMS
        );
        assert_eq!(
            rpc_code_of(NativeErrorCodes::MYC00036),
            types::codes::FORBIDDEN
        );
        assert_eq!(
            rpc_code_of(NativeErrorCodes::MYC00037),
            types::codes::FORBIDDEN
        );
    }

    #[test]
    fn invalid_guest_flag_is_an_invalid_params_error() {
        assert_eq!(
            rpc_code_of(NativeErrorCodes::MYC00045),
            types::codes::INVALID_PARAMS
        );
    }

    #[test]
    fn invalid_guest_flags_change_is_an_invalid_params_error() {
        assert_eq!(
            rpc_code_of(NativeErrorCodes::MYC00048),
            types::codes::INVALID_PARAMS
        );
    }

    #[test]
    fn stale_guest_flags_are_a_conflict() {
        assert_eq!(rpc_code_of(NativeErrorCodes::MYC00049), 409);
    }

    #[test]
    fn telegram_identity_already_linked_is_a_conflict() {
        assert_eq!(rpc_code_of(NativeErrorCodes::MYC00050), 409);
    }

    #[test]
    fn telegram_identity_not_linked_is_an_invalid_params_error() {
        assert_eq!(
            rpc_code_of(NativeErrorCodes::MYC00051),
            types::codes::INVALID_PARAMS
        );
    }

    #[test]
    fn non_literal_secret_token_is_an_invalid_params_error() {
        assert_eq!(
            rpc_code_of(NativeErrorCodes::MYC00052),
            types::codes::INVALID_PARAMS
        );
    }

    #[test]
    fn account_email_errors_map_to_their_buckets() {
        for code in [
            NativeErrorCodes::MYC00053,
            NativeErrorCodes::MYC00054,
            NativeErrorCodes::MYC00056,
            NativeErrorCodes::MYC00057,
            NativeErrorCodes::MYC00058,
        ] {
            assert_eq!(rpc_code_of(code), 409, "code {code:?}");
        }

        assert_eq!(
            rpc_code_of(NativeErrorCodes::MYC00055),
            types::codes::INVALID_PARAMS
        );
        assert_eq!(rpc_code_of(NativeErrorCodes::MYC00059), 429);
    }
}
