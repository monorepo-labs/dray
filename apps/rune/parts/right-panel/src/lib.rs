//! The panel beside the chat: its frame and tabs, More, the plan and the
//! attachments. Every other tab's body is another part's, drawn at
//! [`Place::Panel`]; what the panel must know of one first, [`Part::panel_tab`] says.

mod attachments;
mod frame;
mod more;
mod moves;
mod older;
mod plan;
mod tabs;
#[cfg(test)]
mod tests;
mod thumbs;
mod titlebar;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rune::{El, KeyEvent, Tx};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::store::Load;
use ui_base::turns::media::Media;
use ui_base::turns::todos::{Todo, current_todos, starts_new_list};
use ui_base::{Action, App, Page, PanelTab, Part, Place, Shortcut, View, kit, pressed};

use attachments::Attachments;
#[doc(hidden)]
pub use attachments::stage_loading;
use moves::{Change, Move, panel_move};
use older::Held;

pub struct RightPanel;

/// What the panel remembers. Everything a session has its own of is by session.
#[derive(Default)]
struct State {
    /// Whether it is open, by [`tabs::open_key`] and by session both, so a group
    /// that dissolves leaves each member as it last stood.
    opens: HashMap<String, bool>,
    /// The tab the reader picked, by row. None is "never picked", which leaves
    /// an open pull request free to lead.
    picks: HashMap<String, PanelTab>,
    /// Panels that leaving Chat shut, to open again on the way back.
    claims: HashSet<String>,
    plans: HashMap<String, String>,
    /// The last task list read of each session, and how far back it was held.
    seen: HashMap<String, (Option<Vec<Todo>>, Option<u64>)>,
    visited: HashSet<PanelTab>,
    /// The view and open key on screen when last settled.
    was: Option<(View, String)>,
    /// A page asked for its panel before the task's own was put away.
    page_asked: bool,
    on_task: bool,
    reads: Option<Reads>,
    todos: Option<Vec<Todo>>,
    attachments: Attachments,
    swipe: kit::Swipe,
}

/// What `todos` and the attachment logs were read from.
#[derive(PartialEq)]
struct Reads {
    session: String,
    logs: Vec<(String, u64, Option<u64>)>,
}

impl Part for RightPanel {
    fn id(&self) -> &'static str {
        "right-panel"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::RightPanel(session) => Some(frame::panel(app, session)),
            Place::PagePanel(page) => frame::page(app, page),
            Place::PanelToggle => titlebar::end(app),
            Place::Overlay => attachments::viewer(app, &app.part::<State>()?.attachments),
            _ => None,
        }
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match action {
            Action::Panel(tab) if app.nav.page != Page::Task => {
                app.part_mut::<State>().page_asked = tab.is_some();
                false
            }
            Action::Panel(Some(tab)) => {
                pick(app, *tab);
                set_open(app, true);
                true
            }
            Action::Panel(None) => {
                drop_claim(app);
                set_open(app, false);
                true
            }
            // Answered false: the Issue tab's own part hears which issue it is.
            Action::ShowIssue { .. } => {
                pick(app, PanelTab::Issue);
                set_open(app, true);
                false
            }
            Action::Viewer(src) => {
                let open = &mut app.part_mut::<State>().attachments.open;
                let mine = open.is_some();
                if mine {
                    open.clone_from(src);
                }
                mine
            }
            Action::Tick => {
                kit::swipe_tick();
                true
            }
            _ => false,
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let is = |s| pressed(app, s, key, tx);
        let on_task = app.nav.page == Page::Task;
        if is(Shortcut::PanelSide) {
            let left = app.prefs.str("ade.panelSide") == Some("left");
            app.prefs.set("ade.panelSide", if left { "right" } else { "left" });
        } else if is(Shortcut::PanelTabPrev) {
            step(app, -1);
        } else if is(Shortcut::PanelTabNext) {
            step(app, 1);
        } else if on_task && is(Shortcut::PanelToggle) {
            toggle(app);
        } else if on_task && app.nav.view != View::Browser && is(Shortcut::PanelRefresh) {
            refresh(app, tx);
        } else {
            return false;
        }
        true
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        let before = app.nav.clone();
        settle(app);
        app.nav != before
    }
}

/// Picks a tab for the row on screen, opening nothing.
fn pick(app: &mut App, tab: PanelTab) {
    let Some(session) = app.nav.session.clone() else { return };
    let row = tabs::row(app, &session).to_string();
    app.part_mut::<State>().picks.insert(row, tab);
}

fn is_open(app: &App) -> bool {
    let (Some(session), Some(state)) = (&app.nav.session, app.part::<State>()) else {
        return false;
    };
    let held = |key: &str| state.opens.get(key).copied();
    held(&tabs::open_key(app, session))
        .or_else(|| held(session))
        .unwrap_or(false)
}

fn set_open(app: &mut App, open: bool) {
    let Some(session) = app.nav.session.clone() else { return };
    let key = tabs::open_key(app, &session);
    let opens = &mut app.part_mut::<State>().opens;
    opens.insert(key, open);
    opens.insert(session, open);
}

/// A panel moved by hand is the reader's, and no view gives it back.
fn drop_claim(app: &mut App) {
    let Some(session) = app.nav.session.clone() else { return };
    let key = tabs::open_key(app, &session);
    app.part_mut::<State>().claims.remove(&key);
}

fn toggle(app: &mut App) {
    drop_claim(app);
    let open = is_open(app);
    set_open(app, !open);
}

/// Moves along the tabs drawn, wrapping. A shut panel opens on its first.
fn step(app: &mut App, by: isize) {
    let Some(session) = app.nav.session.clone().filter(|_| app.nav.page == Page::Task) else {
        return;
    };
    let state = app.part_mut::<State>();
    let state = std::mem::take(state);
    let tabs = tabs::tabs(app, &state, &session);
    let active = tabs::active(app, &state, &session, &tabs);
    *app.part_mut::<State>() = state;
    if !is_open(app) {
        pick(app, tabs[0]);
        return set_open(app, true);
    }
    if tabs.len() > 1 && tabs::bot(app, &session).is_some() {
        kit::swipe_tick();
    }
    let at = tabs.iter().position(|t| *t == active).unwrap_or(0) as isize;
    pick(app, tabs[(at + by).rem_euclid(tabs.len() as isize) as usize]);
}

fn refresh(app: &mut App, tx: &mut Tx) {
    let Some(session) = app.nav.session.clone() else { return };
    let Some(tab) = app.nav.panel else { return };
    if app.panel_tab(tab, &session).is_some_and(|f| f.refreshing.is_some()) {
        app.act(Action::RefreshPanel(tab), tx);
    }
}

/// What React does in effects: the panel answering for changes it did not make.
fn settle(app: &mut App) {
    let page = app.nav.page;
    let state = app.part_mut::<State>();
    // Settings only covers what was there.
    let on_task = page == Page::Task || page == Page::Settings && state.on_task;
    let left = std::mem::replace(&mut state.on_task, on_task) && !on_task;
    let asked = std::mem::take(&mut state.page_asked);
    if !on_task {
        if left {
            state.attachments.reset();
        }
        // The issues and pulls pages open the panel for a row of their own.
        if left && !asked {
            app.nav.panel = None;
        }
    }
    let Some(session) = app.nav.session.clone() else {
        if on_task {
            app.nav.panel = None;
        }
        return;
    };
    let key = tabs::open_key(app, &session);
    let state = app.part_mut::<State>();
    let own = state.opens.get(&session).copied().unwrap_or(false);
    if key.starts_with("group:") {
        state.opens.entry(key.clone()).or_insert(own);
    }
    hold_plan(app, &session);
    read_log(app, &session);
    let read = app.store.chats.get(&session).is_some_and(|c| c.load == Load::Ready);
    if read && new_list(app, &session) {
        pick(app, PanelTab::More);
        set_open(app, true);
    }
    move_with_view(app, key);
    if on_task {
        show(app, &session);
    }
}

/// Keeps the plan an open card is asking about.
fn hold_plan(app: &mut App, session: &str) {
    let asked = app.store.asks_of(session).filter_map(|ask| match &ask.payload {
        P::PermissionRequested { tool_name, input, .. } => plan::plan_asked(tool_name, input),
        _ => None,
    });
    let Some(plan) = asked.last() else { return };
    let held = app.part::<State>().and_then(|s| s.plans.get(session));
    if held.is_some_and(|held| held == plan) {
        return;
    }
    let plan = plan.to_string();
    app.part_mut::<State>().plans.insert(session.into(), plan);
}

/// Reads the task list and the pictures off the log, where it has moved.
fn read_log(app: &mut App, session: &str) {
    let ready = |id: &String| {
        let chat = app.store.chats.get(id).filter(|c| c.load == Load::Ready)?;
        Some((id.clone(), chat.version, chat.older_before))
    };
    let logs: Vec<_> = tabs::logs(app, session).iter().map_while(ready).collect();
    let reads = Reads {
        session: session.into(),
        logs,
    };
    if app.part::<State>().is_some_and(|s| s.reads.as_ref() == Some(&reads)) {
        return;
    }
    let chat = |id: &str| app.store.chats.get(id).map(|c| &c.events);
    let todos = match reads.logs.first() {
        Some((id, ..)) => chat(id).and_then(|events| current_todos(events)),
        None => None,
    };
    let held = |(id, _, older): &(String, u64, Option<u64>)| Held::new(id, chat(id)?, *older).into();
    let held: Vec<Held> = reads.logs.iter().filter_map(held).collect();
    let any = held.iter().any(|l| l.older_before.is_some() || !l.media.is_empty());
    let state = app.part_mut::<State>();
    state.reads = Some(reads);
    state.todos = todos;
    state.attachments.logs = any.then_some(held);
}

/// Whether the agent has started a list the reader was not shown. A session's
/// first reading is no news, and nor is a page of its older turns landing.
fn new_list(app: &mut App, session: &str) -> bool {
    let older = app.store.chats.get(session).and_then(|c| c.older_before);
    let state = app.part_mut::<State>();
    let seen = state.seen.get(session);
    if seen.is_some_and(|(todos, held)| (todos, *held) == (&state.todos, older)) {
        return false;
    }
    let news = match (seen, &state.todos) {
        (Some((before, held)), Some(todos)) if *held == older => starts_new_list(before.as_deref(), todos),
        _ => false,
    };
    let now = (state.todos.clone(), older);
    state.seen.insert(session.into(), now);
    news
}

/// Makes way for a view that wants the width, and comes back off it.
fn move_with_view(app: &mut App, key: String) {
    let view = app.nav.view;
    let enabled = app.prefs.bool("ade.autoHidePanelInBrowser").unwrap_or(true);
    let open = is_open(app);
    let state = app.part_mut::<State>();
    let was = state.was.replace((view, key.clone()));
    let (from, key_moved) = was.map_or((view, true), |(from, was)| (from, was != key));
    let moved = panel_move(Change {
        from,
        to: view,
        key_moved,
        enabled,
        open,
        claimed: state.claims.contains(&key),
    });
    match moved {
        Some(Move::Hide) => state.claims.insert(key),
        Some(Move::Restore) => state.claims.remove(&key),
        None => return,
    };
    set_open(app, moved == Some(Move::Restore));
}

/// Says what is on screen, for the parts whose tab it is, and readies its pictures.
fn show(app: &mut App, session: &str) {
    let state = std::mem::take(app.part_mut::<State>());
    let tabs = tabs::tabs(app, &state, session);
    let active = tabs::active(app, &state, session, &tabs);
    let dots = tabs.len() > 1 && tabs::bot(app, session).is_some();
    *app.part_mut::<State>() = state;

    let shown = is_open(app).then_some(active);
    app.nav.panel = shown;
    app.nav.panel_foot = if dots { frame::FOOT } else { 0.0 };
    let wake = app.handle();
    let state = app.part_mut::<State>();
    state.visited.extend(shown);
    let media = &mut state.attachments;
    if shown != Some(PanelTab::More) {
        return media.thumbs.clear();
    }
    let list = media.list().visible.into_iter();
    let wanted: Vec<_> = list
        .map(|m| (older::src(m).to_string(), matches!(m.media, Media::Video(_))))
        .collect();
    let wake = move || {
        if let Some(handle) = &wake {
            handle.wake();
        }
    };
    media.thumbs.keep(&wanted, Arc::new(wake));
}
