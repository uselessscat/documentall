//! Clock adapter: `YYYY-MM-DD` validation and UTC "today" computation.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;

/// Strict `YYYY-MM-DD` validation shared by the CLI (`--as-of`) and the
/// validation of `date` fields / `valid_until` source dates.
pub fn validate_date_literal(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 {
        return false;
    }
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    for (idx, byte) in bytes.iter().enumerate() {
        if idx == 4 || idx == 7 {
            continue;
        }
        if !byte.is_ascii_digit() {
            return false;
        }
    }
    let Ok(date) = value.parse::<Date>() else {
        return false;
    };
    if date.year() < 1 {
        return false;
    }
    // Guard against alternative renderings (expanded years, signs, etc.).
    date.to_string() == value
}

pub fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let date = days_since_epoch
        .checked_mul(86_400)
        .and_then(|seconds| Timestamp::from_second(seconds).ok())
        .map(|timestamp| timestamp.to_zoned_datetime(TimeZone::UTC).date())
        .unwrap_or_else(|| Date::new(1970, 1, 1).expect("1970-01-01 is a valid date"));
    (
        i64::from(date.year()),
        date.month() as u32,
        date.day() as u32,
    )
}

pub fn today_utc() -> String {
    let date = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// Effective `as_of` value: validate the explicit literal or default to today.
pub fn effective_as_of(raw: Option<&str>) -> Result<String, String> {
    match raw {
        Some(value) => {
            if validate_date_literal(value) {
                Ok(value.to_string())
            } else {
                Err(format!(
                    "invalid --as-of '{value}': expected a valid YYYY-MM-DD"
                ))
            }
        }
        None => Ok(today_utc()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_real_calendar_dates_and_leap_days() {
        assert!(validate_date_literal("2024-02-29"));
        assert!(validate_date_literal("2000-02-29"));
        assert!(validate_date_literal("0001-01-01"));
        assert!(validate_date_literal("2026-12-22"));
    }

    #[test]
    fn rejects_non_leap_and_invalid_calendar_dates() {
        for value in [
            "2025-02-29",
            "1900-02-29",
            "2027-02-30",
            "2027-13-01",
            "2027-00-10",
            "2027-04-31",
            "2027-12-32",
        ] {
            assert!(!validate_date_literal(value), "value={value}");
        }
    }

    #[test]
    fn rejects_non_strict_formats_and_year_zero() {
        for value in [
            "0000-01-01",
            "2027-1-1",
            "2027-01-1",
            "2027-1-01",
            "2027-01-01T00:00:00Z",
            "2027-01-01T00:00:00[UTC]",
            "2027/01/01",
            "20270101",
            "2027-01-01 ",
            " 2027-01-01",
            "2027-01-0a",
            "abc",
            "",
        ] {
            assert!(!validate_date_literal(value), "value={value}");
        }
    }

    #[test]
    fn civil_conversion_matches_known_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }

    #[test]
    fn today_is_a_valid_utc_date() {
        let today = today_utc();
        assert!(validate_date_literal(&today), "today={today}");
    }

    #[test]
    fn effective_as_of_validates_or_defaults() {
        assert_eq!(
            effective_as_of(Some("2024-02-29")),
            Ok("2024-02-29".to_string())
        );
        assert!(effective_as_of(Some("2025-02-29")).is_err());
        assert!(effective_as_of(Some("0000-01-01")).is_err());
        assert!(validate_date_literal(&effective_as_of(None).unwrap()));
    }
}
