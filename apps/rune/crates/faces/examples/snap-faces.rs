//! `./snap faces`. The pointer rests on a face's corner in `follow` with
//! `--script crates/faces/fixtures/corner.json --at 1`.

use ui_base::faces::{self, Avatar, COLOURS, Face, Finish, Mood, Orb, OrbState, SHAPES};
use ui_base::rune::{El, col, el, row};
use ui_base::{App, snapshot};

type Scene = (&'static str, fn(&mut App));

fn face(shape: &str, colour: &str) -> Avatar {
    let colour = COLOURS.iter().find(|c| c.name == colour).unwrap_or(&COLOURS[0]);
    Avatar {
        shape: shape.into(),
        ..Avatar::default()
    }
    .with_colour(colour)
}

fn page(app: &App, rows: Vec<El>) -> El {
    col()
        .w_full()
        .h_full()
        .fill(app.look().c.background)
        .padding(20.0)
        .gap(20.0)
        .children(rows)
}

fn grid(app: &App, finish: Finish) -> El {
    let rows = SHAPES.iter().map(|shape| {
        let faces = COLOURS.iter().map(|colour| {
            let avatar = face(shape.name, colour.name);
            Face::new(format!("{}-{}", shape.name, colour.name), Some(&avatar))
                .size(48.0)
                .finish(finish)
                .el(app.look())
        });
        row().gap(16.0).children(faces)
    });
    page(app, rows.collect()).gap(16.0)
}

/// Each mood at each size, all on one clock so the pictures are the same every time.
fn moods(app: &App) -> El {
    let moods = [
        Mood::Idle,
        Mood::Alive(0.0),
        Mood::Alive(0.5),
        Mood::Alive(1.0),
        Mood::Working,
    ];
    let rows = [20.0, 32.0, 96.0].map(|size| {
        let faces = moods.iter().enumerate().map(|(i, mood)| {
            let avatar = face(
                ["round", "ghost", "cloud", "clover", "nub"][i],
                ["blue", "red", "white", "purple", "green"][i],
            );
            Face::new(format!("mood-{i}"), Some(&avatar))
                .size(size)
                .mood(*mood)
                .clock(0.0)
                .el(app.look())
        });
        row().h(size).gap(28.0).items_center().children(faces)
    });
    page(app, rows.into())
}

fn follow(app: &App) -> El {
    let big = Face::new("follow", Some(&face("round", "blue")))
        .size(160.0)
        .el(app.look());
    page(app, vec![big])
}

fn orbs(app: &App) -> El {
    use OrbState::*;
    let states = [
        Working, Gyro, Blink, Searching, Lighthouse, Background, Waiting, Retrying, Reasoning, Compacting,
    ];
    let rows = [16.0, 20.0].map(|size| {
        let orbs = states.map(|state| Orb::new(state).size(size).el(app.look()));
        row().h(size).gap(16.0).items_center().children(orbs)
    });
    page(app, rows.into())
}

fn avatars(app: &App) -> El {
    let look = app.look();
    // A picture where the network's would be, so no scene goes looking for one.
    let people = ["Yogesh", "ana", "octocat", "?"].map(|name| faces::person(look, name, 16.0));
    let small = faces::person(look, "zoe", 14.0);
    let sessions = ["one", "two", "three", "four"].map(|id| faces::session_avatar(look, id));
    let swatches = COLOURS.iter().map(|c| faces::swatch(look, c, 28.0));
    let line = || row().h(28.0).gap(12.0).items_center();
    page(
        app,
        vec![
            line().children(people).child(small),
            line().children(sessions),
            line().children(swatches),
        ],
    )
}

fn track(app: &App) -> El {
    let look = app.look();
    let tracks = [(1, 0), (2, 0), (2, 1), (5, 2), (12, 0), (12, 6), (12, 11)];
    let rows = tracks.map(|(count, active)| el().child(faces::dot_track(look, count, active)));
    page(app, rows.into())
}

const SCENES: &[Scene] = &[
    ("shape-colour-grid", |app| {
        app.stage((792.0, 664.0), |app| grid(app, Finish::Gradient))
    }),
    ("shape-colour-grid-flat", |app| {
        app.stage((792.0, 664.0), |app| grid(app, Finish::Flat))
    }),
    ("states", |app| app.stage((632.0, 228.0), moods)),
    ("follow", |app| app.stage((200.0, 200.0), follow)),
    ("orbs", |app| app.stage((400.0, 100.0), orbs)),
    ("avatars", |app| app.stage((520.0, 164.0), avatars)),
    ("dot-track", |app| app.stage((76.0, 202.0), track)),
];

fn main() {
    snapshot::run(SCENES);
}
