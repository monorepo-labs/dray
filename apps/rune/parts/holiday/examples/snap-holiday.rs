//! `./snap holiday`. The tooltip wants a pointer:
//! `./snap holiday toggle --script parts/holiday/fixtures/hover.json --at 1.5`.

mod page;

use page::page;
use part_holiday::{Moment, pose};
use rune::{El, col};
use ui_base::{App, Page, Part, Place, holiday, snapshot};

/// A snowflake alone, where its tooltip has room.
fn flake(app: &App) -> El {
    let foot = app.draw(Place::Foot(Page::NewTask));
    col().w_full().h_full().fill(app.look().sheet()).children(foot)
}

fn setup(app: &mut App, size: (f32, f32), moves: bool, seconds: f64, cursor: fn(f64) -> Option<[f32; 2]>) {
    app.use_parts(&[&part_holiday::Holiday as &dyn Part]);
    app.prefs.set("dray.holidayMoves", moves);
    pose(app, Moment { seconds, cursor });
    app.stage(size, page);
}

const WIDE: (f32, f32) = (1200.0, 760.0);

fn main() {
    snapshot::run(&[
        ("rest", |app| setup(app, WIDE, true, 22.0, |_| None)),
        ("opening", |app| setup(app, WIDE, true, 6.0, |_| None)),
        ("narrow", |app| setup(app, (560.0, 640.0), true, 22.0, |_| None)),
        ("still", |app| setup(app, WIDE, false, 0.0, |_| None)),
        ("still-narrow", |app| setup(app, (560.0, 640.0), false, 0.0, |_| None)),
        // A draft that comes down over the scene.
        ("tall", |app| {
            setup(app, WIDE, true, 22.0, |_| None);
            app.prefs.set("snap.tall", 420.0);
        }),
        ("still-tall", |app| {
            setup(app, WIDE, false, 0.0, |_| None);
            app.prefs.set("snap.tall", 420.0);
        }),
        // The cursor goes from the lit tree to the snowmen, low over the ground.
        ("cursor", |app| {
            setup(app, WIDE, true, 23.0, |t| {
                (t > 21.0).then(|| [200.0 + 380.0 * (t as f32 - 21.0), 700.0 - 20.0 * (t as f32 * 3.0).sin()])
            });
        }),
        // It has been over the frost, and lies in it still.
        ("melted", |app| {
            setup(app, WIDE, true, 22.6, |t| {
                (t > 21.6).then(|| {
                    [
                        20.0 + 70.0 * (t as f32 - 21.6),
                        700.0 - 30.0 * ((t as f32 - 21.6) * 4.0).sin(),
                    ]
                })
            });
        }),
        // As large as React's page is in a 1440 × 900 browser, to lay beside it.
        ("beside", |app| {
            setup(app, (1192.0, 856.0), true, 24.0, |_| None);
            app.prefs.set("snap.tall", 78.7);
        }),
        ("beside-still", |app| {
            setup(app, (1192.0, 856.0), false, 0.0, |_| None);
            app.prefs.set("snap.tall", 78.7);
        }),
        ("off", |app| {
            setup(app, WIDE, true, 0.0, |_| None);
            holiday::set_mode(app, false);
        }),
        ("toggle", |app| {
            setup(app, (240.0, 60.0), true, 0.0, |_| None);
            holiday::set_mode(app, false);
            app.stage((240.0, 60.0), flake);
        }),
    ]);
}
