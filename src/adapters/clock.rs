//! Calendar adapter: strict `YYYY-MM-DD` validation.

use jiff::civil::Date;

/// Strict `YYYY-MM-DD` validation of `date` fields.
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
}
