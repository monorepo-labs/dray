//! The holiday days and the reader's pick, for the scene and for Settings' switch
//! (`lib/holiday.ts`, `hooks/useHoliday.ts`).

use std::sync::OnceLock;

use chrono::{DateTime, Datelike, Local, NaiveDate};

use crate::App;

const MODE: &str = "dray.holidayMode";

/// A day of any year, as month and day.
pub type Day = (u32, u32);

/// The holiday days, both included, in the reader's own time zone. The last may
/// fall before the first in the calendar: the days then run over new year.
pub const FIRST_DAY: Day = (12, 24);
pub const LAST_DAY: Day = (1, 3);

/// Whether `now` falls on a day from `first` through `last`.
pub fn in_days(now: NaiveDate, first: Day, last: Day) -> bool {
    let today = (now.month(), now.day());
    if first <= last {
        first <= today && today <= last
    } else {
        first <= today || today <= last
    }
}

/// What the last look at the calendar said.
#[derive(Default)]
struct Days(bool);

/// See [`horizon`].
#[derive(Default)]
struct Horizon([f32; 2]);

/// How far up the new task page, in points, its snow hides all that lies behind it,
/// and where on the whole it ends against the sky. Zero where the scene is not there.
pub fn horizon(app: &App) -> [f32; 2] {
    app.part::<Horizon>().map_or([0.0; 2], |up| up.0)
}

/// Says where [`horizon`] is, and answers whether it moved.
pub fn set_horizon(app: &mut App, up: [f32; 2]) -> bool {
    std::mem::replace(&mut app.part_mut::<Horizon>().0, up) != up
}

/// Whether today is a holiday day: the scene, its button and its switch exist.
/// A dev build can pretend it is, with `DRAY_HOLIDAY=1` or `dray.pretendHoliday`.
///
/// As of the last [`check`], so nothing comes or goes at midnight under the reader.
pub fn days(app: &App) -> bool {
    app.part::<Days>().map_or_else(|| now(app, app.now), |days| days.0)
}

/// Looks at the calendar again. Called as the window comes back, and by each page
/// showing any of it as it opens.
pub fn check(app: &mut App) {
    let at = match app.handle() {
        Some(_) => ui_store::time::now_millis(),
        None => app.now,
    };
    let is = now(app, at);
    app.part_mut::<Days>().0 = is;
}

fn now(app: &App, at: i64) -> bool {
    pretends(app)
        || DateTime::from_timestamp_millis(at)
            .is_some_and(|now| in_days(now.with_timezone(&Local).date_naive(), FIRST_DAY, LAST_DAY))
}

/// `DRAY_HOLIDAY`, in a dev build: `1`, or `moves` or `still` to force how the scene is drawn.
pub fn asked() -> Option<&'static str> {
    static ASKED: OnceLock<Option<String>> = OnceLock::new();
    let read = || {
        std::env::var("DRAY_HOLIDAY")
            .ok()
            .filter(|v| cfg!(debug_assertions) && !v.is_empty())
    };
    ASKED.get_or_init(read).as_deref()
}

fn pretends(app: &App) -> bool {
    cfg!(debug_assertions) && (asked().is_some() || app.prefs.bool("dray.pretendHoliday") == Some(true))
}

/// Whether the reader has holiday mode on. It is until they turn it off.
pub fn mode(app: &App) -> bool {
    app.prefs.bool(MODE).unwrap_or(true)
}

/// Turns holiday mode on or off, and remembers it.
pub fn set_mode(app: &mut App, on: bool) {
    app.prefs.set(MODE, on);
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDateTime, TimeZone};

    use super::*;

    fn at(y: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, month, day).unwrap()
    }

    fn holiday(now: NaiveDate) -> bool {
        in_days(now, FIRST_DAY, LAST_DAY)
    }

    /// The app, its clock at a local time.
    fn app_at(day: NaiveDate, h: u32, m: u32, s: u32) -> App {
        let local: NaiveDateTime = day.and_hms_opt(h, m, s).unwrap();
        let mut app = App::bare();
        app.now = Local.from_local_datetime(&local).unwrap().timestamp_millis();
        app
    }

    #[test]
    fn run_from_dec_24_through_jan_3() {
        assert_eq!(FIRST_DAY, (12, 24));
        assert_eq!(LAST_DAY, (1, 3));
    }

    #[test]
    fn include_both_ends_to_the_second_local_time() {
        assert!(!days(&app_at(at(2026, 12, 23), 23, 59, 59)));
        assert!(days(&app_at(at(2026, 12, 24), 0, 0, 0)));
        assert!(days(&app_at(at(2027, 1, 3), 23, 59, 59)));
        assert!(!days(&app_at(at(2027, 1, 4), 0, 0, 0)));
    }

    #[test]
    fn carry_across_the_new_year() {
        assert!(holiday(at(2026, 12, 31)));
        assert!(holiday(at(2027, 1, 1)));
    }

    #[test]
    fn leave_the_rest_of_the_year_alone() {
        for month in 2..=11 {
            assert!(!holiday(at(2026, month, 24)));
        }
        assert!(!holiday(at(2026, 1, 24)));
        assert!(!holiday(at(2026, 12, 3)));
    }

    #[test]
    fn also_take_a_range_inside_one_year() {
        let (first, last) = ((12, 24), (12, 26));
        assert!(in_days(at(2026, 12, 26), first, last));
        assert!(!in_days(at(2026, 12, 27), first, last));
        assert!(!in_days(at(2027, 1, 1), first, last));
    }

    #[test]
    fn passing_midnight_changes_nothing_until_it_is_looked_at() {
        let mut app = app_at(at(2027, 1, 3), 23, 59, 59);
        check(&mut app);
        app.now += 60_000;
        assert!(days(&app));
        check(&mut app);
        assert!(!days(&app));
    }

    #[test]
    fn on_until_turned_off() {
        let mut app = App::bare();
        assert!(mode(&app));
        set_mode(&mut app, false);
        assert!(!mode(&app));
    }
}
