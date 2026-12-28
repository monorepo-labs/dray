//! The wave that brings dictated words into the new task. The part that heard them starts
//! it, and the page, the composer and the light behind them each draw their own share.
//! Only drawing: the words are in the draft before the wave shows them.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use std::time::{Duration, Instant};

use rune::Live;

use crate::App;
use crate::kit::WAVE_END;

/// The new task page's key, which the wave goes up.
pub const PAGE: &str = "new-task";

/// What a wave is to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Next {
    /// Rise off the foot, and no further than [`REST`] until the words are here.
    Wait,
    Cross,
    Out,
}

pub struct Landing {
    pub composer: Option<String>,
    /// `None` until they are written.
    pub words: Option<String>,
    /// How far up the page it is, as a share of its height, and how strong.
    pub wave: Live<[f32; 2]>,
    /// Where the first of the words stands in the composer's text.
    pub start: Live<[f32; 2]>,
    next: Arc<AtomicU8>,
}

#[derive(Default)]
struct Current {
    landing: Option<Landing>,
    /// Counts them, so the end of one is not the end of the next.
    count: u64,
}

/// Where a wave comes from, below the foot.
const FROM: f32 = -0.15;
/// Where one waits for its words.
const REST: f32 = 0.24;
/// Page heights a second, once it crosses.
const SPEED: f32 = 2.6;

/// One wave's way up.
#[derive(Clone, Copy, Debug)]
struct Sweep {
    at: f32,
    speed: f32,
    strength: f32,
}

impl Sweep {
    const START: Sweep = Sweep {
        at: FROM,
        speed: 0.0,
        strength: 0.0,
    };

    fn step(&mut self, next: Next, dt: f32) {
        let (speed, strength) = match next {
            Next::Wait => ((REST - self.at) * 5.0, 1.0),
            Next::Cross => (SPEED, 1.0),
            Next::Out => (0.0, 0.0),
        };
        self.speed += (speed - self.speed) * (dt * 16.0).min(1.0);
        self.strength += (strength - self.strength) * (dt * 16.0).min(1.0);
        self.at += self.speed * dt;
    }

    fn is_over(&self, next: Next) -> bool {
        self.at > WAVE_END || (next == Next::Out && self.strength < 0.01)
    }

    fn show(&self, wave: &Live<[f32; 2]>) {
        wave.set([self.at, self.strength]);
    }
}

pub fn landing(app: &App) -> Option<&Landing> {
    app.part::<Current>()?.landing.as_ref()
}

/// Starts a wave for words still being written. With motion reduced there is none.
pub fn rise(app: &mut App, composer: Option<String>) {
    if app.window.get().reduced_motion {
        return;
    }
    let handle = app.handle();
    let current = app.part_mut::<Current>();
    current.count += 1;
    let count = current.count;
    let landing = Landing {
        composer,
        words: None,
        wave: Live::new([FROM, 0.0]),
        start: Live::new([0.0; 2]),
        next: Arc::new(AtomicU8::new(Next::Wait as u8)),
    };
    let (wave, next) = (landing.wave.clone(), landing.next.clone());
    current.landing = Some(landing);
    let Some(handle) = handle else { return };
    std::thread::spawn(move || {
        const STEP: Duration = Duration::from_millis(8);
        let (mut sweep, mut last) = (Sweep::START, Instant::now());
        loop {
            std::thread::sleep(STEP);
            let now = Instant::now();
            let next = read(&next);
            sweep.step(next, now.duration_since(last).as_secs_f32().min(0.05));
            sweep.show(&wave);
            last = now;
            if sweep.is_over(next) {
                break;
            }
        }
        handle.update(move |app, _| {
            let current = app.part_mut::<Current>();
            if current.count == count {
                current.landing = None;
            }
        });
    });
}

fn read(next: &AtomicU8) -> Next {
    match next.load(SeqCst) {
        0 => Next::Wait,
        1 => Next::Cross,
        _ => Next::Out,
    }
}

/// The words are here: the wave crosses and shows them as it passes. Call before they go
/// in the draft, or they are drawn once without it.
pub fn land(app: &mut App, composer: Option<String>, words: &str) {
    let waits = landing(app).is_some_and(|l| l.composer == composer && read(&l.next) == Next::Wait);
    if !waits {
        rise(app, composer);
    }
    if let Some(landing) = &mut app.part_mut::<Current>().landing {
        landing.words = Some(words.trim().into());
        landing.next.store(Next::Cross as u8, SeqCst);
    }
}

/// No words came: a wave still waiting for them goes out where it is.
pub fn give_up(app: &mut App) {
    if let Some(landing) = &app.part_mut::<Current>().landing
        && read(&landing.next) == Next::Wait
    {
        landing.next.store(Next::Out as u8, SeqCst);
    }
}

/// Holds the wave where it is this long after a stop whose words took `written`, for a
/// picture of it.
pub fn pose(app: &App, secs: f32, written: f32) {
    let Some(landing) = landing(app) else { return };
    let mut sweep = Sweep::START;
    for step in 0..(secs * 120.0) as u32 {
        let here = step as f32 / 120.0 >= written;
        sweep.step(if here { Next::Cross } else { Next::Wait }, 1.0 / 120.0);
    }
    sweep.show(&landing.wave);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passes(share: f32, written: f32) -> f32 {
        let mut sweep = Sweep::START;
        let steps = (0..1200).find(|step| {
            let here = *step as f32 / 120.0 >= written;
            sweep.step(if here { Next::Cross } else { Next::Wait }, 1.0 / 120.0);
            sweep.at >= share
        });
        steps.map_or(f32::MAX, |n| n as f32 / 120.0)
    }

    #[test]
    fn a_wave_is_quick_and_waits_low_for_late_words() {
        // Past the end, whose words took a quarter of a second.
        assert!(passes(WAVE_END, 0.25) < 1.0, "{}", passes(WAVE_END, 0.25));
        assert!(passes(REST + 0.02, 5.0) >= 5.0);
    }

    #[test]
    fn a_wave_without_words_goes_out() {
        let mut sweep = Sweep::START;
        (0..60).for_each(|_| sweep.step(Next::Wait, 1.0 / 120.0));
        assert!(sweep.strength > 0.95);
        let steps = (0..1000).find(|_| {
            sweep.step(Next::Out, 1.0 / 120.0);
            sweep.is_over(Next::Out)
        });
        assert!(steps.is_some_and(|n| n < 60) && sweep.at < 0.5, "{sweep:?}");
    }
}
