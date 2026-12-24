//! Timestamps as the lists read them (`lib/format.ts`).

use chrono::{DateTime, Local, SecondsFormat, TimeZone, Utc};

/// An RFC3339 stamp in unix milliseconds. 0 where it doesn't parse, which sorts last.
pub fn millis(stamp: &str) -> i64 {
    DateTime::parse_from_rfc3339(stamp).map_or(0, |t| t.timestamp_millis())
}

pub fn now_millis() -> i64 {
    Utc::now().timestamp_millis()
}

/// Unix milliseconds as an RFC3339 stamp, as the server writes its own.
pub fn rfc3339(ms: i64) -> String {
    let at = DateTime::from_timestamp_millis(ms).unwrap_or_default();
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// A wall clock with its UTC offset, as `send_msg`'s `sentAt`: a bot is told
/// the reader's own time, not its server's.
pub fn wall_clock<Z: TimeZone<Offset: std::fmt::Display>>(at: DateTime<Z>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, false)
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

/// A clock time still to come: "3:01 PM", with "tomorrow" or "on Mar 4" once
/// it is not today. Calendar days, so 1 AM is tomorrow from 11 PM.
pub fn reset(stamp: &str, now: i64) -> String {
    let local = |ms| DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&Local));
    let (Ok(at), Some(now)) = (DateTime::parse_from_rfc3339(stamp), local(now)) else {
        return String::new();
    };
    let at = at.with_timezone(&Local);
    let time = at.format("%-I:%M %p");
    match (at.date_naive() - now.date_naive()).num_days() {
        ..=0 => time.to_string(),
        1 => format!("{time} tomorrow"),
        _ => format!("{time} on {}", at.format("%b %-d")),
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
    fn a_reset_names_the_day_only_past_today() {
        let local = |s: &str| {
            let t = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap();
            t.and_local_timezone(Local).unwrap().fixed_offset()
        };
        let now = local("2026-03-04 23:00").timestamp_millis();
        for (at, want) in [
            ("2026-03-04 23:30", "11:30 PM"),
            ("2026-03-04 22:00", "10:00 PM"),
            ("2026-03-05 01:01", "1:01 AM tomorrow"),
            ("2026-03-06 12:00", "12:00 PM on Mar 6"),
        ] {
            assert_eq!(reset(&local(at).to_rfc3339(), now), want);
        }
        assert_eq!(reset("soon", now), "");
    }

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

    #[test]
    fn the_wall_clock_carries_its_offset_and_names_the_same_instant() {
        let zone = chrono::FixedOffset::east_opt(2 * 3600).unwrap();
        let at = zone.with_ymd_and_hms(2026, 11, 24, 9, 5, 0).unwrap();
        let sent = wall_clock(at);
        assert_eq!(sent, "2026-11-24T09:05:00+02:00");
        assert_eq!(millis(&sent), at.timestamp_millis());
        assert_eq!(wall_clock(at.with_timezone(&Utc)), "2026-11-24T07:05:00+00:00");
        assert_eq!(rfc3339(millis(&sent)), "2026-11-24T07:05:00.000Z");
    }
}
