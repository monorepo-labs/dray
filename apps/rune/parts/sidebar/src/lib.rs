//! The left column: the ways in, the bots' inbox, and the task list
//! (`Sidebar.tsx`). The order of the rows is `ui_store::order`'s.

mod bots;
mod dots;
mod filter;
mod hover;
mod list;
mod marks;
mod menu;
mod rail;
mod row;
mod runs;
mod scope;
mod spaces;
mod swipe;
mod watch;

use std::time::Instant;

use rune::{
    Anim, Color, El, Icon, Key, KeyEvent, Mods, Side, TextEdit, TextStyle, Tx, col, el, icon, row as hrow, text,
};
use ui_base::icons::dray;
use ui_base::kit::{Look, TRANSITION, Tip, grow, kbd, list_row};
use ui_base::shell::{SIDEBAR_DEFAULT, SIDEBAR_RAIL};
use ui_base::store::Read;
use ui_base::{
    Action, App, DraftRow, FeedFacts, Page, Part, Place, Reply, Shortcut, Start, Value, fade, hint, json, keycaps,
    pressed, type_,
};

use crate::scope::Scope;
use crate::swipe::{HAS_SWIPE, swipeable};

/// The post with a heart in it, `apps/desktop/frames/_feed/shell.tsx`.
static FEED: Icon = Icon::svg(
    "dray-feed",
    r##"<svg viewBox="0 0 16 16"><path fill="currentColor" fill-rule="evenodd" d="M5.25 1.5h5.5A3.75 3.75 0 0 1 14.5 5.25v3.5a3.75 3.75 0 0 1-3.75 3.75H8.6l-2.75 2.2a.7.7 0 0 1-1.1-.55V12.5A3.75 3.75 0 0 1 1.5 8.75v-3.5A3.75 3.75 0 0 1 5.25 1.5ZM8 5.1C7.3 3.95 4.9 4 4.9 6.05c0 1.7 1.9 2.95 3.1 3.85 1.2-.9 3.1-2.15 3.1-3.85C11.1 4 8.7 3.95 8 5.1Z"></path></svg>"##,
);

pub struct Sidebar;

/// What only the sidebar remembers.
#[derive(Default)]
struct State {
    drafts_shown: bool,
    search: Option<TextEdit>,
    search_focused: bool,
    /// An empty search lost the focus and shuts as the mouse button comes up:
    /// sooner, and what was pressed would move from under the pointer.
    folding: bool,
    /// When a mouse button last came up.
    released: Option<Instant>,
    /// The row under the pointer, and the one the keyboard is in. Either draws its buttons.
    hovered: Option<String>,
    focused: Option<String>,
    /// Delete was pressed once, on this row's menu.
    armed: Option<String>,
    window: list::Window,
    /// Where the step chords last landed, while the selection is still there.
    stepped: Option<String>,
    /// The step chords' modifiers read the rows either side, and no step has followed.
    ready: bool,
    /// The checkout a dev build runs from. `None` in a release.
    dev: Option<String>,
    /// The repos whose marks are being read.
    watching: Option<ui_prs::Watch>,
    /// The modifiers down, to tell one pressed from one let go.
    mods: Mods,
    /// A bot's row being dragged.
    held: Option<bots::Held>,
    /// That drag was let go, so the press it ends in opens nothing.
    dropped: bool,
    /// The bots' order is on its way to their servers.
    placing: usize,
}

impl Part for Sidebar {
    fn id(&self) -> &'static str {
        "sidebar"
    }

    fn init(&self, app: &mut App) {
        // A snapshot has no window, and would differ from one checkout to the next.
        let dev = (cfg!(debug_assertions) && app.handle().is_some()).then(list::checkout);
        if dev.is_some() {
            list::read_finish(app);
        }
        app.part_mut::<State>().dev = dev;
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Sidebar => Some(sidebar(app)),
            Place::Overlay => {
                menu::float(app);
                bots::float(app);
                filter::float(app);
                None
            }
            Place::SpaceSwitcher => spaces::switcher(app),
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        match name {
            // The stream moves none of what follows, and never stops.
            "agent_event" => return,
            "session_deleted" => forget(app, id),
            "session_changed" if payload["archived"] == true => filter::forget(app, id),
            _ => {}
        }
        moved(app, tx);
    }

    fn landed(&self, _: &Read, app: &mut App, tx: &mut Tx) {
        moved(app, tx);
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::Follow(path) => {
                filter::follow(app, path);
                return true;
            }
            Action::LeaveSpace => {
                filter::change_space(app, None, tx);
                return true;
            }
            Action::Open(id) if !filter::may_show(app, id) => {
                app.act(Action::Go(Page::NewTask), tx);
                return true;
            }
            Action::Open(id) => {
                list::left_walk(app, Some(id));
                list::reveal(app, id, tx);
            }
            Action::OpenBot(id) if !filter::may_show_bot(app, id) => {
                app.act(Action::Go(Page::NewTask), tx);
                return true;
            }
            // Neither the settled list nor the drafts have the bots' chats, so opening one leaves both.
            Action::OpenBot(_) => {
                app.nav.settled = false;
                app.part_mut::<State>().drafts_shown = false;
                list::left_walk(app, None);
                watch::follow(app);
            }
            Action::OpenDraft(id) => tx.scroll_into_view(row::draft_key(id)),
            Action::OpenDrafts => {
                list::show_drafts(app, true, tx);
                return true;
            }
            Action::Go(Page::Task) => list::show_open(app, tx),
            Action::Go(Page::NewTask | Page::NewBot | Page::Feed) => list::left_walk(app, None),
            _ => {}
        }
        false
    }

    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        list::other_key(app, key, tx);
        false
    }

    fn modifiers(&self, held: Mods, app: &mut App) {
        list::arm(app, held);
    }

    fn released(&self, app: &mut App, _: &mut Tx) {
        list::fold_search(app);
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let is = |s| pressed(app, s, key, tx);
        let step = is(Shortcut::SessionNext) as isize - is(Shortcut::SessionPrev) as isize;
        let jump = is(Shortcut::GroupNext) as isize - is(Shortcut::GroupPrev) as isize;
        if step != 0 {
            list::walk(app, step, tx);
        } else if jump != 0 {
            list::walk_runs(app, jump, tx);
        } else if is(Shortcut::Search) {
            list::open_search(app, tx);
        } else if is(Shortcut::FilterPrev) || is(Shortcut::FilterNext) {
            if Scope::of(app).first().is_none() {
                return false;
            }
            let delta = is(Shortcut::FilterNext) as isize * 2 - 1;
            filter::step(app, delta, tx);
        } else if is(Shortcut::SessionNew) {
            app.act(Action::Go(Page::NewTask), tx);
        } else if is(Shortcut::FeedOpen) {
            app.act(Action::Go(Page::Feed), tx);
        } else if is(Shortcut::IssuesOpen) {
            app.act(Action::Go(Page::Issues), tx);
        } else if is(Shortcut::PullsOpen) {
            app.act(Action::Go(Page::Pulls), tx);
        } else {
            return false;
        }
        true
    }

    fn jump_rows(&self, app: &App) -> Option<Vec<String>> {
        let drafts = runs::drafts_shown(app);
        Some(if drafts { Vec::new() } else { list::ordered(app) })
    }

    /// Last, so a dialog, a field or a panel has the first claim on Escape.
    fn key_last(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let bare = key.mods == Mods::default();
        key.key == Key::Escape && bare && list::back(app, tx)
    }
}

/// A session, a project or the reader may have moved: what is on screen must be
/// in the space, and the marks read those of what is listed.
fn moved(app: &mut App, tx: &mut Tx) {
    watch::follow(app);
    filter::keep_in_space(app, tx);
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// The kit's cap on the sidebar's own ground, which a light page draws darker.
fn keycap(look: &Look, key: &str) -> El {
    kbd(look, key).fill(keycap_fill(look, 1.0))
}

fn keycap_fill(look: &Look, dark: f32) -> Color {
    match look.dark {
        true => fade(look.c.muted, dark),
        false => fade(look.c.foreground, 0.13),
    }
}

/// The task the reader is on, behind a page over it included. None on the
/// new-task page, which is on no task.
fn current(app: &App) -> Option<&str> {
    let on = !matches!(app.nav.page, Page::NewTask | Page::NewBot);
    app.nav.session.as_deref().filter(|_| on)
}

/// Tasks saved and not started, which the new-task page holds.
fn drafts(app: &App) -> &[DraftRow] {
    app.part::<Start>().map_or(&[], |s| &s.drafts)
}

/// The draft in the composer, while the composer is what is up.
fn open_draft(app: &App) -> Option<&str> {
    let start = app.part::<Start>().filter(|_| app.nav.page == Page::NewTask)?;
    start.draft.as_deref()
}

fn sidebar(app: &App) -> El {
    let feed = || way_in(app, "Feed", &FEED, Some(Shortcut::FeedOpen), Page::Feed);
    let strip = col().key("ways").px(8.0).pt(12.0).gap(1.0);
    let strip = strip.children(app.feed_on().then(feed)).children([
        way_in(
            app,
            "New Task",
            &dray::NEW_TASK,
            Some(Shortcut::SessionNew),
            Page::NewTask,
        ),
        way_in(app, "Issues", &dray::ISSUES, Some(Shortcut::IssuesOpen), Page::Issues),
        way_in(
            app,
            "Pull requests",
            &dray::PULLS,
            Some(Shortcut::PullsOpen),
            Page::Pulls,
        ),
        way_in(app, "New bot", &dray::NEW_BOT, None, Page::NewBot),
    ]);
    let column = col()
        .key("sidebar")
        .role("navigation")
        .label("Tasks")
        .w_full()
        .h_full()
        .min_h(0.0)
        // Another view's list takes the last one's place at once, as do the search and the header.
        .instant_changes()
        .child(strip)
        .children(bots::bots(app));
    let column = if app.rail() {
        column.children(rail::below(app))
    } else {
        column
            .children(list::header(app).map(|e| hides(app, e)))
            .children(list::search(app).map(|e| hides(app, e)))
            .child(hides(app, list::list(app)))
            .children(app.draw(Place::SidebarFoot).map(|e| still(app, e)))
            .children(list::dev_badge(app).map(|e| hides(app, e)))
            .children(app.folding().map(|_| rail::foot(app, &Scope::of(app))))
    };
    if HAS_SWIPE { swipeable(column) } else { column }
}

/// While the sidebar folds or opens, its edge passes over what is under the
/// bots, which keeps its width, or every row would be laid out again each frame.
fn still(app: &App, e: El) -> El {
    match app.folding() {
        Some(_) => e.w(SIDEBAR_DEFAULT),
        None => e,
    }
}

/// [`still`], for what the rail has none of.
fn hides(app: &App, e: El) -> El {
    fades(app, still(app, e))
}

/// Goes as the sidebar folds, and comes back as it opens.
fn fades(app: &App, e: El) -> El {
    match app.folding() {
        Some(share) => e.opacity(share),
        None => e,
    }
}

/// One of the rows at the top, drawn as an unselected session row is.
fn way_in(app: &App, name: &'static str, glyph: &'static rune::Icon, shortcut: Option<Shortcut>, page: Page) -> El {
    let look = app.look();
    // New Task is a verb rather than a place, so it is never lit.
    let on = app.nav.main() == page && matches!(page, Page::Issues | Page::Pulls | Page::Feed);
    let ink = if on {
        look.c.foreground
    } else {
        fade(look.c.foreground, 0.8)
    };
    let caps = shortcut.map(|s| keycaps(app, s)).unwrap_or_default();
    // How far the edge is on its way to the rail.
    let width = app.sidebar_width().unwrap_or(SIDEBAR_DEFAULT);
    let near = ((SIDEBAR_DEFAULT - width) / (SIDEBAR_DEFAULT - SIDEBAR_RAIL)).clamp(0.0, 1.0);
    let e = list_row(look, format!("way/{name}"), on)
        .label(name)
        // A button's own edge, which only the keyboard shows.
        .border(1.0, Color::TRANSPARENT)
        .focus_border(look.c.ring)
        .press_offset(0.0, 1.0)
        .press_motion(Anim::INSTANT, Anim::INSTANT)
        .pl(7.0 + 5.0 * near)
        .pr(7.0 - 6.0 * near)
        // The filled icons sit at 80% beside a label and at full strength alone.
        .child(icon(glyph, 16.0).color(ink).dim(0.8 + 0.2 * near))
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Go(page), tx));
    // React's dark hover outranks the lit fill, so the row dims under the pointer.
    let e = if on && look.dark {
        e.hover_fill(fade(look.sidebar_selected(), 0.5))
            .hover_motion(TRANSITION, TRANSITION)
    } else {
        e
    };
    let waiting = app.part::<FeedFacts>().map_or(0, |f| f.waiting);
    let waiting = (page == Page::Feed && waiting > 0).then_some(waiting);
    if app.rail() {
        let dot = || {
            el().key("waiting")
                .absolute(24.0, 4.0)
                .size(6.0, 6.0)
                .radius(3.0)
                .fill(look.c.accent_command)
        };
        let e = e.children(waiting.map(|_| dot()));
        let caps = shortcut.map(|s| hint(app, &[s])).unwrap_or_default();
        let tip = Tip::new(name).keys(caps).side(Side::Right);
        return app.tip(&format!("way/{name}"), e, tip);
    }
    let words = text(name).font(type_::medium(type_::UI)).color(ink).nowrap();
    let caps = match waiting {
        Some(waiting) => {
            let style = TextStyle {
                features: "'tnum' 1",
                ..type_::medium(type_::UI)
            };
            let count = text(waiting.to_string()).font(style).color(look.c.accent_command);
            hrow().pr(4.0).child(count)
        }
        None => hrow().gap(4.0).children(caps.iter().map(|cap| keycap(look, cap))),
    };
    let label = hrow().grow(1.0).min_w(0.0).gap(4.0).items_center();
    e.gap(4.0)
        .child(fades(app, label.child(words).child(grow()).child(caps)))
}

/// A focusable list row whose child buttons do not press it.
fn pressable(app: &App, e: El) -> El {
    e.focus_ring(2.0, 0.0, app.look().var("--sidebar-ring"))
}

/// Writes a session's flags and folds the answer in. `then` runs once they hold.
fn set_flags(app: &mut App, id: &str, flags: Value, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let here = app.store.here();
    app.write_flags(id, flags, move |app, reply, tx| wrote(app, here, reply, then, tx));
}

/// A command that answers the session as it now is, or null where nothing was changed.
fn write(app: &mut App, cmd: &'static str, args: Value, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let here = app.store.here();
    app.call(cmd, args, move |app, reply, tx| wrote(app, here, reply, then, tx));
}

fn wrote(app: &mut App, here: u64, reply: Reply, then: impl FnOnce(&mut App, &mut Tx), tx: &mut Tx) {
    match reply {
        Ok(item) => {
            if item["sessionId"].is_string() {
                app.chats(|store| store.event("session_changed", &item));
                then(app, tx);
            }
        }
        Err(e) => app.store.fail(here, ui_base::error_text(&e)),
    }
}

/// Leaves a task that is gone, for the composer rather than a neighbour nobody
/// picked. A page over it stays up.
fn forget(app: &mut App, id: &str) {
    if app.nav.session.as_deref() != Some(id) {
        return;
    }
    app.nav.session = None;
    if app.nav.page == Page::Task {
        app.nav.page = Page::NewTask;
    }
}

/// Takes a task off the live list, or puts it back and opens it.
fn settle(app: &mut App, id: &str, settled: bool, tx: &mut Tx) {
    let about = id.to_string();
    if settled {
        return app.act(Action::Settle(about), tx);
    }
    set_flags(app, id, json!({ "archived": false }), move |app, tx| {
        // The search that found it would hide everything but it in the live list.
        list::close_search(app);
        app.nav.settled = false;
        app.part_mut::<State>().drafts_shown = false;
        watch::follow(app);
        app.act(Action::Open(about), tx);
    });
}

/// What a snapshot can't reach by holding a key or the pointer: puts the part in a state directly.
pub mod scene {
    use super::*;

    /// Answers the marks as the server does, off `{ repo: { branch: mark } }`.
    pub fn marks(app: &mut App, marks: Value) {
        app.answer_with(&["pr_marks"], move |_, args| {
            let repo = marks[args["cwd"].as_str().unwrap_or_default()].as_object();
            Ok(repo.map(|m| m.values().cloned().collect()).unwrap_or_default())
        });
        watch::follow(app);
    }

    pub fn settled(app: &mut App) {
        app.nav.settled = true;
    }

    /// The drafts view over `list`, its first draft open.
    pub fn drafts(app: &mut App, list: &Value) {
        let drafts: Vec<_> = list.as_array().into_iter().flatten().map(draft_row).collect();
        let start = app.part_mut::<Start>();
        start.draft = drafts.first().map(|d| d.id.clone());
        start.drafts = drafts;
        app.part_mut::<State>().drafts_shown = true;
    }

    fn draft_row(draft: &Value) -> DraftRow {
        let text = |key: &str| draft[key].as_str().map(String::from);
        DraftRow {
            id: text("id").unwrap_or_default(),
            title: text("title").unwrap_or_default(),
            project: text("project"),
            created: text("created").unwrap_or_default(),
        }
    }

    /// The pointer on a row.
    pub fn reach(app: &mut App, id: &str) {
        app.part_mut::<State>().hovered = Some(id.into());
    }

    /// The jump modifier held.
    pub fn badges(app: &mut App) {
        app.show_jump();
    }

    /// Delete pressed once on menu `id`.
    pub fn arm(app: &mut App, id: &str) {
        app.part_mut::<State>().armed = Some(id.into());
    }

    pub fn search(app: &mut App, query: &str) {
        let state = app.part_mut::<State>();
        state.search = Some(TextEdit::new(query));
        state.search_focused = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::store::fixture::session;

    fn app() -> App {
        let mut app = App::bare();
        Sidebar.init(&mut app);
        app.store.sessions = vec![
            session("a", "One", "2026-01-02T00:00:00Z"),
            session("b", "Two", "2026-01-01T00:00:00Z"),
        ];
        app.store.listed = true;
        app.nav.session = Some("a".into());
        app.nav.page = Page::Task;
        app
    }

    #[test]
    fn a_task_deleted_elsewhere_leaves_for_the_composer_but_not_a_page_over_it() {
        let tx = &mut Tx::default();
        let mut app = app();
        Sidebar.event("session_deleted", &json!({ "sessionId": "b" }), &mut app, tx);
        assert_eq!((app.nav.session.as_deref(), app.nav.page), (Some("a"), Page::Task));
        app.nav.page = Page::Issues;
        Sidebar.event("session_deleted", &json!({ "sessionId": "a" }), &mut app, tx);
        assert_eq!((app.nav.session.as_deref(), app.nav.page), (None, Page::Issues));
        app.nav.session = Some("b".into());
        app.nav.page = Page::Task;
        Sidebar.event("session_deleted", &json!({ "sessionId": "b" }), &mut app, tx);
        assert_eq!((app.nav.session.as_deref(), app.nav.page), (None, Page::NewTask));
    }

    #[test]
    fn a_task_on_a_machine_that_is_away_is_not_settled() {
        let mut app = app();
        app.store.sessions[0].cwd = "dray://box/srv/p".into();
        app.store.offline.insert("box".into(), "Disconnected".into());
        settle(&mut app, "a", true, &mut Tx::default());
        assert!(app.store.sessions.iter().any(|s| s.session_id == "a"));
        assert!(!app.store.sessions[0].archived);
    }

    #[test]
    fn a_bots_chat_is_in_neither_the_drafts_nor_the_settled_list() {
        let mut app = app();
        app.part_mut::<State>().drafts_shown = true;
        Sidebar.act(&Action::OpenBot("b".into()), &mut app, &mut Tx::default());
        assert!(!state(&app).drafts_shown);
    }

    #[test]
    fn the_saved_as_draft_card_opens_the_drafts_over_the_settled_list() {
        let mut app = app();
        app.nav.settled = true;
        for _ in 0..2 {
            assert!(Sidebar.act(&Action::OpenDrafts, &mut app, &mut Tx::default()));
            assert!(state(&app).drafts_shown && !app.nav.settled);
        }
    }

    /// `escape.test.ts`, against the one thing the sidebar does with the key.
    #[test]
    fn only_a_bare_escape_leaves_the_drafts() {
        let mut app = App::with_parts(&[&Sidebar]);
        app.part_mut::<State>().drafts_shown = true;
        let shift = Mods {
            shift: true,
            ..Mods::NONE
        };
        let cmd = Mods {
            cmd: true,
            ..Mods::NONE
        };
        for (key, mods, taken) in [
            (Key::Escape, shift, false),
            (Key::Enter, Mods::NONE, false),
            (Key::Command('.'), cmd, false),
            (Key::Escape, Mods::NONE, true),
            // Nothing is left to leave.
            (Key::Escape, Mods::NONE, false),
        ] {
            let shown = state(&app).drafts_shown;
            let key = KeyEvent { key, mods };
            assert_eq!(app.last_key(&key, &mut Tx::default()), taken);
            assert_eq!(state(&app).drafts_shown, shown && !taken);
        }
    }
}
