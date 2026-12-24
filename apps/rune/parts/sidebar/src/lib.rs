//! The left column: the four ways in, the bots' inbox, and the task list
//! (`Sidebar.tsx`). The order of the rows is `ui_store::order`'s.

mod bots;
mod dots;
mod drafts;
mod filter;
mod hover;
mod jump;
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

use rune::{El, Key, KeyEvent, Mods, Side, TextEdit, Tx, col, icon, row as hrow, text};
use ui_base::icons::dray;
use ui_base::kit::{focus_ring, grow, kbd, list_row};
use ui_base::store::Read;
use ui_base::{Action, App, Page, Part, Place, Shortcut, Value, fade, json, keycaps, pressed, type_};

use crate::scope::Scope;
use crate::swipe::{HAS_SWIPE, swipeable};

pub struct Sidebar;

/// What only the sidebar remembers.
#[derive(Default)]
struct State {
    /// The settled list is asked for in place of the live one.
    settled: bool,
    drafts_shown: bool,
    drafts: drafts::Drafts,
    /// The draft in the new-task composer, while that page is up.
    open_draft: Option<String>,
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
    jump: jump::Jump,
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
    placing: bool,
}

impl Part for Sidebar {
    fn id(&self) -> &'static str {
        "sidebar"
    }

    fn init(&self, app: &mut App) {
        // A snapshot has no window, and would differ from one checkout to the next.
        let dev = (cfg!(debug_assertions) && app.handle().is_some()).then(list::checkout);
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

    fn connected(&self, app: &mut App) {
        drafts::reload(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        match name {
            // The stream moves none of what follows, and never stops.
            "agent_event" => return,
            "drafts_changed" => drafts::reload(app),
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
            Action::Open(id) if !filter::may_show(app, id) => {
                app.act(Action::Go(Page::NewTask), tx);
                return true;
            }
            Action::Open(id) => {
                drafts::leave(app);
                list::reveal(app, id, tx);
            }
            // Neither the settled list nor the drafts have the bots' chats, so opening one leaves both.
            Action::OpenBot(_) => {
                drafts::leave(app);
                let state = app.part_mut::<State>();
                (state.settled, state.drafts_shown) = (false, false);
                watch::follow(app);
            }
            Action::OpenDraft(id) => {
                if state(app).open_draft.as_ref() != Some(id) {
                    drafts::leave(app);
                }
                app.part_mut::<State>().open_draft = Some(id.clone());
                tx.scroll_into_view(row::draft_key(id));
            }
            // Issues and Pull requests go over the composer, and its draft is still there after.
            Action::Go(Page::NewTask | Page::NewBot) | Action::NewTaskIn(_) => drafts::leave(app),
            Action::Go(Page::Task) => list::show_open(app, tx),
            _ => {}
        }
        false
    }

    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        jump::key(app, key, tx)
    }

    fn modifiers(&self, held: Mods, app: &mut App) {
        jump::modifiers(app, held);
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
        } else if is(Shortcut::IssuesOpen) {
            app.act(Action::Go(Page::Issues), tx);
        } else if is(Shortcut::PullsOpen) {
            app.act(Action::Go(Page::Pulls), tx);
        } else {
            return false;
        }
        true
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

/// The task the reader is on, behind a page over it included. None on the
/// new-task page, which is on no task.
fn current(app: &App) -> Option<&str> {
    let on = !matches!(app.nav.page, Page::NewTask | Page::NewBot);
    app.nav.session.as_deref().filter(|_| on)
}

/// The draft in the composer, while the composer is what is up.
fn open_draft(app: &App) -> Option<&str> {
    state(app)
        .open_draft
        .as_deref()
        .filter(|_| app.nav.page == Page::NewTask)
}

fn sidebar(app: &App) -> El {
    let strip = col().px(8.0).pt(12.0).gap(1.0).children([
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
        .child(strip)
        .children(bots::bots(app));
    let column = if app.rail() {
        column.children(rail::below(app))
    } else {
        column
            .children(list::header(app))
            .children(list::search(app))
            .child(list::list(app))
            .children(app.draw(Place::SidebarFoot))
            .children(list::dev_badge(app))
    };
    if HAS_SWIPE { swipeable(column) } else { column }
}

/// One of the four rows at the top, drawn as an unselected session row is.
fn way_in(app: &App, name: &'static str, glyph: &'static rune::Icon, shortcut: Option<Shortcut>, page: Page) -> El {
    let look = app.look();
    // New Task is a verb rather than a place, so it is never lit.
    let on = app.nav.page == page && matches!(page, Page::Issues | Page::Pulls);
    let ink = if on {
        look.c.foreground
    } else {
        fade(look.c.foreground, 0.8)
    };
    let caps = shortcut.map(|s| keycaps(app, s)).unwrap_or_default();
    let e = list_row(look, format!("way/{name}"), on)
        .label(name)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Go(page), tx));
    // The filled icons sit at 80% beside a label and at full strength alone.
    if app.rail() {
        return e
            .px(12.0)
            .child(icon(glyph, 16.0).color(ink))
            .help(name)
            .help_keys(caps)
            .help_side(Side::Right);
    }
    e.px(6.0)
        .gap(4.0)
        .child(icon(glyph, 16.0).color(ink).dim(0.8))
        .child(text(name).font(type_::medium(type_::UI)).color(ink))
        .child(grow())
        .child(hrow().gap(4.0).children(caps.iter().map(|cap| kbd(look, cap))))
}

/// A focusable list row whose child buttons do not press it.
fn pressable(app: &App, e: El) -> El {
    focus_ring(app.look(), e)
}

/// Writes a session's flags and folds the answer in. `then` runs once they hold.
fn set_flags(app: &mut App, id: &str, flags: Value, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let mut args = json!({ "sessionId": id });
    if let (Some(args), Value::Object(flags)) = (args.as_object_mut(), flags) {
        args.extend(flags);
    }
    write(app, "set_session_flags", args, then);
}

/// A command that answers the session as it now is, or null where nothing was changed.
fn write(app: &mut App, cmd: &'static str, args: Value, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    app.call(cmd, args, move |app, reply, tx| match reply {
        Ok(item) => {
            if item["sessionId"].is_string() {
                app.store.event("session_changed", &item);
                then(app, tx);
            }
        }
        Err(e) => app.act(Action::Notice(ui_base::error_text(&e)), tx),
    });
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
    let cwd = app.store.session(id).map(|s| s.cwd.clone()).unwrap_or_default();
    if settled && row::offline(app, &cwd).is_some() {
        let server = scope::server_of(&cwd);
        let name = app.store.machines.get(server).map_or(server, |m| m.name.as_str());
        let why = format!(
            "{name} isn't connected, so this task can't be settled there. \
             To clear its tasks from here, remove {name} in Settings → Servers."
        );
        return app.act(Action::Notice(why), tx);
    }
    let about = id.to_string();
    set_flags(app, id, json!({ "archived": settled }), move |app, tx| {
        if settled {
            filter::forget(app, &about);
        }
        if !settled {
            // The search that found it would hide everything but it in the live list.
            list::close_search(app);
            let state = app.part_mut::<State>();
            (state.settled, state.drafts_shown) = (false, false);
            watch::follow(app);
            app.act(Action::Open(about), tx);
        } else if current(app) == Some(&about) {
            app.act(Action::Go(Page::NewTask), tx);
        }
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
        app.part_mut::<State>().settled = true;
    }

    /// The drafts view over `list`, its first draft open.
    pub fn drafts(app: &mut App, list: &Value) {
        let state = app.part_mut::<State>();
        state.drafts.land(list);
        state.drafts_shown = true;
        state.open_draft = state.drafts.list.first().map(|d| d.id.clone());
    }

    /// The pointer on a row.
    pub fn reach(app: &mut App, id: &str) {
        app.part_mut::<State>().hovered = Some(id.into());
    }

    /// The jump modifier held.
    pub fn badges(app: &mut App) {
        jump::show(app);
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
    use crate::drafts::Draft;
    use ui_base::store::Machine;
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

    fn land(app: &mut App, drafts: &[(&str, &str)]) {
        let one = |(id, prompt): &(&str, &str)| Draft {
            id: id.to_string(),
            prompt: prompt.to_string(),
            project: "/p".into(),
            created: String::new(),
        };
        app.part_mut::<State>().drafts.list = drafts.iter().map(one).collect();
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
        let away = Machine {
            name: "Box".into(),
            offline: Some("Disconnected".into()),
        };
        app.store.machines.insert("box".into(), away);
        settle(&mut app, "a", true, &mut Tx::default());
        assert!(app.store.sessions.iter().any(|s| s.session_id == "a"));
        assert!(!app.store.sessions[0].archived);
    }

    #[test]
    fn a_draft_emptied_goes_when_it_is_left_and_one_with_words_stays() {
        let mut app = app();
        land(&mut app, &[("empty", "  "), ("kept", "Fix it")]);
        for id in ["empty", "kept"] {
            app.part_mut::<State>().open_draft = Some(id.into());
            drafts::leave(&mut app);
        }
        let left: Vec<&str> = state(&app).drafts.list.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(left, ["kept"]);
    }

    #[test]
    fn a_bots_chat_is_in_neither_the_drafts_nor_the_settled_list() {
        let mut app = app();
        land(&mut app, &[("kept", "Fix it")]);
        let state_of = app.part_mut::<State>();
        (state_of.drafts_shown, state_of.open_draft) = (true, Some("kept".into()));
        Sidebar.act(&Action::OpenBot("b".into()), &mut app, &mut Tx::default());
        assert!(!state(&app).drafts_shown && state(&app).open_draft.is_none());
    }

    #[test]
    fn issues_over_a_draft_keep_it_open() {
        let tx = &mut Tx::default();
        let mut app = app();
        land(&mut app, &[("kept", "Fix it")]);
        app.part_mut::<State>().open_draft = Some("kept".into());
        Sidebar.act(&Action::Go(Page::Issues), &mut app, tx);
        assert!(state(&app).open_draft.is_some());
        Sidebar.act(&Action::Go(Page::NewTask), &mut app, tx);
        assert!(state(&app).open_draft.is_none());
    }
}
