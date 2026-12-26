//! Due date input: whatever English the user types, turned into a date
//!
//! The reading is done by the `parse_datetime` crate (GNU `date -d` syntax:
//! `2026-01-31 14:30`, `jan 31 5pm`, `friday`, `next fri 9am`, `tomorrow`,
//! `3 days`, `+2 weeks`, ...). [`normalize`] first rewrites a few common
//! phrasings that syntax lacks (`in 3 days`, `tomorrow at 5pm`, `noon`,
//! `31st`, `+3d`, day-first `31/01/2026`). Missing parts come from `default`,
//! which dooit sets to today at 00:00, so `tomorrow` has no time of day.

use chrono::{NaiveDate, NaiveDateTime};
use jiff::tz::TimeZone;
use parse_datetime::{ParsedDateTime, parse_datetime_at_date};

/// Parses `text`, filling in missing parts from `default`; `None` if invalid
pub fn parse_datetime(text: &str, default: NaiveDateTime) -> Option<NaiveDateTime> {
    let text = normalize(text);
    if text.is_empty() {
        return None;
    }
    let tz = TimeZone::system();
    let base = to_civil(default)?.to_zoned_datetime(tz.clone()).ok()?;
    match parse_datetime_at_date(base, text.as_str()).ok()? {
        ParsedDateTime::InRange(parsed) => from_civil(parsed.with_time_zone(tz).datetime()),
        // years beyond what a date can hold
        ParsedDateTime::Extended(_) => None,
    }
}

/// Rewrites common phrasings into ones `parse_datetime` reads
fn normalize(text: &str) -> String {
    let lower = text.trim().to_lowercase();
    let lower = lower.strip_suffix(" from now").unwrap_or(&lower);
    let mut words: Vec<String> = Vec::new();
    for (i, word) in lower.split_whitespace().enumerate() {
        match word {
            // "in 3 days", "tomorrow at 5pm", "on friday"
            "in" if i == 0 => {}
            "at" | "on" => {}
            "noon" | "midday" => words.push("12:00".into()),
            "midnight" => words.push("00:00".into()),
            _ => words.extend(rewrite_word(word)),
        }
    }
    words.join(" ")
}

/// `31st` → `31`, `+3d` → `+3 days`, `31/01/2026` → `01/31/2026`
fn rewrite_word(word: &str) -> Vec<String> {
    let digits = word.trim_start_matches('+');
    let number_len = digits.chars().take_while(char::is_ascii_digit).count();
    if number_len > 0 {
        let (number, rest) = digits.split_at(number_len);
        if matches!(rest, "st" | "nd" | "rd" | "th") {
            return vec![number.into()];
        }
        let unit = match rest {
            "d" => Some("days"),
            "w" => Some("weeks"),
            "h" => Some("hours"),
            "y" => Some("years"),
            _ => None,
        };
        if let Some(unit) = unit {
            return vec![format!("+{number}"), unit.into()];
        }
    }
    vec![day_first(word).unwrap_or_else(|| word.to_string())]
}

/// GNU syntax reads `a/b/c` month first; a first number over 12 can only be a
/// day, so it's swapped (`31/01/2026` → `01/31/2026`)
fn day_first(word: &str) -> Option<String> {
    let mut parts = word.split('/');
    let first = parts.next()?;
    let second = parts.next()?;
    let day: u32 = first.parse().ok()?;
    let month: u32 = second.parse().ok()?;
    if day <= 12 || month > 12 {
        return None;
    }
    let mut swapped = vec![second, first];
    swapped.extend(parts);
    Some(swapped.join("/"))
}

fn to_civil(at: NaiveDateTime) -> Option<jiff::civil::DateTime> {
    use chrono::{Datelike, Timelike};
    jiff::civil::DateTime::new(
        i16::try_from(at.year()).ok()?,
        i8::try_from(at.month()).ok()?,
        i8::try_from(at.day()).ok()?,
        i8::try_from(at.hour()).ok()?,
        i8::try_from(at.minute()).ok()?,
        i8::try_from(at.second()).ok()?,
        0,
    )
    .ok()
}

fn from_civil(at: jiff::civil::DateTime) -> Option<NaiveDateTime> {
    NaiveDate::from_ymd_opt(
        at.year().into(),
        at.month().try_into().ok()?,
        at.day().try_into().ok()?,
    )?
    .and_hms_opt(
        at.hour().try_into().ok()?,
        at.minute().try_into().ok()?,
        at.second().try_into().ok()?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Friday 25 December 2026, 00:00 (what dooit passes: today at midnight)
    fn today() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 25)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
    }

    fn parse(text: &str) -> Option<String> {
        parse_datetime(text, today()).map(|d| d.format("%Y-%m-%d %H:%M").to_string())
    }

    #[test]
    fn reads_written_dates_and_times() {
        for (text, want) in [
            ("2026-01-31", "2026-01-31 00:00"),
            ("2026-01-31 14:30", "2026-01-31 14:30"),
            ("2027-03-04 10:15 am", "2027-03-04 10:15"),
            ("31 jan", "2026-01-31 00:00"),
            ("jan 31", "2026-01-31 00:00"),
            ("Jan 31 5pm", "2026-01-31 17:00"),
            ("31 jan 2027", "2027-01-31 00:00"),
            ("January 31st", "2026-01-31 00:00"),
            ("5pm", "2026-12-25 17:00"),
            ("14:30", "2026-12-25 14:30"),
            ("noon", "2026-12-25 12:00"),
            ("31.01.2026", "2026-01-31 00:00"),
        ] {
            assert_eq!(parse(text).as_deref(), Some(want), "{text}");
        }
    }

    #[test]
    fn slashes_are_month_first_unless_the_first_number_is_a_day() {
        assert_eq!(parse("01/02/2026").as_deref(), Some("2026-01-02 00:00"));
        assert_eq!(parse("31/01/2026").as_deref(), Some("2026-01-31 00:00"));
    }

    #[test]
    fn reads_relative_english() {
        for (text, want) in [
            ("today", "2026-12-25 00:00"),
            ("tomorrow", "2026-12-26 00:00"),
            ("tomorrow 5pm", "2026-12-26 17:00"),
            ("tomorrow at 5pm", "2026-12-26 17:00"),
            ("monday", "2026-12-28 00:00"),
            ("next fri 9am", "2027-01-01 09:00"),
            ("on monday", "2026-12-28 00:00"),
            ("next week", "2027-01-01 00:00"),
            ("next month", "2027-01-25 00:00"),
            ("3 days", "2026-12-28 00:00"),
            ("in 3 days", "2026-12-28 00:00"),
            ("in 2 weeks", "2027-01-08 00:00"),
            ("3 days from now", "2026-12-28 00:00"),
            ("+3d", "2026-12-28 00:00"),
            ("2w", "2027-01-08 00:00"),
            ("3 days ago", "2026-12-22 00:00"),
        ] {
            assert_eq!(parse(text).as_deref(), Some(want), "{text}");
        }
    }

    #[test]
    fn nonsense_and_empty_input_are_invalid() {
        for text in ["", "   ", "someday", "the 99th of never", "13/13/2026"] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
