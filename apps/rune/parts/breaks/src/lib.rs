//! The break reminder: the clock that counts use, and the screen it raises.
//!
//! Its cards and settings are in `ui-breaks`, which Settings' Breaks tab draws too.

mod clock;
mod idle;
mod screen;

use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use rune::{El, Tx};
use ui_base::{App, Part, Place};
use ui_breaks::BreakSettings;

use clock::Counter;
use screen::Screen;

pub struct Breaks;

#[derive(Default)]
struct State {
    counter: Counter,
    screen: Option<Screen>,
}

impl Part for Breaks {
    fn id(&self) -> &'static str {
        "breaks"
    }

    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        let mut counter = std::mem::take(&mut app.part_mut::<State>().counter);
        let up = counter.tick(clock, app, tx);
        app.part_mut::<State>().counter = counter;
        if up && !ui_breaks::is_due(app) {
            ui_breaks::set_due(app, true);
            raise(tx);
        }
        ui_breaks::frame(clock, app, tx);
        follow(clock, app, tx)
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        if matches!(place, Place::Overlay)
            && let Some(screen) = &app.part::<State>()?.screen
        {
            screen::draw(screen, app);
        }
        None
    }
}

/// Opens, moves or shuts the screen as the break is due or not.
fn follow(clock: f64, app: &mut App, tx: &mut Tx) -> bool {
    if !ui_breaks::is_due(app) {
        return app.part_mut::<State>().screen.take().is_some();
    }
    let now = tx.unix_ms();
    let still = app.window.get().reduced_motion;
    let settings = BreakSettings::read(app);
    let screen = &mut app.part_mut::<State>().screen;
    let opened = screen.is_none();
    let screen = screen.get_or_insert_with(|| Screen::open(&settings, clock, now, RandomState::new().hash_one(())));
    let (redraw, next) = screen.step(clock, now, still);
    // Nothing moves where nobody can see it; the window coming back draws a frame.
    if let Some(next) = next.filter(|_| tx.window_visible()) {
        tx.wake_after(Duration::from_secs_f64(next));
    }
    opened || redraw
}

/// Brings the window forward so a break due while the reader is in another app
/// is seen, not drawn behind it.
fn raise(tx: &mut Tx) {
    let window = tx.window_key().unwrap_or("main").to_string();
    tx.focus_window(window);
}

/// The break is over: the count starts again.
fn done(app: &mut App) {
    app.part_mut::<State>().counter.restart();
    ui_breaks::set_due(app, false);
}
