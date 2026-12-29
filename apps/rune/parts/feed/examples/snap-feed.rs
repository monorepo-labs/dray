//! `./snap feed`: the Feed on the design's posts, live, so `--script` can press things.

use ui_base::rune::col;
use ui_base::{App, Page, Part, Place, snapshot};

#[path = "../fixtures/posts.rs"]
#[allow(dead_code)]
mod posts;

const PARTS: &[&dyn Part] = &[
    &part_cards::Cards,
    &part_dictation::Dictation,
    &part_media::Media,
    &ui_prs::PrData,
    &part_feed::Feed,
];

/// The page as wide as the window leaves it beside the sidebar.
fn show(app: &mut App, names: &[&str], height: f32) {
    posts::feed(app, PARTS, names, |_, _| Ok(()));
    app.stage((1194.0, height), |app| {
        let page = col().w_full().h_full().pt(40.0).fill(app.look().c.background);
        page.children(app.draw(Place::Page(Page::Feed)))
    });
}

fn main() {
    snapshot::run(&[
        ("timeline", |app| {
            let all = ["migrate", "pricing", "reminders", "numbers"];
            show(app, &all, 984.0);
        }),
        ("permissions", |app| show(app, &["migrate", "signin", "compare"], 760.0)),
        ("done", |app| show(app, &["portal", "launch", "numbers"], 1400.0)),
        ("review", |app| show(app, &["csv", "footer", "several"], 1200.0)),
        ("empty", |app| show(app, &[], 984.0)),
        // With `--script parts/feed/fixtures/acted.json --at 2`.
        ("acted", |app| {
            show(app, &["migrate", "pricing", "signin", "numbers"], 960.0)
        }),
        // With `--script parts/feed/fixtures/reply.json --at 2`.
        ("reply", |app| show(app, &["migrate", "numbers"], 440.0)),
    ]);
}
