use chrono::{DateTime, SecondsFormat, Utc};

/// Encode a login tracking timestamp
///
/// Always `YYYY-MM-DDTHH:MM:SS.ffffffZ`: a fixed width in UTC, so the text
/// order of two values is their time order. Ordering, the alert dedup window
/// and the retention purges compare these columns as text, which the
/// variable-width `types::timestamp_to_text` form does not guarantee.
pub(super) fn login_timestamp_to_text(moment: &DateTime<Utc>) -> String {
    moment.to_rfc3339_opts(SecondsFormat::Micros, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::timestamp_from_text;

    #[test]
    fn text_has_a_fixed_width_and_round_trips() {
        let whole_second =
            DateTime::from_timestamp_micros(1_800_000_000_000_000).unwrap();
        let with_micros =
            DateTime::from_timestamp_micros(1_800_000_000_000_001).unwrap();

        let whole_text = login_timestamp_to_text(&whole_second);
        let micros_text = login_timestamp_to_text(&with_micros);

        assert_eq!(whole_text, "2027-01-15T08:00:00.000000Z");
        assert_eq!(whole_text.len(), micros_text.len());
        assert!(whole_text < micros_text);
        assert_eq!(timestamp_from_text(&micros_text).unwrap(), with_micros);
    }
}
