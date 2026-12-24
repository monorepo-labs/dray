use chrono::TimeZone;

use super::*;

fn ms(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    Local.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap().timestamp_millis()
}

fn stamp(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> String {
    Local
        .with_ymd_and_hms(y, mo, d, h, mi, 0)
        .unwrap()
        .to_utc()
        .to_rfc3339()
}

/// A known afternoon: every case is about which side of a midnight a stamp falls.
fn now() -> i64 {
    ms(2026, 8, 27, 14, 0)
}

#[test]
fn names_the_two_days_that_have_names() {
    assert_eq!(calendar_day(&stamp(2026, 8, 27, 9, 0), now()), "Today");
    assert_eq!(calendar_day(&stamp(2026, 8, 26, 23, 30), now()), "Yesterday");
}

#[test]
fn counts_midnights_not_hours() {
    let now = ms(2026, 8, 27, 1, 0);
    assert_eq!(calendar_day(&stamp(2026, 8, 26, 23, 0), now), "Yesterday");
    assert_eq!(calendar_day(&stamp(2026, 8, 27, 0, 30), now), "Today");
}

#[test]
fn falls_back_to_a_date_past_yesterday() {
    assert_eq!(calendar_day(&stamp(2026, 8, 23, 12, 0), now()), "Aug 23");
}

#[test]
fn adds_the_year_only_once_it_stops_being_obvious() {
    assert_eq!(calendar_day(&stamp(2025, 8, 23, 12, 0), now()), "Aug 23, 2025");
}

#[test]
fn is_empty_for_something_that_is_not_a_date() {
    assert_eq!(calendar_day("not a date", now()), "");
    assert_eq!(reset_time("not a date", now()), "");
}

#[test]
fn reads_a_future_stamp_as_today() {
    assert_eq!(calendar_day(&stamp(2026, 8, 28, 9, 0), now()), "Today");
}

#[test]
fn a_reset_names_its_day_only_where_it_needs_one() {
    assert_eq!(reset_time(&stamp(2026, 8, 27, 18, 5), now()), "6:05 PM");
    assert_eq!(reset_time(&stamp(2026, 8, 28, 1, 0), now()), "1:00 AM tomorrow");
    assert_eq!(reset_time(&stamp(2026, 9, 1, 0, 30), now()), "12:30 AM on Sep 1");
}

/// Expected strings are what `toFixed(1)` gives in Node.
#[test]
fn counts_round_as_react_rounds_them() {
    let tokens = [
        (847, "847"),
        (1_000, "1k"),
        (1_250, "1.3k"),
        (30_649, "30.6k"),
        (999_999, "1000k"),
        (1_200_000, "1.2M"),
    ];
    for (n, want) in tokens {
        assert_eq!(compact_tokens(n), want, "{n}");
    }
    let sizes = [
        (12, "12 B"),
        (1_500, "1.5 KB"),
        (2_000_000, "2 MB"),
        (2_340_000, "2.3 MB"),
    ];
    for (n, want) in sizes {
        assert_eq!(format_bytes(n), want, "{n}");
    }
}

#[test]
fn cuts_at_the_limit_and_leaves_a_short_string_whole() {
    assert_eq!(truncate("abcdef", 3), "abc…");
    assert_eq!(truncate("abc", 3), "abc");
}

#[test]
fn never_cuts_through_an_emoji() {
    assert_eq!(truncate("ab😀cd", 3), "ab…");
    assert_eq!(truncate("ab😀cd", 4), "ab😀…");
    assert_eq!(truncate("ab👩‍🚀cd", 5), "ab…");
}

#[test]
fn a_project_is_its_folders_name() {
    assert_eq!(basename("/home/dev/dray/"), "dray");
    assert_eq!(basename("dray"), "dray");
    assert_eq!(basename("/"), "/");
}
