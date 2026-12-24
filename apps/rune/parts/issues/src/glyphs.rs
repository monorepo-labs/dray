//! What a row draws that `ui-issues` leaves to it: pills, people and days.

use chrono::{DateTime, Datelike, Local};
use dray_core::issues::IssuePerson;
use rune::{Color, El, row};
use ui_base::theme::Theme;
use ui_base::{dray_core, faces};

/// A bordered pill: a project, a pull request, a task.
pub fn chip(edge: Color) -> El {
    row()
        .shrink_by(0.0)
        .items_center()
        .gap(4.0)
        .px(7.0)
        .py(2.0)
        .radius(999.0)
        .border(1.0, edge)
}

/// Someone's picture, over their initial until it loads.
pub fn person(look: &Theme, who: &IssuePerson, size: f32) -> El {
    faces::person_photo(look, &who.name, size, who.avatar.as_deref())
        .shrink_by(0.0)
        .a11y_hidden()
}

/// "Today", "Yesterday", then "Mar 4", with the year once it stops being obvious.
pub fn calendar_day(stamp: &str, now: i64) -> String {
    let now = DateTime::from_timestamp_millis(now).map(|t| t.with_timezone(&Local).date_naive());
    let (Ok(at), Some(today)) = (DateTime::parse_from_rfc3339(stamp), now) else {
        return String::new();
    };
    let day = at.with_timezone(&Local).date_naive();
    match (today - day).num_days() {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if day.year() == today.year() => day.format("%b %-d").to_string(),
        _ => day.format("%b %-d, %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::fixture::NOW;

    #[test]
    fn days_are_the_calendars() {
        assert_eq!(calendar_day("2026-01-01T11:00:00Z", NOW), "Today");
        assert_eq!(calendar_day("2025-12-31T12:00:00Z", NOW), "Yesterday");
        assert_eq!(calendar_day("2025-11-04T12:00:00Z", NOW), "Nov 4, 2025");
        assert_eq!(calendar_day("soon", NOW), "");
    }
}
