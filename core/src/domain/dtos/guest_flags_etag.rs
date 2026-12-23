use super::{
    guest_flags_change::GuestFlags, native_error_codes::NativeErrorCodes,
};

use mycelium_base::utils::errors::{use_case_err, MappedErrors};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

/// A content-based tag of a guest's permit and deny lists
///
/// The lowercase hex SHA-256 of the compact JSON array `[permit, deny]`, for
/// example `[["alpha","beta"],["gamma"]]`. The order of the flags is part of
/// the tag, as it is part of what is stored. A guest with no flags has the
/// tag of `[[],[]]`.
#[derive(
    Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, ToSchema,
)]
#[serde(transparent)]
pub struct GuestFlagsEtag(String);

impl GuestFlagsEtag {
    /// The tag of the given lists
    pub fn of(flags: &GuestFlags) -> Self {
        let encoded = serde_json::to_vec(&(&flags.permit, &flags.deny))
            .unwrap_or_default();

        Self(hex::encode(Sha256::digest(encoded)))
    }

    /// A tag as sent by a caller; never validated, only compared
    pub fn from_client(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The tag as text
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether a change expecting `expected` may apply to `current`
    ///
    /// Without an expected tag every change may apply.
    pub fn admits(expected: Option<&Self>, current: &GuestFlags) -> bool {
        let Some(expected) = expected else {
            return true;
        };

        *expected == Self::of(current)
    }

    /// The error refusing a change whose expected tag no longer matches
    pub fn stale_error() -> MappedErrors {
        use_case_err(
            "The guest flags changed since they were read: ifMatch does not \
             match the current flagsEtag. Nothing was written.",
        )
        .with_code(NativeErrorCodes::MYC00049)
        .with_exp_true()
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn guest_flags(permit: &[&str], deny: &[&str]) -> GuestFlags {
        GuestFlags {
            permit: permit.iter().map(|flag| flag.to_string()).collect(),
            deny: deny.iter().map(|flag| flag.to_string()).collect(),
        }
    }

    #[test]
    fn empty_lists_have_the_tag_of_two_empty_arrays() {
        assert_eq!(
            GuestFlagsEtag::of(&GuestFlags::default()).as_str(),
            "643d5437104296e21d906ecb15b2c96ad278f20cfc4af53b12bb6069bd853726"
        );
    }

    #[test]
    fn the_tag_hashes_the_compact_json_array_of_both_lists() {
        assert_eq!(
            GuestFlagsEtag::of(&guest_flags(&["alpha", "beta"], &["gamma"]))
                .as_str(),
            "43bd60be0f5fd79c9d7cc9b64f230ee1fbd386d8c3e9b07df50e56039d881aae"
        );
    }

    #[test]
    fn the_tag_is_stable_for_the_same_lists() {
        let flags = guest_flags(&["a", "b"], &["x"]);

        assert_eq!(GuestFlagsEtag::of(&flags), GuestFlagsEtag::of(&flags));
    }

    #[test]
    fn the_tag_depends_on_order_and_kind() {
        let reference = GuestFlagsEtag::of(&guest_flags(&["a", "b"], &[]));

        assert_ne!(
            reference,
            GuestFlagsEtag::of(&guest_flags(&["b", "a"], &[]))
        );
        assert_ne!(
            reference,
            GuestFlagsEtag::of(&guest_flags(&[], &["a", "b"]))
        );
        assert_ne!(
            GuestFlagsEtag::of(&guest_flags(&["a"], &["b"])),
            GuestFlagsEtag::of(&guest_flags(&["a", "b"], &[]))
        );
    }

    #[test]
    fn the_tag_serializes_as_a_plain_string() {
        let etag = GuestFlagsEtag::of(&GuestFlags::default());

        assert_eq!(
            serde_json::to_value(&etag).unwrap(),
            serde_json::json!(etag.as_str())
        );
    }

    #[test]
    fn a_missing_expected_tag_admits_any_change() {
        assert!(GuestFlagsEtag::admits(None, &guest_flags(&["a"], &[])));
    }

    #[test]
    fn only_the_current_tag_is_admitted() {
        let current = guest_flags(&["a"], &["x"]);
        let matching = GuestFlagsEtag::of(&current);
        let stale = GuestFlagsEtag::from_client("stale");

        assert!(GuestFlagsEtag::admits(Some(&matching), &current));
        assert!(!GuestFlagsEtag::admits(Some(&stale), &current));
    }

    #[test]
    fn the_stale_error_carries_myc00049() {
        let error = GuestFlagsEtag::stale_error();

        assert!(error.has_str_code(NativeErrorCodes::MYC00049.as_str()));
    }
}
