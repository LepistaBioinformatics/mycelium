use super::guest_flags_change::GuestFlags;

use serde::Serialize;

/// The flags a change added and removed, per kind
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct GuestFlagsDiff {
    /// The flags present after the change and absent before it
    pub added: GuestFlags,

    /// The flags present before the change and absent after it
    pub removed: GuestFlags,
}

impl GuestFlagsDiff {
    /// Compare two sets of lists, keeping the order of each list
    pub fn between(previous: &GuestFlags, current: &GuestFlags) -> Self {
        Self {
            added: GuestFlags {
                permit: missing_from(&current.permit, &previous.permit),
                deny: missing_from(&current.deny, &previous.deny),
            },
            removed: GuestFlags {
                permit: missing_from(&previous.permit, &current.permit),
                deny: missing_from(&previous.deny, &current.deny),
            },
        }
    }
}

/// The flags of `flags` that `other` does not hold
fn missing_from(flags: &[String], other: &[String]) -> Vec<String> {
    flags
        .iter()
        .filter(|flag| !other.contains(flag))
        .cloned()
        .collect()
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn guest_flags(permit: &[&str], deny: &[&str]) -> GuestFlags {
        let strings = |values: &[&str]| {
            values.iter().map(|value| value.to_string()).collect()
        };

        GuestFlags {
            permit: strings(permit),
            deny: strings(deny),
        }
    }

    #[test]
    fn reports_added_and_removed_flags_per_kind() {
        let diff = GuestFlagsDiff::between(
            &guest_flags(&["alpha", "beta"], &["gamma"]),
            &guest_flags(&["beta", "delta", "epsilon"], &["alpha"]),
        );

        assert_eq!(diff.added, guest_flags(&["delta", "epsilon"], &["alpha"]));
        assert_eq!(diff.removed, guest_flags(&["alpha"], &["gamma"]));
    }

    #[test]
    fn a_flag_moved_between_kinds_is_removed_from_one_and_added_to_the_other() {
        let diff = GuestFlagsDiff::between(
            &guest_flags(&["feature-01"], &[]),
            &guest_flags(&[], &["feature-01"]),
        );

        assert_eq!(diff.added, guest_flags(&[], &["feature-01"]));
        assert_eq!(diff.removed, guest_flags(&["feature-01"], &[]));
    }

    #[test]
    fn reordering_the_same_flags_is_an_empty_diff() {
        let diff = GuestFlagsDiff::between(
            &guest_flags(&["alpha", "beta"], &[]),
            &guest_flags(&["beta", "alpha"], &[]),
        );

        assert_eq!(diff, GuestFlagsDiff::default());
    }
}
