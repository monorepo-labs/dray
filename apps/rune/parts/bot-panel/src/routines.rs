//! What a routine's row says of when it runs (`lib/routines.ts`).

use chrono::{DateTime, Local};
use ui_base::dray_core::routines::Routine;
use ui_base::store::time::millis;

/// "Paused", "Next in 34m", "Next 9:00 AM tomorrow", or "Due now" for one the
/// server is about to fire.
pub fn next_run(routine: &Routine, now: i64) -> String {
    if routine.paused {
        return "Paused".into();
    }
    let Some(next) = routine.next_run.as_deref() else {
        return "Not scheduled".into();
    };
    // 0 is what an unreadable stamp answers.
    let at = millis(next);
    if at == 0 {
        return "Not scheduled".into();
    }
    // Rounded half up, as `Math.round` does.
    match (at - now + 30_000).div_euclid(60_000) {
        ..=0 => "Due now".into(),
        min @ ..60 => format!("Next in {min}m"),
        _ => format!("Next {}", reset(next, now)),
    }
}

/// A coming time (`resetTime`): "9:00 AM", "9:00 AM tomorrow", "9:00 AM on Mar 4".
fn reset(stamp: &str, now: i64) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(stamp) else {
        return String::new();
    };
    let at = at.with_timezone(&Local);
    let time = at.format("%-I:%M %p");
    let Some(today) = DateTime::from_timestamp_millis(now) else {
        return time.to_string();
    };
    // Calendar days, not hours: 11pm to 1am is two hours and still "tomorrow".
    match (at.date_naive() - today.with_timezone(&Local).date_naive()).num_days() {
        ..=0 => time.to_string(),
        1 => format!("{time} tomorrow"),
        _ => format!("{time} on {}", at.format("%b %-d")),
    }
}

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// "Every 2h", "Weekdays at 09:00", as the server's `describe` says it.
pub fn schedule(routine: &Routine) -> String {
    let s = &routine.schedule;
    if let Some(m) = s.every_minutes.filter(|m| *m > 0) {
        return match m {
            m if m % 1440 == 0 => format!("Every {}d", m / 1440),
            m if m % 60 == 0 => format!("Every {}h", m / 60),
            m => format!("Every {m}m"),
        };
    }
    let mut days = s.days.clone();
    days.sort_unstable();
    days.dedup();
    let when = match &days[..] {
        [] | [0, 1, 2, 3, 4, 5, 6] => "Daily".into(),
        [0, 1, 2, 3, 4] => "Weekdays".into(),
        [5, 6] => "Weekends".into(),
        days => days
            .iter()
            .filter_map(|d| DAYS.get(*d as usize).copied())
            .collect::<Vec<_>>()
            .join(", "),
    };
    format!("{when} at {}", s.at.as_deref().unwrap_or("?"))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use ui_base::{Value, json};

    use super::*;

    #[test]
    fn reset_names_the_day_once_it_is_not_today() {
        let at = |day, hour| Local.with_ymd_and_hms(2026, 3, day, hour, 5, 0).unwrap();
        let now = at(4, 23).timestamp_millis();
        let read = |day, hour| reset(&at(day, hour).to_rfc3339(), now);
        assert_eq!(read(4, 23), "11:05 PM");
        assert_eq!(read(5, 1), "1:05 AM tomorrow");
        assert_eq!(read(6, 9), "9:05 AM on Mar 6");
        assert_eq!(reset("soon", now), "");
    }

    const NOW: &str = "2026-11-13T12:00:00Z";

    fn routine(over: Value) -> Routine {
        let mut r = json!({
            "id": "r1", "botId": "b1", "name": "PR watch", "prompt": "Check PR 970",
            "schedule": { "everyMinutes": 120, "days": [] }, "paused": false,
            "created": "2026-11-13T10:00:00Z", "nextRun": "2026-11-13T12:34:00Z", "lastResult": null,
        });
        r.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        serde_json::from_value(r).expect("a routine")
    }

    fn next(over: Value) -> String {
        next_run(&routine(over), millis(NOW))
    }

    #[test]
    fn counts_minutes_inside_the_hour() {
        assert_eq!(next(json!({})), "Next in 34m");
    }

    #[test]
    fn says_paused_over_any_time() {
        assert_eq!(next(json!({ "paused": true, "nextRun": null })), "Paused");
    }

    #[test]
    fn calls_a_run_already_past_its_time_due() {
        assert_eq!(next(json!({ "nextRun": "2026-11-13T11:59:00Z" })), "Due now");
    }

    #[test]
    fn gives_a_clock_time_past_the_hour() {
        let said = next(json!({ "nextRun": "2026-11-13T15:00:00Z" }));
        assert!(said.starts_with("Next ") && said.contains('M'), "{said}");
    }

    #[test]
    fn says_when_nothing_is_scheduled() {
        assert_eq!(next(json!({ "nextRun": null })), "Not scheduled");
        assert_eq!(next(json!({ "nextRun": "soon" })), "Not scheduled");
    }

    #[test]
    fn says_the_schedule_the_way_the_server_does() {
        let said = |s: Value| schedule(&routine(json!({ "schedule": s })));
        assert_eq!(said(json!({ "everyMinutes": 120, "days": [] })), "Every 2h");
        assert_eq!(said(json!({ "everyMinutes": 90, "days": [] })), "Every 90m");
        assert_eq!(said(json!({ "everyMinutes": 2880, "days": [] })), "Every 2d");
        assert_eq!(said(json!({ "at": "09:00", "days": [] })), "Daily at 09:00");
        assert_eq!(
            said(json!({ "at": "09:00", "days": [4, 0, 1, 2, 3] })),
            "Weekdays at 09:00"
        );
        assert_eq!(said(json!({ "at": "09:00", "days": [5, 6] })), "Weekends at 09:00");
        assert_eq!(said(json!({ "at": "09:00", "days": [2, 0] })), "Mon, Wed at 09:00");
        assert_eq!(said(json!({ "days": [] })), "Daily at ?");
    }
}
