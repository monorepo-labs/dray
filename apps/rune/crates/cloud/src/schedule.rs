//! A base's auto rebuild schedule: UTC on the server, the reader's own day and
//! time here. `day` is Monday 0 to Sunday 6 either way.

use std::cmp::Ordering;

use chrono::{DateTime, Datelike, Days, Duration, Local, NaiveDateTime, TimeZone, Timelike, Utc};
pub use dray_core::byo_boat::{AutoRebuild, Every};

pub const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// The reader's local day and time as the server's UTC schedule, measured on
/// this week's dates, so a time crossing midnight moves the day with it.
pub fn auto_to_utc(local: AutoRebuild) -> AutoRebuild {
    into_utc(local, &Local::now())
}

/// The server's UTC schedule as the reader's local day and time.
pub fn auto_to_local(utc: AutoRebuild) -> AutoRebuild {
    out_of_utc(utc, &Local::now())
}

/// The day and time `auto` names in the week of `now`, on `now`'s own clock.
fn slot<Tz: TimeZone>(auto: AutoRebuild, now: &DateTime<Tz>) -> NaiveDateTime {
    let midnight = now.date_naive().and_time(chrono::NaiveTime::MIN);
    let today = now.weekday().num_days_from_monday();
    let day = u32::from(auto.day);
    let midnight = match day.cmp(&today) {
        Ordering::Less => midnight - Days::new(u64::from(today - day)),
        _ => midnight + Days::new(u64::from(day - today)),
    };
    midnight + Duration::minutes(i64::from(auto.minute))
}

fn read<Tz: TimeZone>(every: Every, at: &DateTime<Tz>) -> AutoRebuild {
    AutoRebuild {
        every,
        day: at.weekday().num_days_from_monday() as u8,
        minute: (at.hour() * 60 + at.minute()) as u16,
    }
}

fn into_utc<Tz: TimeZone>(local: AutoRebuild, now: &DateTime<Tz>) -> AutoRebuild {
    let at = slot(local, now);
    let zone = now.timezone();
    // A time the clocks skip is the one an hour on, as a browser reads it.
    let at = zone.from_local_datetime(&at).earliest();
    let at = at.or_else(|| {
        zone.from_local_datetime(&(slot(local, now) + Duration::hours(1)))
            .earliest()
    });
    at.map_or(local, |at| read(local.every, &at.with_timezone(&Utc)))
}

fn out_of_utc<Tz: TimeZone>(utc: AutoRebuild, now: &DateTime<Tz>) -> AutoRebuild {
    let at = slot(utc, &now.with_timezone(&Utc)).and_utc();
    read(utc.every, &at.with_timezone(&now.timezone()))
}

/// "03:00".
pub fn clock_time(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// A local schedule as a base row's subtitle says it: "Daily 03:00", "Mon 03:00".
pub fn auto_label(local: AutoRebuild) -> String {
    let day = match local.every {
        Every::Daily => "Daily",
        Every::Weekly => DAYS.get(usize::from(local.day)).map_or("", |d| &d[..3]),
    };
    format!("{day} {}", clock_time(local.minute))
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;

    fn auto(every: Every, day: u8, minute: u16) -> AutoRebuild {
        AutoRebuild { every, day, minute }
    }

    /// A Wednesday, on a clock `minutes` east of UTC.
    fn now(minutes: i32) -> DateTime<FixedOffset> {
        let utc: DateTime<Utc> = "2026-12-09T12:00:00Z".parse().unwrap();
        utc.with_timezone(&FixedOffset::east_opt(minutes * 60).unwrap())
    }

    #[test]
    fn a_kathmandu_monday_is_sent_as_sunday_utc_and_read_back() {
        let now = now(5 * 60 + 45);
        let local = auto(Every::Weekly, 0, 3 * 60);
        let utc = into_utc(local, &now);
        assert_eq!(utc, auto(Every::Weekly, 6, 21 * 60 + 15));
        assert_eq!(out_of_utc(utc, &now), local);
    }

    #[test]
    fn a_daily_time_keeps_across_zones() {
        let now = now(-8 * 60);
        let local = auto(Every::Daily, 0, 22 * 60);
        assert_eq!(out_of_utc(into_utc(local, &now), &now).minute, 22 * 60);
    }

    #[test]
    fn every_slot_of_the_week_survives_the_trip() {
        for zone in [-8 * 60, 0, 5 * 60 + 45, 14 * 60] {
            for (day, minute) in (0..7).flat_map(|d| [0, 180, 1439].map(|m| (d, m))) {
                let local = auto(Every::Weekly, day, minute);
                assert_eq!(out_of_utc(into_utc(local, &now(zone)), &now(zone)), local);
            }
        }
    }

    #[test]
    fn a_schedule_is_said_the_way_a_row_does() {
        assert_eq!(auto_label(auto(Every::Daily, 2, 3 * 60)), "Daily 03:00");
        assert_eq!(auto_label(auto(Every::Weekly, 0, 21 * 60 + 15)), "Mon 21:15");
    }
}
