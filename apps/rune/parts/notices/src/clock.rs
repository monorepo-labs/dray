//! A card's countdown: the bar and the dismissal are one clock, so a pause
//! holds both and neither can run ahead of the other.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune::Live;

/// The bar moves about once a frame.
const TICK: Duration = Duration::from_millis(16);

pub struct Countdown {
    total: Duration,
    left: Duration,
    run: Option<Run>,
    /// What is left, from 1 to 0. Drawn without redrawing the window.
    pub bar: Live<f32>,
}

struct Run {
    since: Instant,
    /// Held while the bar is written, so none is once a run is over.
    stop: Arc<Mutex<bool>>,
}

impl Drop for Run {
    fn drop(&mut self) {
        *self.stop.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }
}

impl Countdown {
    pub fn new(total: Duration) -> Countdown {
        Countdown {
            total,
            left: total,
            run: None,
            bar: Live::new(1.0),
        }
    }

    pub fn left(&self, now: Instant) -> Duration {
        let ran = self
            .run
            .as_ref()
            .map_or(Duration::ZERO, |r| now.saturating_duration_since(r.since));
        self.left.saturating_sub(ran)
    }

    pub fn pause(&mut self, now: Instant) {
        self.left = self.left(now);
        self.run = None;
        self.bar.set(self.left.as_secs_f32() / self.total.as_secs_f32());
    }

    /// Runs on from where it stood. `done` is called once, from another thread,
    /// unless it is paused, set again or dropped first.
    pub fn play(&mut self, now: Instant, done: impl FnOnce() + Send + 'static) {
        if self.run.is_some() {
            return;
        }
        let stop = Arc::new(Mutex::new(false));
        self.run = Some(Run {
            since: now,
            stop: stop.clone(),
        });
        let (bar, end, total) = (self.bar.clone(), now + self.left, self.total.as_secs_f32());
        std::thread::spawn(move || {
            loop {
                let left = end.saturating_duration_since(Instant::now());
                {
                    let stopped = stop.lock().unwrap_or_else(PoisonError::into_inner);
                    if *stopped {
                        return;
                    }
                    bar.set(left.as_secs_f32() / total);
                }
                if left.is_zero() {
                    return done();
                }
                std::thread::sleep(TICK.min(left));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn a_pause_holds_what_is_left_and_the_bar_with_it() {
        let mut clock = Countdown::new(MS(10_000));
        let start = Instant::now();
        clock.play(start, || panic!("it was paused"));
        clock.pause(start + MS(4_000));
        assert_eq!(clock.left(start + MS(60_000)), MS(6_000));
        assert_eq!(clock.bar.get(), 0.6);
        clock.play(start + MS(60_000), || {});
        assert_eq!(clock.left(start + MS(61_000)), MS(5_000));
    }

    #[test]
    fn it_ends_once_and_a_dropped_one_never_does() {
        let (send, ended) = mpsc::channel();
        let mut clock = Countdown::new(MS(40));
        let gone = send.clone();
        let mut dropped = Countdown::new(MS(40));
        dropped.play(Instant::now(), move || {
            let _ = gone.send("dropped");
        });
        drop(dropped);
        clock.play(Instant::now(), move || {
            let _ = send.send("ran");
        });
        assert_eq!(ended.recv(), Ok("ran"));
        assert!(ended.recv().is_err());
        assert_eq!(clock.bar.get(), 0.0);
    }
}
