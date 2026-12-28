//! The wave that brings dictated words into the new task. The part that heard them starts
//! it, and the page, the composer and the light behind them each draw their own share.
//! Only drawing: the words are in the draft before the wave shows them.

use std::time::{Duration, Instant};

use rune::Live;

use crate::App;
use crate::kit::WAVE_END;

/// The new task page's key, which the wave goes up.
pub const PAGE: &str = "new-task";

pub struct Landing {
    pub composer: Option<String>,
    pub words: String,
    /// How far up the page the wave is, as a share of its height.
    pub wave: Live<f32>,
    /// Where the first of the words stands in the composer's text.
    pub start: Live<[f32; 2]>,
}

#[derive(Default)]
struct Current {
    landing: Option<Landing>,
    /// Counts them, so the end of one is not the end of the next.
    count: u64,
}

/// Where the wave is `secs` after the words landed. It comes from below the foot and is
/// at its full speed, in pages a second, almost at once.
fn wave_at(secs: f32) -> f32 {
    const FROM: f32 = -0.15;
    const SPEED: f32 = 2.6;
    const GATHERS: f32 = 0.06;
    FROM + SPEED * (secs - GATHERS * (1.0 - (-secs / GATHERS).exp()))
}

pub fn landing(app: &App) -> Option<&Landing> {
    app.part::<Current>()?.landing.as_ref()
}

/// Starts it, once the words are here. Call before they go in the draft, or they are
/// drawn once without it. With motion reduced there is none, and they just appear.
pub fn land(app: &mut App, composer: Option<String>, words: &str) {
    if app.window.get().reduced_motion {
        return;
    }
    let handle = app.handle();
    let current = app.part_mut::<Current>();
    current.count += 1;
    let count = current.count;
    let wave = Live::new(wave_at(0.0));
    current.landing = Some(Landing {
        composer,
        words: words.trim().into(),
        wave: wave.clone(),
        start: Live::new([0.0; 2]),
    });
    let Some(handle) = handle else { return };
    std::thread::spawn(move || {
        let from = Instant::now();
        loop {
            let at = wave_at(from.elapsed().as_secs_f32());
            wave.set(at);
            if at > WAVE_END {
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        handle.update(move |app, _| {
            let current = app.part_mut::<Current>();
            if current.count == count {
                current.landing = None;
            }
        });
    });
}

/// Holds the wave where it is `secs` after the words landed, for a picture of it.
pub fn pose(app: &App, secs: f32) {
    if let Some(landing) = landing(app) {
        landing.wave.set(wave_at(secs));
    }
}
