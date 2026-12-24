//! Timestamps as the lists read them (`lib/format.ts`).

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone, Timelike, Utc};
use icu_calendar::Gregorian;
use icu_datetime::fieldsets::enums::DateFieldSet;
use icu_datetime::fieldsets::{MD, T, YMD};
use icu_datetime::input::{Date, Time};
use icu_datetime::pattern::{DateTimePattern, FixedCalendarDateTimeNames};
use icu_datetime::{DateTimeFormatterPreferences, FixedCalendarDateTimeFormatter, NoCalendarFormatter};
use icu_locale_core::Locale;
use writeable::TryWriteable;

/// A pattern, with the month names it writes.
struct Dates {
    names: FixedCalendarDateTimeNames<Gregorian, DateFieldSet>,
    pattern: DateTimePattern,
}

impl Dates {
    fn of(prefs: DateTimeFormatterPreferences, pattern: &str) -> Option<Dates> {
        let pattern = DateTimePattern::try_from_pattern_str(pattern).ok()?;
        let mut names = FixedCalendarDateTimeNames::try_new(prefs).ok()?;
        names.include_for_pattern(&pattern).ok()?;
        Some(Dates { names, pattern })
    }

    fn write(&self, day: NaiveDate) -> String {
        let Ok(date) = Date::try_new_gregorian(day.year(), day.month() as u8, day.day() as u8) else {
            return String::new();
        };
        let written = self.names.with_pattern_unchecked(&self.pattern).format(&date);
        written.try_write_to_string().unwrap_or_else(|(_, s)| s).into_owned()
    }
}

/// How one locale writes a day and a time.
struct Formats {
    day: Dates,
    /// With its year. It has names of its own, since Persian names a month one way
    /// beside a year and another without.
    dated: Option<Dates>,
    clock: NoCalendarFormatter<T>,
}

/// The languages a browser writes a short date with a year of in digits.
const IN_DIGITS: [&str; 5] = ["bg", "cs", "fi", "lt", "sk"];

impl Formats {
    /// `None` for a name that isn't a locale's, such as `C`.
    fn of(locale: &str) -> Option<Formats> {
        let locale: Locale = locale.parse().ok()?;
        let prefs: DateTimeFormatterPreferences = (&locale).into();
        // Its medium length writes German in digits, where a browser says "4. März".
        // The long one names the month everywhere, so that, with the name cut short.
        let short = |long: String| long.replace("MMMM", "MMM").replace("LLLL", "LLL");
        let long = FixedCalendarDateTimeFormatter::<Gregorian, _>::try_new(prefs, MD::long()).ok()?;
        let any = Date::try_new_gregorian(2026, 1, 1).ok()?;
        let day = short(long.format(&any).pattern().to_string());
        // With a year, the medium length is a browser's own wherever it names the month.
        let dated = |length| {
            let dated = FixedCalendarDateTimeFormatter::<Gregorian, _>::try_new(prefs, length).ok()?;
            Some(dated.format(&any).pattern().to_string())
        };
        let (language, region) = (locale.id.language.as_str(), locale.id.region);
        // Every Portuguese but Brazil's, which a bare `pt` is.
        let in_digits = IN_DIGITS.contains(&language) || language == "pt" && region.is_some_and(|r| r.as_str() != "BR");
        let medium = dated(YMD::medium()).filter(|p| in_digits || p.contains("MMM") || p.contains("LLL"));
        let dated = medium.or_else(|| dated(YMD::long()).map(short));
        Some(Formats {
            day: Dates::of(prefs, &day)?,
            dated: dated.and_then(|p| Dates::of(prefs, &p)),
            clock: NoCalendarFormatter::try_new(prefs, T::hm()).ok()?,
        })
    }

    fn day(&self, day: NaiveDate) -> String {
        self.day.write(day)
    }

    fn dated(&self, day: NaiveDate) -> String {
        self.dated.as_ref().unwrap_or(&self.day).write(day)
    }

    fn clock(&self, at: NaiveDateTime) -> String {
        let Ok(time) = Time::try_new(at.hour() as u8, at.minute() as u8, 0, 0) else {
            return String::new();
        };
        // The space before PM is a narrow one Geist has no glyph for.
        let written = self.clock.format(&time).to_string().replace('\u{202f}', " ");
        // An hour asked for as `numeric` has no zero before it in any locale.
        match written.strip_prefix('0') {
            Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => rest.into(),
            _ => written,
        }
    }
}

thread_local! {
    static OWN: Formats = {
        let own = sys_locale::get_locale().and_then(|l| Formats::of(&l));
        own.or_else(|| Formats::of("en-US")).expect("English is built in")
    };
}

/// "Mar 4", as the reader's own locale writes it.
pub fn day(day: NaiveDate) -> String {
    OWN.with(|own| own.day(day))
}

/// "Mar 4, 2026", as the reader's own locale writes it.
pub fn dated(day: NaiveDate) -> String {
    OWN.with(|own| own.dated(day))
}

/// "3:45 PM", or "15:45" where the day has 24 hours.
pub fn clock(at: NaiveDateTime) -> String {
    OWN.with(|own| own.clock(at))
}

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
        _ => day(then.with_timezone(&Local).date_naive()),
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
    let time = clock(at.naive_local());
    match (at.date_naive() - now.date_naive()).num_days() {
        ..=0 => time,
        1 => format!("{time} tomorrow"),
        _ => format!("{time} on {}", day(at.date_naive())),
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
        let sixth = day(NaiveDate::from_ymd_opt(2026, 3, 6).unwrap());
        for (at, after) in [
            ("2026-03-04 23:30", String::new()),
            ("2026-03-04 22:00", String::new()),
            ("2026-03-05 01:01", " tomorrow".into()),
            ("2026-03-06 12:00", format!(" on {sixth}")),
        ] {
            let at = local(at);
            let time = clock(at.naive_local());
            assert_eq!(reset(&at.to_rfc3339(), now), format!("{time}{after}"));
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
            (604_800, &day(NaiveDate::from_ymd_opt(2026, 3, 4).unwrap())),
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

    #[test]
    fn each_locale_writes_a_date_its_own_way() {
        let at = |month, day, hour| {
            let date = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
            date.and_hms_opt(hour, 5, 0).unwrap()
        };
        // What `toLocaleDateString` and `toLocaleTimeString` answer in a browser.
        for (locale, march, january) in [
            ("en-US", ["Mar 14", "9:05 AM"], ["Jan 4", "3:05 PM"]),
            ("en-GB", ["14 Mar", "9:05"], ["4 Jan", "15:05"]),
            ("de-DE", ["14. März", "9:05"], ["4. Jan.", "15:05"]),
            ("fr-FR", ["14 mars", "9:05"], ["4 janv.", "15:05"]),
            ("da-DK", ["14. mar.", "9.05"], ["4. jan.", "15.05"]),
            ("ja-JP", ["3月14日", "9:05"], ["1月4日", "15:05"]),
        ] {
            let formats = Formats::of(locale).expect(locale);
            for (at, want) in [(at(3, 14, 9), march), (at(1, 4, 15), january)] {
                assert_eq!([formats.day(at.date()), formats.clock(at)], want, "{locale}");
            }
        }
        assert!(Formats::of("C").is_none());
    }

    #[test]
    fn each_locale_writes_a_year_its_own_way() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
        for (locale, want) in [
            ("en-US", "Nov 20, 2026"),
            ("en-GB", "20 Nov 2026"),
            ("de-DE", "20. Nov. 2026"),
            ("fr-FR", "20 nov. 2026"),
            ("es-ES", "20 nov 2026"),
            ("pt-BR", "20 de nov. de 2026"),
            ("pl-PL", "20 lis 2026"),
            ("sv-SE", "20 nov. 2026"),
            ("ja-JP", "2026年11月20日"),
            ("ko-KR", "2026년 11월 20일"),
            ("zh-CN", "2026年11月20日"),
            ("cs-CZ", "20. 11. 2026"),
            ("sk-SK", "20. 11. 2026"),
            ("fi-FI", "20.11.2026"),
            ("lt-LT", "2026-11-20"),
            ("pt-PT", "20/11/2026"),
            ("pt-AO", "20/11/2026"),
            ("pt", "20 de nov. de 2026"),
            // The browser counts these years in the Persian calendar, which `day` doesn't either.
            ("fa-IR", "۲۰ نوامبر ۲۰۲۶"),
        ] {
            assert_eq!(Formats::of(locale).expect(locale).dated(day), want, "{locale}");
        }
    }
}
