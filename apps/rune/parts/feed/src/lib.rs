//! The Feed, the page the app opens on where the reader has it on: what waits on
//! them and what has finished, as posts by their bots and tasks
//! (`apps/desktop/frames/feed`). Off, as it is until Settings › Labs turns it on,
//! nothing here runs but `sample`, which draws the picture on its card there.
//!
//! `posts` says what makes one. `heard` reads what was said, `gather` puts the
//! two together, `items` keeps each post and what the reader did to it, `acts`
//! is what their presses do, and `view` draws.

mod acts;
mod gather;
mod glyphs;
mod heard;
mod items;
mod media;
mod posts;
mod reply;
mod sample;
#[cfg(test)]
mod tests;
mod view;
mod words;

use std::cell::Cell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use rune::{El, Tx};
use ui_base::dray_core::analytics::FeedCount;
use ui_base::{Action, App, FeedFacts, Page, Part, Place, Report, Value};
use ui_prs::Watch;

use heard::Heard;
use items::Item;

pub struct Feed;

#[derive(Default)]
struct State {
    heard: Heard,
    items: Vec<Item>,
    /// Questions put away here, by id. Kept, as the server's word that one has
    /// gone may come after it said so.
    closed: HashSet<String>,
    /// What the posts were last worked out from.
    basis: Option<u64>,
    /// The window's clock, at the last frame.
    clock: f64,
    /// The post with the caret in its box, by key. The window going to the back
    /// takes the caret, and leaves this as it was.
    writing: Option<String>,
    /// The post under the pointer, by key.
    hovered: Option<String>,
    /// The name under the pointer, which is underlined.
    lit: Option<String>,
    scrolled: Rc<Cell<f32>>,
    /// Which posts the list has in view.
    in_view: Range<usize>,
    /// New posts went in above the one the reader was on, from the top of the
    /// list: where that left them, once it is known.
    pushed: Option<Option<f32>>,
    /// The repos whose pull requests the posts show.
    watching: Option<Watch>,
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// Whether the reader can see the posts.
fn on_screen(app: &App) -> bool {
    app.nav.page == Page::Feed && !app.covered() && !app.out_of_sight()
}

/// Adds one to the day's numbers.
fn count(app: &mut App, what: FeedCount) {
    app.report(Report::Feed(what));
}

/// Has the pull requests of the posts read while the page is up.
fn watch(app: &mut App) {
    let shown = app.nav.page == Page::Feed;
    let items = state(app).items.iter().filter(|_| shown);
    let mut paths: Vec<String> = items
        .filter_map(|i| Some(view::pr_session(app, i)?.project_path.clone()))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    let watch = Watch {
        // The lines each changed come with its title.
        listed: paths.clone(),
        paths,
        ..Watch::default()
    };
    if state(app).watching.as_ref() != Some(&watch) {
        app.part_mut::<State>().watching = Some(watch.clone());
        ui_prs::watch_as(app, "feed", watch);
    }
}

/// Tells the rest of the app what it asks of the Feed. True where that is news.
fn tell(app: &mut App) -> bool {
    let items = &state(app).items;
    let facts = FeedFacts {
        waiting: items.iter().filter(|i| i.waits()).count(),
        reply: items::typing(items).map(|i| reply::composer(&i.post.key)),
    };
    let told = app.part_mut::<FeedFacts>();
    let news = (told.waiting, &told.reply) != (facts.waiting, &facts.reply);
    *told = facts;
    news
}

/// Has nothing of the Feed left once it is off. Words not sent go to their
/// chat's own box.
fn put_away(app: &mut App, tx: &mut Tx) {
    let items = std::mem::take(app.part_mut::<State>()).items;
    for mut item in items {
        if let Some(text) = item.take_draft() {
            let composer = Some(item.who.chat);
            app.act(Action::AppendDraft { composer, text }, tx);
        }
    }
    *app.part_mut::<FeedFacts>() = FeedFacts::default();
    ui_prs::watch_as(app, "feed", Watch::default());
}

impl Part for Feed {
    fn id(&self) -> &'static str {
        "feed"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
        app.part_mut::<FeedFacts>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Page(Page::Feed) => Some(view::page(app)),
            Place::FeedSample => Some(sample::draw(app)),
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        if !app.feed_on() {
            return;
        }
        match name {
            "session_status" if payload["status"] == "completed" => {
                if let Some(id) = payload["sessionId"].as_str() {
                    app.part_mut::<State>().heard.ended(id);
                }
            }
            // A server is back, so what it could not be asked is asked again.
            "live_state" | "servers_changed" => app.part_mut::<State>().heard.retry(),
            _ => {}
        }
    }

    fn connected(&self, app: &mut App) {
        if !app.feed_on() {
            return;
        }
        app.part_mut::<State>().heard.retry();
    }

    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        if !app.feed_on() {
            return false;
        }
        app.part_mut::<State>().clock = clock;
        items::show(app);
        let mut moved = reply::tidy(app, tx);
        // Twice, as a read a snapshot answers at once moves it again.
        for _ in 0..2 {
            let basis = gather::basis(app);
            if state(app).basis == Some(basis) {
                break;
            }
            app.part_mut::<State>().basis = Some(basis);
            heard::follow(app, gather::unread(app));
            let fresh = gather::posts(app);
            items::merge(app, fresh, tx);
            moved = true;
        }
        moved |= items::tick(app, tx);
        watch(app);
        tell(app) | moved
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        if *action == Action::FeedTurned(false) {
            put_away(app, tx);
        }
        if !app.feed_on() {
            return false;
        }
        match action {
            Action::Go(Page::Feed) => {
                if app.nav.page != Page::Feed || app.nav.settings_open() {
                    count(app, FeedCount::Opened);
                }
                false
            }
            Action::Answered { request, said } => {
                acts::answered(app, request, said.clone(), tx);
                false
            }
            Action::AppendDraft { composer, text } => reply::append(app, composer.as_deref(), text, tx),
            Action::ReplaceInDraft { composer, old, new } => reply::replace(app, composer.as_deref(), old, new, tx),
            Action::FocusComposer => reply::focus(app, tx),
            Action::ComposerError(why) => reply::complain(app, why.clone()),
            _ => false,
        }
    }
}
