//! Times, counts and names as the app writes them (`lib/format.ts`).
//!
//! `now` is [`crate::App::now`], so a snapshot reads the same every run.

use chrono::{DateTime, Datelike, Local, NaiveDate};
use unicode_segmentation::UnicodeSegmentation;

pub use ui_store::time::{relative as relative_time, same_day as is_today};

fn local(ms: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&Local))
}

fn read(stamp: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|t| t.with_timezone(&Local))
}

fn short(day: NaiveDate) -> String {
    day.format("%b %-d").to_string()
}

/// A future clock time, with its day only where it needs one: a limit hit late
/// in the evening resets past midnight, and a bare "1:00 AM" would say today.
pub fn reset_time(stamp: &str, now: i64) -> String {
    let (Some(at), Some(now)) = (read(stamp), local(now)) else {
        return String::new();
    };
    let time = at.format("%-I:%M %p");
    match (at.date_naive() - now.date_naive()).num_days() {
        ..=0 => time.to_string(),
        1 => format!("{time} tomorrow"),
        _ => format!("{time} on {}", short(at.date_naive())),
    }
}

/// A day for a list read down rather than watched: "Today", "Yesterday", then
/// "Aug 23", with the year once it is not this one.
pub fn calendar_day(stamp: &str, now: i64) -> String {
    let (Some(at), Some(now)) = (read(stamp), local(now)) else {
        return String::new();
    };
    let (day, today) = (at.date_naive(), now.date_naive());
    match (today - day).num_days() {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if day.year() == today.year() => short(day),
        _ => day.format("%b %-d, %Y").to_string(),
    }
}

/// `n` over `unit` to one place, a round one without its ".0".
fn tenths(n: u64, unit: f64) -> String {
    let x = n as f64 / unit;
    // `toFixed` rounds an exact half up, where Rust rounds it to even. In
    // binary only a quarter is exact, and 0.75 goes up either way.
    let x = if x.fract() == 0.25 { x + 0.01 } else { x };
    let written = format!("{x:.1}");
    written.strip_suffix(".0").map(str::to_string).unwrap_or(written)
}

/// A token count at a glance: "847", "30.6k", "1.2M".
pub fn compact_tokens(n: u64) -> String {
    match n {
        ..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{}k", tenths(n, 1e3)),
        _ => format!("{}M", tenths(n, 1e6)),
    }
}

/// A file size at a glance, in the decimal units the system's file picker uses.
pub fn format_bytes(n: u64) -> String {
    match n {
        ..1_000 => format!("{n} B"),
        1_000..1_000_000 => format!("{} KB", tenths(n, 1e3)),
        _ => format!("{} MB", tenths(n, 1e6)),
    }
}

/// Cuts `s` to `max` UTF-16 units with an ellipsis, as React counts them, or
/// answers it whole. Never through what reads as one character.
pub fn truncate(s: &str, max: usize) -> String {
    let mut units = 0;
    for (at, drawn) in s.grapheme_indices(true) {
        units += drawn.encode_utf16().count();
        if units > max {
            return format!("{}…", &s[..at]);
        }
    }
    s.into()
}

/// The last segment of a path, for showing a project as its folder's name.
pub fn basename(path: &str) -> &str {
    let last = path.trim_end_matches('/').rsplit('/').next();
    last.filter(|name| !name.is_empty()).unwrap_or(path)
}

#[cfg(test)]
mod tests;
