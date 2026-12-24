//! `./snap pictures`: the rows of pictures, on their own.

use rune::{El, col, text};
use ui_base::snapshot::{self, Scene};
use ui_base::{App, type_};
use ui_pictures::{Media, MediaSet, Picture, Root, Side, gallery, gallery_picture, image_row, media_row, proof_image};

const SCENES: &[Scene] = &[
    ("sent-row", |app| app.stage((768.0, 120.0), |app| page(app, sent(app)))),
    ("sent-few", |app| app.stage((768.0, 120.0), |app| page(app, few(app)))),
    ("returned", |app| {
        app.stage((768.0, 720.0), |app| page(app, returned(app)))
    }),
    ("returned-narrow", |app| {
        app.stage((420.0, 420.0), |app| page(app, wide(app)))
    }),
    ("returned-mixed", |app| {
        app.stage((768.0, 360.0), |app| page(app, mixed(app)))
    }),
    ("media-tiles", |app| {
        app.stage((768.0, 120.0), |app| page(app, tiles(app)))
    }),
    ("gallery", |app| app.stage((768.0, 900.0), |app| page(app, run(app)))),
    ("proof", |app| app.stage((768.0, 1000.0), |app| page(app, proofs(app)))),
    ("missing", |app| {
        app.stage((768.0, 340.0), |app| page(app, missing(app)))
    }),
    ("placeholders", |app| {
        app.stage((768.0, 1000.0), |app| page(app, placeholders(app)))
    }),
];

fn main() {
    // The fixtures stand where Dray's own pictures do.
    let home = std::env::temp_dir().join(format!("snap-pictures-{}", std::process::id()));
    let shots = home.join("attachments");
    std::fs::create_dir_all(&shots).expect("a folder to draw from");
    let from = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures");
    for file in std::fs::read_dir(from).expect("the fixtures").flatten() {
        std::fs::copy(file.path(), shots.join(file.file_name())).expect("a fixture copied");
    }
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("DRAY_HOME", &home) };
    snapshot::run(SCENES);
    let _ = std::fs::remove_dir_all(&home);
}

fn path(name: &str) -> String {
    let home = std::env::var("DRAY_HOME").expect("set in main");
    format!("{home}/attachments/{name}")
}

fn pictures(names: &[&str]) -> Vec<Picture> {
    names.iter().map(|name| Picture::file(path(name))).collect()
}

fn page(app: &App, rows: Vec<Option<El>>) -> El {
    col()
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(16.0)
        .fill(app.look().sheet())
        .children(rows.into_iter().flatten())
}

fn sent(app: &App) -> Vec<Option<El>> {
    let all = pictures(&["wide.png", "tall.png", "square.png", "banner.png", "small.png"]);
    vec![image_row(app, "sent", None, &all, Side::Sent)]
}

fn few(app: &App) -> Vec<Option<El>> {
    vec![image_row(
        app,
        "sent",
        None,
        &pictures(&["wide.png", "tall.png"]),
        Side::Sent,
    )]
}

fn returned(app: &App) -> Vec<Option<El>> {
    let all = pictures(&["wide.png", "tall.png", "small.png", "square.png", "banner.png"]);
    vec![image_row(app, "returned", None, &all, Side::Returned)]
}

fn mixed(app: &App) -> Vec<Option<El>> {
    let all = pictures(&["tall.png", "small.png", "banner.png"]);
    vec![image_row(app, "mixed", None, &all, Side::Returned)]
}

fn wide(app: &App) -> Vec<Option<El>> {
    vec![image_row(app, "wide", None, &pictures(&["wide.png"]), Side::Returned)]
}

fn tiles(app: &App) -> Vec<Option<El>> {
    let mut media: Vec<_> = pictures(&["wide.png", "tall.png", "square.png", "banner.png"])
        .into_iter()
        .map(Media::Picture)
        .collect();
    media.insert(1, Media::Video(path("late.mp4")));
    vec![media_row(app, "media", None, &media)]
}

fn run(app: &App) -> Vec<Option<El>> {
    let set = MediaSet::default();
    let all = pictures(&["tall.png", "tall.png", "wide.png", "small.png", "banner.png"]);
    let tile = |(i, p)| gallery_picture(app, &format!("tile-{i}"), None, p, &set, || None);
    vec![Some(gallery(all.iter().enumerate().map(tile)))]
}

fn proofs(app: &App) -> Vec<Option<El>> {
    let set = MediaSet::default();
    let one = |(i, p): (usize, &Picture)| proof_image(app, &format!("proof-{i}"), None, p, &set, || None);
    let all = pictures(&["wide.png", "tall.png"]);
    let drawn = all.iter().enumerate().map(one);
    vec![Some(col().w_full().items_start().children(drawn))]
}

/// In a scroller that never says where it is, so asked their size and not drawn.
fn placeholders(app: &App) -> Vec<Option<El>> {
    let (set, root) = (MediaSet::default(), Root::new("nowhere"));
    let root = Some(&root);
    let wide = pictures(&["wide.png", "tall.png"]);
    let media: Vec<_> = wide.iter().cloned().map(Media::Picture).collect();
    vec![
        image_row(app, "sent", root, &wide, Side::Sent),
        media_row(app, "media", root, &media),
        Some(gallery([gallery_picture(app, "tile", root, &wide[0], &set, || None)])),
        Some(proof_image(app, "proof", root, &wide[1], &set, || None)),
    ]
}

/// A broken file in each place one can be.
fn missing(app: &App) -> Vec<Option<El>> {
    let look = app.look();
    let broken = pictures(&["broken.png"]);
    let set = MediaSet::default();
    let named = || {
        let name = text("broken.png").font(type_::CHAT).color(look.c.foreground);
        Some(name)
    };
    let tiles = [Media::Picture(broken[0].clone()), Media::Video(path("broken.png"))];
    vec![
        Some(proof_image(app, "broken", None, &broken[0], &set, named)),
        image_row(app, "sent", None, &broken, Side::Sent),
        media_row(app, "media", None, &tiles),
    ]
}
