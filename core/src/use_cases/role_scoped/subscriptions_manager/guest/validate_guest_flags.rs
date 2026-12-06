use crate::domain::dtos::native_error_codes::NativeErrorCodes;

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// The longest flag accepted, in characters
const MAX_FLAG_LENGTH: usize = 64;

/// Refuse the first permit or deny flag outside the guest flag alphabet
///
/// A flag matches `^[a-z0-9][a-z0-9._:-]{0,63}$`: it reaches downstream
/// services in the compact license URL form (`&pf=a,b`), where `,`, `&`, `=`
/// or `?` would break the parsing. Refused with `MYC00045`, naming the flag.
pub(super) fn validate_guest_flags(
    permit_flags: &[String],
    deny_flags: &[String],
) -> Result<(), MappedErrors> {
    let Some(invalid_flag) = permit_flags
        .iter()
        .chain(deny_flags)
        .find(|flag| !is_valid_guest_flag(flag))
    else {
        return Ok(());
    };

    use_case_err(format!(
        "Invalid guest flag {invalid_flag:?}: flags must match \
         ^[a-z0-9][a-z0-9._:-]{{0,63}}$"
    ))
    .with_code(NativeErrorCodes::MYC00045)
    .with_exp_true()
    .as_error()
}

fn is_valid_guest_flag(flag: &str) -> bool {
    let mut characters = flag.chars();

    let Some(first) = characters.next() else {
        return false;
    };

    flag.len() <= MAX_FLAG_LENGTH
        && is_flag_head(first)
        && characters.all(is_flag_tail)
}

fn is_flag_head(character: char) -> bool {
    character.is_ascii_lowercase() || character.is_ascii_digit()
}

fn is_flag_tail(character: char) -> bool {
    is_flag_head(character) || matches!(character, '.' | '_' | ':' | '-')
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn accepts_flags_of_the_alphabet() {
        let longest = "a".repeat(MAX_FLAG_LENGTH);

        let result = validate_guest_flags(
            &flags(&["alpha", "beta.v2", "0", "a_b:c-d", &longest]),
            &flags(&["feature-01"]),
        );

        assert!(result.is_ok());
    }

    #[test]
    fn accepts_empty_lists() {
        assert!(validate_guest_flags(&[], &[]).is_ok());
    }

    #[test]
    fn refuses_flags_outside_the_alphabet() {
        let too_long = "a".repeat(MAX_FLAG_LENGTH + 1);
        let invalid = [
            "", "Alpha", ".alpha", "-alpha", "_alpha", ":alpha", "a,b", "a&b",
            "a=b", "a?b", "a b", "flag/x", "ção", &too_long,
        ];

        for flag in invalid {
            let error =
                validate_guest_flags(&flags(&[flag]), &[]).expect_err(flag);

            assert!(error.has_str_code("MYC00045"), "{flag}");
            assert!(error.msg().contains(&format!("{flag:?}")), "{flag}");
        }
    }

    #[test]
    fn names_the_first_invalid_deny_flag() {
        let error = validate_guest_flags(
            &flags(&["alpha"]),
            &flags(&["beta", "Gamma", "a,b"]),
        )
        .unwrap_err();

        assert!(error.msg().contains("\"Gamma\""));
        assert!(!error.msg().contains("a,b"));
    }
}
