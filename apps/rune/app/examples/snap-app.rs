//! `./snap app`: the whole window, every part in it, on a made-up world.

use ui_base::rune::Tx;
use ui_base::{Action, App, Page, Value, snapshot};
use ui_dictation::recorder::{self, Recorder};

#[path = "../src/emulator.rs"]
mod emulator;
#[path = "../src/parts.rs"]
mod parts;
#[path = "../src/world.rs"]
mod world;

/// A new task, or a running one, with a voice this loud held in its composer.
fn dictated(app: &mut App, page: Page, peak: f32) {
    world::fill(app);
    if let Ok(mode) = std::env::var("DRAY_UI_MODE") {
        app.prefs.set("ade.mode", mode);
    }
    app.answers(&[("start_transcription", Value::Null)]);
    let tx = &mut Tx::default();
    let go = match page {
        Page::NewTask => Action::Go(page),
        _ => Action::Open("done".into()),
    };
    app.act(go, tx);
    recorder::toggle(app, tx);
    app.part_mut::<Recorder>().hold_beam(peak);
}

fn main() {
    snapshot::run(&[
        ("chat", world::fill),
        ("new-task", |app| {
            world::fill(app);
            app.act(Action::Go(Page::NewTask), &mut Tx::default());
        }),
        ("new-task-quiet", |app| dictated(app, Page::NewTask, 0.0)),
        ("new-task-heard", |app| dictated(app, Page::NewTask, 0.03)),
        ("new-task-spoken", |app| dictated(app, Page::NewTask, 0.08)),
        ("new-task-loud", |app| dictated(app, Page::NewTask, 1.0)),
        ("task-loud", |app| dictated(app, Page::Task, 1.0)),
    ]);
}
