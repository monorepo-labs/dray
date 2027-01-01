//! `./snap media`

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rune::{El, col, el, row};
use ui_base::{Action, App, Place, Shown, fixture, json, snapshot};

const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../desktop/demo");

fn item(file: &str) -> Shown {
    Shown {
        src: format!("{DEMO}/{file}"),
        name: file.rsplit('/').next().unwrap_or(file).into(),
        video: file.ends_with(".mp4"),
    }
}

const PICTURES: [&str; 3] = [
    "bots-video/homepage.jpg",
    "product-shot/bot-view.png",
    "product-shot/task-view.png",
];
const H264: &str = "video-thumbs/normal.mp4";
const LATE: &str = "video-thumbs/late-start.mp4";
const VP9: &str = "bots-video/changelog.mp4";

/// `count` pictures, the third a recording.
fn some(count: usize) -> Vec<Shown> {
    (0..count)
        .map(|i| item(if i == 2 { VP9 } else { PICTURES[i % 3] }))
        .collect()
}

/// What `read_file` says: a picture's bytes, and of any other path the recording it lets through.
fn plays(app: &mut App, file: &str) {
    let path = item(file).src;
    app.answer_with(&["read_file"], move |_, args| {
        let asked = args["path"].as_str().unwrap_or_default();
        if asked.ends_with(".mp4") {
            return Ok(json!({ "kind": "video", "path": path }));
        }
        let body = BASE64_STANDARD.encode(std::fs::read(asked).map_err(|e| e.to_string())?);
        Ok(json!({ "kind": "image", "dataUrl": format!("data:image/png;base64,{body}") }))
    });
}

fn setup(app: &mut App) {
    app.use_parts(&[&part_media::Media]);
    fixture::world(app);
    plays(app, VP9);
}

/// The viewer over an empty window.
fn viewer(app: &mut App, items: Vec<Shown>, at: usize) {
    setup(app);
    app.stage((1200.0, 800.0), |_| el());
    app.act(Action::ViewMedia { items, at }, &mut rune::Tx::default());
}

/// In a message's column, as wide as the transcript's.
fn message(app: &mut App, draw: fn(&App) -> El) {
    setup(app);
    app.stage((720.0, 460.0), draw);
}

fn player(app: &App, file: &str) -> El {
    let player = app.draw(Place::Player(file, &[item(file)], 0));
    col().w_full().padding(16.0).children(player)
}

fn main() {
    snapshot::run(&[
        ("viewer", |app| viewer(app, some(12), 6)),
        ("viewer-first", |app| viewer(app, some(12), 0)),
        ("viewer-video", |app| viewer(app, some(12), 2)),
        ("viewer-few", |app| viewer(app, some(3), 1)),
        ("viewer-one", |app| viewer(app, some(1), 0)),
        ("viewer-missing", |app| viewer(app, vec![item("gone.png")], 0)),
        ("viewer-refused", |app| {
            setup(app);
            plays(app, "README.md");
            app.stage((1200.0, 800.0), |_| el());
            let items = vec![item(PICTURES[0]), item("gone.mp4")];
            app.act(Action::ViewMedia { items, at: 1 }, &mut rune::Tx::default());
        }),
        ("player", |app| message(app, |app| player(app, VP9))),
        ("player-small", |app| {
            message(app, |app| player(app, H264));
            plays(app, H264);
        }),
        ("player-late", |app| {
            message(app, |app| player(app, LATE));
            plays(app, LATE);
        }),
        ("player-missing", |app| {
            message(app, |app| player(app, "gone.mp4"));
            plays(app, "gone.mp4");
        }),
        ("thumbs", |app| {
            message(app, |app| {
                row()
                    .padding(16.0)
                    .gap(8.0)
                    .children([PICTURES[0], VP9, "gone.png"].map(|file| {
                        let item = item(file);
                        el().size(96.0, 96.0)
                            .radius(12.0)
                            .clip_rounded(12.0)
                            .children(app.draw(Place::Thumb(&item)))
                    }))
            })
        }),
    ]);
}
