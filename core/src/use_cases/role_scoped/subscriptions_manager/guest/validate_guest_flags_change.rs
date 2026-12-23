use crate::domain::dtos::{
    guest_flags_change::{GuestFlags, GuestFlagsChange},
    guest_flags_change_request::{
        GuestFlagsChangeRequest, RequestedGuestFlags,
    },
    native_error_codes::NativeErrorCodes,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};

/// The longest flag accepted to be added or stored, in characters
const MAX_FLAG_LENGTH: usize = 64;

/// The longest flag accepted to be removed, in characters
const MAX_REMOVED_FLAG_LENGTH: usize = 256;

/// The most items accepted in one partial list
const MAX_LIST_ITEMS: usize = 256;

/// Build the guest flags change of a request, or refuse the request
///
/// Refused with `MYC00048` when the replacing and the partial lists are
/// mixed, when one partial list has more than 256 items, when the same flag is added
/// and removed in one kind, or when a removed flag is empty or longer than 256
/// characters. An added or replacing flag outside the guest flag alphabet
/// (`^[a-z0-9][a-z0-9._:-]{0,63}$`) is refused with `MYC00045`, naming the
/// flag: it reaches downstream services in the compact license URL form
/// (`&pf=a,b`), where `,`, `&`, `=` or `?` would break the parsing. Removed
/// flags are only matched, so values stored before the alphabet can be
/// removed. Without partial lists, an omitted replacing list is empty.
pub(super) fn validate_guest_flags_change(
    request: GuestFlagsChangeRequest,
) -> Result<GuestFlagsChange, MappedErrors> {
    refuse_oversized_lists(&request)?;

    if !request.is_partial() {
        let replacement = into_guest_flags(request.replace);
        refuse_flags_outside_the_alphabet(&replacement)?;

        return Ok(GuestFlagsChange::Replace(replacement));
    }

    if request.replace.is_present() {
        return invalid_change(
            "Replacing flags (permitFlags, denyFlags) cannot be mixed with \
             partial flags (addPermitFlags, removePermitFlags, addDenyFlags, \
             removeDenyFlags)",
        );
    }

    build_partial_change(request.add, request.remove)
}

fn build_partial_change(
    add: RequestedGuestFlags,
    remove: RequestedGuestFlags,
) -> Result<GuestFlagsChange, MappedErrors> {
    let add = into_guest_flags(add);
    let remove = into_guest_flags(remove);

    refuse_added_and_removed_flags(&add.permit, &remove.permit)?;
    refuse_added_and_removed_flags(&add.deny, &remove.deny)?;
    refuse_flags_outside_the_alphabet(&add)?;
    refuse_unmatchable_removed_flags(&remove)?;

    Ok(GuestFlagsChange::Partial { add, remove })
}

fn into_guest_flags(requested: RequestedGuestFlags) -> GuestFlags {
    GuestFlags {
        permit: requested.permit.unwrap_or_default(),
        deny: requested.deny.unwrap_or_default(),
    }
}

fn refuse_oversized_lists(
    request: &GuestFlagsChangeRequest,
) -> Result<(), MappedErrors> {
    let is_oversized = [&request.add, &request.remove]
        .into_iter()
        .flat_map(|requested| [&requested.permit, &requested.deny])
        .flatten()
        .any(|list| list.len() > MAX_LIST_ITEMS);

    if !is_oversized {
        return Ok(());
    }

    invalid_change(format!(
        "A partial flag list has more than {MAX_LIST_ITEMS} items"
    ))
}

fn refuse_added_and_removed_flags(
    added: &[String],
    removed: &[String],
) -> Result<(), MappedErrors> {
    let Some(flag) = added.iter().find(|flag| removed.contains(flag)) else {
        return Ok(());
    };

    invalid_change(format!("Flag {flag:?} is both added and removed"))
}

fn refuse_unmatchable_removed_flags(
    remove: &GuestFlags,
) -> Result<(), MappedErrors> {
    let is_unmatchable = remove.permit.iter().chain(&remove.deny).any(|flag| {
        flag.is_empty() || flag.chars().count() > MAX_REMOVED_FLAG_LENGTH
    });

    if !is_unmatchable {
        return Ok(());
    }

    invalid_change(format!(
        "Flags to remove must have 1 to {MAX_REMOVED_FLAG_LENGTH} characters"
    ))
}

fn invalid_change<T>(message: impl Into<String>) -> Result<T, MappedErrors> {
    use_case_err(message.into())
        .with_code(NativeErrorCodes::MYC00048)
        .with_exp_true()
        .as_error()
}

fn refuse_flags_outside_the_alphabet(
    flags: &GuestFlags,
) -> Result<(), MappedErrors> {
    let Some(invalid_flag) = flags
        .permit
        .iter()
        .chain(&flags.deny)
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

    fn replacing(permit: &[&str], deny: &[&str]) -> GuestFlagsChangeRequest {
        GuestFlagsChangeRequest::replacing(
            Some(flags(permit)),
            Some(flags(deny)),
        )
    }

    fn requested(
        permit: Option<&[&str]>,
        deny: Option<&[&str]>,
    ) -> RequestedGuestFlags {
        RequestedGuestFlags {
            permit: permit.map(flags),
            deny: deny.map(flags),
        }
    }

    fn partial(
        add: RequestedGuestFlags,
        remove: RequestedGuestFlags,
    ) -> GuestFlagsChangeRequest {
        GuestFlagsChangeRequest {
            add,
            remove,
            ..Default::default()
        }
    }

    fn guest_flags(permit: &[&str], deny: &[&str]) -> GuestFlags {
        GuestFlags {
            permit: flags(permit),
            deny: flags(deny),
        }
    }

    fn error_of(request: GuestFlagsChangeRequest) -> MappedErrors {
        validate_guest_flags_change(request).unwrap_err()
    }

    // ? -----------------------------------------------------------------------
    // ? Replacing lists
    // ? -----------------------------------------------------------------------

    #[test]
    fn accepts_flags_of_the_alphabet() {
        let longest = "a".repeat(MAX_FLAG_LENGTH);

        let result = validate_guest_flags_change(replacing(
            &["alpha", "beta.v2", "0", "a_b:c-d", &longest],
            &["feature-01"],
        ));

        assert_eq!(
            result.unwrap(),
            GuestFlagsChange::Replace(guest_flags(
                &["alpha", "beta.v2", "0", "a_b:c-d", &longest],
                &["feature-01"],
            ))
        );
    }

    #[test]
    fn no_list_at_all_replaces_with_empty_lists() {
        let result =
            validate_guest_flags_change(GuestFlagsChangeRequest::default());

        assert_eq!(
            result.unwrap(),
            GuestFlagsChange::Replace(GuestFlags::default())
        );
    }

    #[test]
    fn an_omitted_replacing_list_is_empty() {
        let result = validate_guest_flags_change(
            GuestFlagsChangeRequest::replacing(Some(flags(&["alpha"])), None),
        );

        assert_eq!(
            result.unwrap(),
            GuestFlagsChange::Replace(guest_flags(&["alpha"], &[]))
        );
    }

    #[test]
    fn refuses_flags_outside_the_alphabet() {
        let too_long = "a".repeat(MAX_FLAG_LENGTH + 1);
        let invalid = [
            "", "Alpha", ".alpha", "-alpha", "_alpha", ":alpha", "a,b", "a&b",
            "a=b", "a?b", "a b", "flag/x", "ção", &too_long,
        ];

        for flag in invalid {
            let error = error_of(replacing(&[flag], &[]));

            assert!(error.has_str_code("MYC00045"), "{flag}");
            assert!(error.msg().contains(&format!("{flag:?}")), "{flag}");
        }
    }

    #[test]
    fn names_the_first_invalid_deny_flag() {
        let error = error_of(replacing(&["alpha"], &["beta", "Gamma", "a,b"]));

        assert!(error.msg().contains("\"Gamma\""));
        assert!(!error.msg().contains("a,b"));
    }

    // ? -----------------------------------------------------------------------
    // ? Partial lists
    // ? -----------------------------------------------------------------------

    #[test]
    fn builds_a_partial_change() {
        let result = validate_guest_flags_change(partial(
            requested(Some(&["alpha"]), None),
            requested(Some(&["Legacy Flag"]), Some(&["beta"])),
        ));

        assert_eq!(
            result.unwrap(),
            GuestFlagsChange::Partial {
                add: guest_flags(&["alpha"], &[]),
                remove: guest_flags(&["Legacy Flag"], &["beta"]),
            }
        );
    }

    #[test]
    fn an_empty_partial_list_is_still_partial() {
        let result = validate_guest_flags_change(partial(
            requested(Some(&[]), None),
            RequestedGuestFlags::default(),
        ));

        assert_eq!(
            result.unwrap(),
            GuestFlagsChange::Partial {
                add: GuestFlags::default(),
                remove: GuestFlags::default(),
            }
        );
    }

    #[test]
    fn refuses_mixed_replacing_and_partial_lists() {
        let mut request = partial(
            RequestedGuestFlags::default(),
            requested(None, Some(&["beta"])),
        );
        request.replace = requested(Some(&[]), None);

        let error = error_of(request);

        assert!(error.has_str_code("MYC00048"));
        assert!(error.msg().contains("cannot be mixed"));
    }

    #[test]
    fn refuses_the_same_flag_added_and_removed_in_one_kind() {
        let error = error_of(partial(
            requested(None, Some(&["alpha", "beta"])),
            requested(None, Some(&["beta"])),
        ));

        assert!(error.has_str_code("MYC00048"));
        assert!(error.msg().contains("\"beta\""));
    }

    #[test]
    fn accepts_the_same_flag_added_and_removed_in_different_kinds() {
        let result = validate_guest_flags_change(partial(
            requested(Some(&["alpha"]), None),
            requested(None, Some(&["alpha"])),
        ));

        assert!(result.is_ok());
    }

    #[test]
    fn refuses_lists_longer_than_the_limit() {
        let items: Vec<String> = (0..=MAX_LIST_ITEMS)
            .map(|index| format!("f{index}"))
            .collect();
        let mut longest_partial = RequestedGuestFlags::default();
        longest_partial.deny = Some(items.clone());

        for request in [
            partial(longest_partial.clone(), RequestedGuestFlags::default()),
            partial(RequestedGuestFlags::default(), longest_partial),
        ] {
            assert!(error_of(request).has_str_code("MYC00048"));
        }
    }

    #[test]
    fn accepts_partial_lists_at_the_limit() {
        let items: Vec<String> = (0..MAX_LIST_ITEMS)
            .map(|index| format!("f{index}"))
            .collect();
        let mut longest_partial = RequestedGuestFlags::default();
        longest_partial.permit = Some(items);

        let result = validate_guest_flags_change(partial(
            longest_partial,
            RequestedGuestFlags::default(),
        ));

        assert!(result.is_ok());
    }

    #[test]
    fn replacing_lists_have_no_item_limit() {
        let items: Vec<String> = (0..=MAX_LIST_ITEMS)
            .map(|index| format!("f{index}"))
            .collect();

        let result =
            validate_guest_flags_change(GuestFlagsChangeRequest::replacing(
                Some(items.clone()),
                Some(items),
            ));

        assert!(result.is_ok());
    }

    #[test]
    fn refuses_added_flags_outside_the_alphabet() {
        let error = error_of(partial(
            requested(Some(&["alpha"]), Some(&["a,b"])),
            RequestedGuestFlags::default(),
        ));

        assert!(error.has_str_code("MYC00045"));
        assert!(error.msg().contains("\"a,b\""));
    }

    #[test]
    fn accepts_any_removed_flag_up_to_the_removal_length() {
        let longest = "X".repeat(MAX_REMOVED_FLAG_LENGTH);

        let result = validate_guest_flags_change(partial(
            RequestedGuestFlags::default(),
            requested(Some(&["Legacy, flag", &longest]), Some(&["a&b"])),
        ));

        assert!(result.is_ok());
    }

    #[test]
    fn refuses_empty_or_too_long_removed_flags() {
        let too_long = "x".repeat(MAX_REMOVED_FLAG_LENGTH + 1);

        for flag in ["", too_long.as_str()] {
            let error = error_of(partial(
                RequestedGuestFlags::default(),
                requested(None, Some(&[flag])),
            ));

            assert!(error.has_str_code("MYC00048"), "{flag}");
        }
    }
}
