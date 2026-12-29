//! When the scene is drawn (`clock.ts`): about so many times a second, only while
//! its page is on screen and the window shows, and only until it says it is at
//! rest. Otherwise nothing is scheduled at all, not even a timer that would skip.

use std::time::{Duration, Instant};

/// The longest a tick is told has passed, in seconds.
const MOST: f64 = 0.25;

#[derive(Default)]
pub struct Clock {
    seen: bool,
    hidden: bool,
    running: bool,
    /// The last tick, where the next one follows on from it.
    last: Option<Instant>,
    /// When the next one is due. Counted from when the last one was, not from when
    /// its timer woke, or each late wake would push all that follow.
    next: Option<Instant>,
}

impl Clock {
    /// Has it tick again, where a tick had put it to sleep.
    pub fn wake(&mut self) {
        self.running = self.seen && !self.hidden;
        if !self.running {
            self.last = None;
        }
    }

    /// Whether its page is on screen.
    pub fn see(&mut self, seen: bool) {
        self.seen = seen;
        self.wake();
    }

    /// Whether the window is hidden, or covered whole.
    pub fn hide(&mut self, hidden: bool) {
        self.hidden = hidden;
        self.wake();
    }

    /// How long until the next tick, or `None` where none is coming.
    pub fn due(&self, now: Instant) -> Option<Duration> {
        if !self.running {
            return None;
        }
        let next = self.last.and(self.next);
        Some(next.map_or(Duration::ZERO, |next| next.saturating_duration_since(now)))
    }

    /// Runs `tick` with the seconds since the last one, and whether this is the
    /// first after a gap. It sleeps where `tick` answers false.
    pub fn tick(&mut self, now: Instant, fps: f64, tick: impl FnOnce(f64, bool) -> bool) {
        let dt = match self.last {
            Some(last) => (now - last).as_secs_f64().min(MOST.max(2.0 / fps)),
            None => 1.0 / fps,
        };
        let back = self.last.is_none();
        let beat = Duration::from_secs_f64(1.0 / fps);
        let next = self.last.and(self.next).map(|due| due + beat);
        self.next = Some(next.filter(|next| *next > now).unwrap_or(now + beat));
        self.last = Some(now);
        if !tick(dt, back) {
            self.running = false;
            self.last = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `clock` for `ms`, and answers each tick's `back`.
    fn run(clock: &mut Clock, at: &mut Instant, ms: u64, fps: f64, mut more: impl FnMut() -> bool) -> Vec<bool> {
        let end = *at + Duration::from_millis(ms);
        let mut ticks = Vec::new();
        while let Some(wait) = clock.due(*at) {
            if *at + wait > end {
                break;
            }
            *at += wait;
            clock.tick(*at, fps, |_, back| {
                ticks.push(back);
                more()
            });
        }
        *at = end;
        ticks
    }

    #[test]
    fn schedules_nothing_while_its_page_is_out_of_sight_or_the_window_hidden() {
        let (mut clock, mut at) = (Clock::default(), Instant::now());
        assert_eq!(clock.due(at), None);

        clock.see(true);
        assert!(run(&mut clock, &mut at, 1000, 20.0, || true).len() > 15);

        let leave: [fn(&mut Clock); 2] = [|c| c.see(false), |c| c.hide(true)];
        for leave in leave {
            leave(&mut clock);
            assert_eq!(clock.due(at), None);
            clock.wake();
            assert!(run(&mut clock, &mut at, 5000, 20.0, || true).is_empty());
            clock.see(true);
            clock.hide(false);
            assert!(clock.due(at).is_some());
        }
    }

    #[test]
    fn sleeps_once_there_is_nothing_left_to_draw_until_it_is_woken() {
        let (mut clock, mut at) = (Clock::default(), Instant::now());
        clock.see(true);
        let mut left = 3;
        let mut more = || {
            left -= 1;
            left > 0
        };
        assert_eq!(run(&mut clock, &mut at, 5000, 20.0, &mut more), [true, false, false]);
        assert_eq!(clock.due(at), None);

        clock.wake();
        let mut left = 2;
        let more = || {
            left -= 1;
            left > 0
        };
        assert_eq!(run(&mut clock, &mut at, 5000, 20.0, more), [true, false]);
    }

    #[test]
    fn a_timer_that_wakes_late_does_not_slow_it() {
        let (mut clock, start) = (Clock::default(), Instant::now());
        let mut at = start;
        clock.see(true);
        for _ in 0..61 {
            at += clock.due(at).unwrap() + Duration::from_millis(3);
            clock.tick(at, 60.0, |_, _| true);
        }
        assert!(at - start < Duration::from_millis(1010));
    }

    #[test]
    fn a_long_gap_between_ticks_is_told_as_a_quarter_second() {
        let (mut clock, mut at) = (Clock::default(), Instant::now());
        clock.see(true);
        clock.tick(at, 60.0, |dt, _| {
            assert_eq!(dt, 1.0 / 60.0);
            true
        });
        at += Duration::from_secs(3);
        clock.tick(at, 60.0, |dt, _| {
            assert_eq!(dt, 0.25);
            true
        });
    }
}
