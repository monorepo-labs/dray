//! Timestamps as the lists read them (`lib/format.ts`).

use chrono::{DateTime, Local};

/// An RFC3339 stamp in unix milliseconds. 0 where it doesn't parse, which sorts last.
pub fn millis(stamp: &str) -> i64 {
    DateTime::parse_from_rfc3339(stamp).map_or(0, |t| t.timestamp_millis())
}

pub fn now_millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Now, as the index stamps it.
pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// "now", "4m", "3h", "2d", then "Mar 4".
pub fn relative(stamp: &str, now: i64) -> String {
    let Ok(then) = DateTime::parse_from_rfc3339(stamp) else {
        return String::new();
    };
    // Rounded half up, as `Math.round` does.
    let secs = (now - then.timestamp_millis() + 500).div_euclid(1000);
    match secs {
        ..60 => "now".into(),
        ..3600 => format!("{}m", secs / 60),
        ..86_400 => format!("{}h", secs / 3600),
        ..604_800 => format!("{}d", secs / 86_400),
        _ => then.with_timezone(&Local).format("%b %-d").to_string(),
    }
}

/// Whether both fall on one local calendar day: 11pm is yesterday by 1am.
pub fn same_day(stamp: &str, now: i64) -> bool {
    let local = |ms: i64| DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&Local).date_naive());
    DateTime::parse_from_rfc3339(stamp).is_ok_and(|t| local(t.timestamp_millis()) == local(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_steps_through_its_units() {
        let at = "2026-03-04T12:00:00Z";
        let then = millis(at);
        for (secs, want) in [
            (-5, "now"),
            (59, "now"),
            (60, "1m"),
            (3599, "59m"),
            (7200, "2h"),
            (172_800, "2d"),
            (604_800, "Mar 4"),
        ] {
            assert_eq!(relative(at, then + secs * 1000), want, "{secs}s");
        }
        assert_eq!(relative("soon", then), "");
    }
}
