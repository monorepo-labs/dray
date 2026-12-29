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

/// What's New's picture, `changelog/feed-posts.png`: Labs' two posts at 16:9, down
/// to the box for an answer of one's own. 2560×1440 at `--scale 4`.
fn picture(app: &mut App) {
    app.use_parts(PARTS);
    app.stage((640.0, 360.0), |app| {
        let posts = col()
            .w(600.0)
            .h(TO_THE_BOX)
            .clip_y()
            .children(app.draw(Place::FeedSample));
        let ground = col().w_full().h_full().center().pb(4.0);
        ground.fill(app.look().sheet()).child(posts)
    });
}

/// How far down the two posts that box ends.
const TO_THE_BOX: f32 = 294.0;

fn main() {
    snapshot::run(&[
        ("whats-new", picture),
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
