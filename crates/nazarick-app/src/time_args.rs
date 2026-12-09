//! The time arguments of the methods and of the CLI commands.
//!
//! A time argument accepts two forms:
//!
//! - RFC 3339 text, for example `2026-11-26T10:00:00Z` or `2026-11-26T12:00:00+02:00`;
//! - a date, for example `2026-11-26`: the start of that day in UTC.
//!
//! The result is always RFC 3339 text in UTC with milliseconds, the form of the database.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nazarick_core::error::{Error, Result};
use nazarick_core::time::format_rfc3339;

use crate::clock::Clock;

/// The format of a date argument.
const DATE_FORMAT: &str = "%Y-%m-%d";

/// The current time from `clock`, as RFC 3339 text in UTC with milliseconds, for example
/// `2026-11-26T10:00:00.123Z`.
pub fn now_rfc3339(clock: &dyn Clock) -> String {
    format_rfc3339(clock.now())
}

/// Reads the time argument `s` (see the module). The error of a bad value names the field
/// `time`.
pub fn parse_time(s: &str) -> Result<String> {
    parse_time_field("time", s)
}

/// Reads the time argument `s` (see the module). The error of a bad value is an
/// `invalid_argument` error for the field `field`.
pub fn parse_time_field(field: &str, s: &str) -> Result<String> {
    let text = s.trim();
    let time = match text.parse::<Timestamp>() {
        Ok(time) => Some(time),
        Err(_) => match parse_date(text) {
            Some(date) => date
                .to_zoned_datetime(TimeZone::UTC)
                .ok()
                .map(|zoned| zoned.timestamp()),
            None => None,
        },
    };
    time.map(format_rfc3339).ok_or_else(|| {
        Error::invalid(
            field,
            format!(
                "The time `{text}` is not RFC 3339 text (for example `2026-11-26T10:00:00Z`) \
                 or a date (for example `2026-11-26`)."
            ),
        )
    })
}

/// The date of a text in the form `YYYY-MM-DD`, or `None` when the text has another form or
/// is not a date.
fn parse_date(text: &str) -> Option<Date> {
    let bytes = text.as_bytes();
    let shaped = bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-';
    if !shaped {
        return None;
    }
    Date::strptime(DATE_FORMAT, text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::error::ErrorCode;

    #[test]
    fn rfc3339_text_becomes_utc_with_milliseconds() {
        assert_eq!(
            parse_time("2026-11-26T10:00:00Z").unwrap(),
            "2026-11-26T10:00:00.000Z"
        );
        assert_eq!(
            parse_time("2026-11-26T10:00:00.123456Z").unwrap(),
            "2026-11-26T10:00:00.123Z"
        );
        // An offset becomes UTC.
        assert_eq!(
            parse_time("2026-11-26T12:00:00+02:00").unwrap(),
            "2026-11-26T10:00:00.000Z"
        );
        // The spaces around the argument do not count.
        assert_eq!(
            parse_time("  2026-11-26T10:00:00Z ").unwrap(),
            "2026-11-26T10:00:00.000Z"
        );
    }

    #[test]
    fn a_date_is_the_start_of_the_day_in_utc() {
        assert_eq!(
            parse_time("2026-11-26").unwrap(),
            "2026-11-26T00:00:00.000Z"
        );
    }

    #[test]
    fn a_bad_time_is_an_invalid_argument_with_the_field() {
        for bad in [
            "",
            "yesterday",
            "2026-13-40",
            "2026-11",
            "2026-11-26x",
            "26.11.2026",
        ] {
            let error = parse_time(bad).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument, "{bad}");
            assert_eq!(error.details["field"], "time", "{bad}");
        }
        let error = parse_time_field("since", "nope").unwrap_err();
        assert_eq!(error.details["field"], "since");
    }

    #[test]
    fn now_rfc3339_uses_the_clock() {
        struct Fixed(Timestamp);
        impl Clock for Fixed {
            fn now(&self) -> Timestamp {
                self.0
            }
        }
        let clock = Fixed("2026-11-26T10:00:00.5Z".parse().unwrap());
        assert_eq!(now_rfc3339(&clock), "2026-11-26T10:00:00.500Z");
    }
}
