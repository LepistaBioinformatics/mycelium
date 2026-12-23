use serde::Serialize;

/// The permit and deny flags of a guest on an account
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct GuestFlags {
    /// The permit flags
    pub permit: Vec<String>,

    /// The deny flags
    pub deny: Vec<String>,
}

/// A change to the permit and deny flags of a guest
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GuestFlagsChange {
    /// Replace both lists with the given ones
    Replace(GuestFlags),

    /// Add and remove single flags, keeping the others
    Partial { add: GuestFlags, remove: GuestFlags },
}

impl GuestFlagsChange {
    /// Apply the change to the current flags of a guest
    ///
    /// `Replace` returns the replacement as given. `Partial` keeps the
    /// existing order, drops the removed flags and appends the added ones in
    /// request order. A flag already present, or repeated in the add list, is
    /// stored once; removing an absent flag is a no-op.
    pub fn apply_to(&self, current: &GuestFlags) -> GuestFlags {
        match self {
            Self::Replace(replacement) => replacement.to_owned(),
            Self::Partial { add, remove } => GuestFlags {
                permit: merge_flags(
                    &current.permit,
                    &add.permit,
                    &remove.permit,
                ),
                deny: merge_flags(&current.deny, &add.deny, &remove.deny),
            },
        }
    }
}

fn merge_flags(
    current: &[String],
    added: &[String],
    removed: &[String],
) -> Vec<String> {
    let mut merged: Vec<String> = current
        .iter()
        .filter(|flag| !removed.contains(flag))
        .cloned()
        .collect();

    for flag in added {
        if !merged.contains(flag) {
            merged.push(flag.to_owned());
        }
    }

    merged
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

    fn guest_flags(permit: &[&str], deny: &[&str]) -> GuestFlags {
        GuestFlags {
            permit: flags(permit),
            deny: flags(deny),
        }
    }

    fn partial(
        add: (&[&str], &[&str]),
        remove: (&[&str], &[&str]),
    ) -> GuestFlagsChange {
        GuestFlagsChange::Partial {
            add: guest_flags(add.0, add.1),
            remove: guest_flags(remove.0, remove.1),
        }
    }

    #[test]
    fn replace_returns_the_replacement_as_given() {
        let current = guest_flags(&["alpha"], &["beta"]);
        let replacement = guest_flags(&["gamma", "delta"], &[]);

        let result =
            GuestFlagsChange::Replace(replacement.clone()).apply_to(&current);

        assert_eq!(result, replacement);
    }

    #[test]
    fn partial_keeps_order_and_appends_in_request_order() {
        let current = guest_flags(&["c", "a"], &["z"]);

        let result =
            partial((&["b", "d"], &["y"]), (&[], &[])).apply_to(&current);

        assert_eq!(result, guest_flags(&["c", "a", "b", "d"], &["z", "y"]));
    }

    #[test]
    fn partial_does_not_duplicate_present_flags() {
        let current = guest_flags(&["a", "b"], &["x"]);

        let result =
            partial((&["b", "c"], &["x"]), (&[], &[])).apply_to(&current);

        assert_eq!(result, guest_flags(&["a", "b", "c"], &["x"]));
    }

    #[test]
    fn partial_stores_a_repeated_added_flag_once() {
        let result = partial((&["a", "b", "a"], &["x", "x"]), (&[], &[]))
            .apply_to(&GuestFlags::default());

        assert_eq!(result, guest_flags(&["a", "b"], &["x"]));
    }

    #[test]
    fn partial_ignores_absent_removals() {
        let current = guest_flags(&["a"], &["x"]);

        let result =
            partial((&[], &[]), (&["zzz"], &["yyy"])).apply_to(&current);

        assert_eq!(result, current);
    }

    #[test]
    fn partial_removes_and_keeps_the_others_in_order() {
        let current = guest_flags(&["a", "b", "c"], &["x", "y"]);

        let result =
            partial((&["d"], &[]), (&["b"], &["x"])).apply_to(&current);

        assert_eq!(result, guest_flags(&["a", "c", "d"], &["y"]));
    }

    #[test]
    fn partial_starts_from_empty_lists() {
        let result = partial((&["a"], &["x"]), (&["b"], &[]))
            .apply_to(&GuestFlags::default());

        assert_eq!(result, guest_flags(&["a"], &["x"]));
    }

    #[test]
    fn partial_can_empty_a_list() {
        let current = guest_flags(&["a"], &["x"]);

        let result = partial((&[], &[]), (&["a"], &["x"])).apply_to(&current);

        assert_eq!(result, GuestFlags::default());
    }

    #[test]
    fn partial_changes_only_the_kind_named() {
        let current = guest_flags(&["shared"], &["shared"]);

        let result = partial((&[], &[]), (&["shared"], &[])).apply_to(&current);

        assert_eq!(result, guest_flags(&[], &["shared"]));
    }
}
