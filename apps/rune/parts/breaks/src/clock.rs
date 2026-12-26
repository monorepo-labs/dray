//! Counts active use and says when a break is due (`lib/breaks.ts`, `useBreakClock`).

use dray_core::apps::idle_seconds;
use rune::{Tx, WakeKey};
use ui_base::App;
use ui_breaks::BreakSettings;

/// Window focused with no key or pointer for this long reads as the reader gone.
const IDLE_MS: i64 = 5 * 60_000;
/// Away this long is a break already taken, so the count starts again.
const AWAY_RESET_MS: i64 = 10 * 60_000;
const TICK_MS: i64 = 30_000;

const TICK: WakeKey = WakeKey::new(0x6272_6561_6b73);

/// Active use counted so far and how long the reader has been away, in ms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BreakClock {
    used: i64,
    away: i64,
}

impl BreakClock {
    /// Moves the clock on by `dt` ms. A gap longer than two ticks is the machine
    /// having slept — timers do not run through sleep — so it counts as away
    /// rather than landing an hour of use on the first tick after waking.
    fn advance(self, dt: i64, active: bool) -> BreakClock {
        if active && dt <= 2 * TICK_MS {
            return BreakClock {
                used: self.used + dt,
                away: 0,
            };
        }
        let away = self.away + dt;
        BreakClock {
            used: if away >= AWAY_RESET_MS { 0 } else { self.used },
            away,
        }
    }
}

/// The clock and the timer behind it, which starts again when Settings turns
/// reminders on or moves the interval, keeping the count.
#[derive(Default)]
pub(crate) struct Counter {
    clock: BreakClock,
    timer: Option<Timer>,
}

struct Timer {
    minutes: u32,
    /// The wall clock at the last tick, which goes on through sleep.
    last: i64,
    started: i64,
    /// The window's clock at the next one.
    due: f64,
}

impl Counter {
    /// A break taken: the count starts from nothing.
    pub fn restart(&mut self) {
        self.clock = BreakClock::default();
    }

    /// Ticks where it is time to. True where the reader's interval is up.
    pub fn tick(&mut self, at: f64, app: &App, tx: &mut Tx) -> bool {
        let now = tx.unix_ms();
        // `focused` is read while drawing, and a window put away may not draw again.
        let here = app.window.get().focused && tx.window_visible();
        self.tick_with(at, now, &BreakSettings::read(app), tx, |started| {
            let quiet = rune::last_input().map_or(i64::MAX, |at| at.elapsed().as_millis() as i64);
            match idle_seconds() {
                // Under Wayland the X server may not hear what is typed here.
                Some(idle) => idle * 1000.0 < IDLE_MS as f64 || here && quiet < IDLE_MS,
                None => here && quiet.min(now - started) < IDLE_MS,
            }
        })
    }

    fn tick_with(
        &mut self,
        at: f64,
        now: i64,
        settings: &BreakSettings,
        tx: &mut Tx,
        active: impl FnOnce(i64) -> bool,
    ) -> bool {
        if !settings.on {
            if self.timer.take().is_some() {
                tx.cancel_wake(TICK);
            }
            self.restart();
            return false;
        }
        let next = at + TICK_MS as f64 / 1000.0;
        let timer = match &mut self.timer {
            Some(timer) if timer.minutes == settings.minutes => timer,
            timer => {
                tx.wake_at_key(TICK, next);
                *timer = Some(Timer {
                    minutes: settings.minutes,
                    last: now,
                    started: now,
                    due: next,
                });
                return false;
            }
        };
        if at < timer.due {
            return false;
        }
        self.clock = self.clock.advance(now - timer.last, active(timer.started));
        (timer.last, timer.due) = (now, next);
        tx.wake_at_key(TICK, next);
        self.clock.used >= i64::from(settings.minutes) * 60_000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ticks: &[bool]) -> BreakClock {
        ticks.iter().fold(BreakClock::default(), |c, a| c.advance(TICK_MS, *a))
    }

    #[test]
    fn counts_active_time_only() {
        assert_eq!(run(&[true, false, true]).used, 2 * TICK_MS);
    }

    #[test]
    fn keeps_the_count_across_a_short_absence() {
        let short = vec![false; (AWAY_RESET_MS / TICK_MS - 1) as usize];
        assert_eq!(run(&[&[true][..], &short, &[true]].concat()).used, 2 * TICK_MS);
    }

    #[test]
    fn starts_again_after_a_long_absence() {
        let long = vec![false; (AWAY_RESET_MS / TICK_MS) as usize];
        assert_eq!(run(&[&[true][..], &long, &[true]].concat()).used, TICK_MS);
    }

    #[test]
    fn reads_a_sleep_sized_gap_as_away_even_with_the_reader_back() {
        let hour = 60 * 60_000;
        let woke = BreakClock {
            used: 50 * 60_000,
            away: 0,
        }
        .advance(3 * hour, true);
        assert_eq!(
            woke,
            BreakClock {
                used: 0,
                away: 3 * hour
            }
        );
    }

    /// Ticks a counter every 30 seconds until a break is due, or `limit` ticks pass.
    fn until_due(counter: &mut Counter, settings: &BreakSettings, from: i64, limit: i64) -> Option<i64> {
        (from..from + limit).find(|n| {
            let ms = n * TICK_MS;
            counter.tick_with(ms as f64 / 1000.0, ms, settings, &mut Tx::default(), |_| true)
        })
    }

    #[test]
    fn a_break_is_due_once_the_interval_is_used() {
        let mut counter = Counter::default();
        let mut settings = BreakSettings {
            minutes: 30,
            ..Default::default()
        };
        assert_eq!(until_due(&mut counter, &settings, 0, 100), Some(60));
        counter.restart();
        settings.on = false;
        assert_eq!(until_due(&mut counter, &settings, 61, 200), None);
    }

    #[test]
    fn moving_the_interval_keeps_the_count_and_turning_it_off_drops_it() {
        let mut counter = Counter::default();
        let mut settings = BreakSettings::default();
        assert_eq!(until_due(&mut counter, &settings, 0, 41), None);
        assert_eq!(counter.clock.used, 20 * 60_000);
        settings.minutes = 45;
        assert_eq!(until_due(&mut counter, &settings, 41, 1), None);
        assert_eq!(counter.clock.used, 20 * 60_000);
        settings.on = false;
        assert_eq!(until_due(&mut counter, &settings, 42, 1), None);
        assert_eq!(counter.clock, BreakClock::default());
    }
}
