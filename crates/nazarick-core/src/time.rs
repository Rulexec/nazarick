//! The form of the times of Nazarick.
//!
//! The database stores each time as RFC 3339 text in UTC, with milliseconds. The text of one
//! form sorts in the order of time, thus SQLite compares the columns of times as text.

use jiff::Timestamp;

/// The format of a time in the database: RFC 3339 in UTC with milliseconds.
const RFC3339_MILLIS: &str = "%Y-%m-%dT%H:%M:%S.%3fZ";

/// Formats a time as RFC 3339 text in UTC with milliseconds, for example
/// `2026-11-26T10:00:00.123Z`.
pub fn format_rfc3339(t: Timestamp) -> String {
    t.strftime(RFC3339_MILLIS).to_string()
}

/// The current time as RFC 3339 text in UTC with milliseconds.
pub fn now_rfc3339() -> String {
    format_rfc3339(Timestamp::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_has_milliseconds_and_the_utc_offset() {
        let t = "2026-11-26T10:00:00.123456789Z"
            .parse::<Timestamp>()
            .unwrap();
        assert_eq!(format_rfc3339(t), "2026-11-26T10:00:00.123Z");
    }

    #[test]
    fn a_time_without_fraction_keeps_three_zeros() {
        let t = "2026-11-26T10:00:00Z".parse::<Timestamp>().unwrap();
        assert_eq!(format_rfc3339(t), "2026-11-26T10:00:00.000Z");
    }

    #[test]
    fn the_current_time_has_the_form_of_the_database() {
        let now = now_rfc3339();
        assert_eq!(now.len(), "2026-11-26T10:00:00.123Z".len());
        assert!(now.ends_with('Z'));
        let text = now.as_bytes();
        assert_eq!(&text[4..5], b"-");
        assert_eq!(&text[10..11], b"T");
        assert_eq!(&text[13..14], b":");
        assert_eq!(&text[19..20], b".");
        text.iter()
            .zip("2026-11-26T10:00:00.123Z".as_bytes())
            .for_each(|(byte, model)| {
                if model.is_ascii_digit() {
                    assert!(byte.is_ascii_digit(), "{now}");
                }
            });
    }
}
