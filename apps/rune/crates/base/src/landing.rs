//! The moment dictated words land in the new task. The part that heard them starts it,
//! and the page, the composer and the light behind them each draw their own share.
//! Only drawing: the words are in the draft before any of it.

use std::time::{Duration, Instant};

use rune::Live;

use crate::App;
use crate::kit::LANDING;

pub struct Landing {
    pub composer: Option<String>,
    pub words: String,
    /// Seconds since they landed.
    pub now: Live<f32>,
    /// Where the first of them stands in the composer's text.
    pub start: Live<[f32; 2]>,
}

#[derive(Default)]
struct Current {
    landing: Option<Landing>,
    /// Counts them, so the end of one is not the end of the next.
    count: u64,
}

pub fn landing(app: &App) -> Option<&Landing> {
    app.part::<Current>()?.landing.as_ref()
}

/// Starts it. Call before the words go in the draft, or they are drawn once without it.
/// With motion reduced there is none, and the words just appear.
pub fn land(app: &mut App, composer: Option<String>, words: &str) {
    if app.window.get().reduced_motion {
        return;
    }
    let handle = app.handle();
    let current = app.part_mut::<Current>();
    current.count += 1;
    let count = current.count;
    let now = Live::new(0.0);
    current.landing = Some(Landing {
        composer,
        words: words.trim().into(),
        now: now.clone(),
        start: Live::new([0.0; 2]),
    });
    let Some(handle) = handle else { return };
    std::thread::spawn(move || {
        let from = Instant::now();
        while from.elapsed().as_secs_f32() < LANDING {
            now.set(from.elapsed().as_secs_f32());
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
