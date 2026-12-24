//! The grids: which there are in this space, which one is up, and what a drop,
//! a close and a focus do to them (`App.tsx`'s half of `groups.ts`).

use std::collections::HashSet;

use rune::Tx;
use ui_base::cloud::{LOCAL, server_of_path};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::place::{is_scratch, split};
use ui_base::store::space;
use ui_base::store::split::{EMPTY_VIEW, GROUPS_KEY, Split, close_pane, drop_label, group_of, open_beside, prune};
use ui_base::{Action, App, Page, View};

use crate::session::Target;

/// Set once any group has been made and never cleared: the sidebar's drag tip
/// retires on it, and a group dissolving does not make the drag un-learned.
pub const LEARNED: &str = "ade.splitLearned";

/// Every group kept, whatever its space.
fn saved(app: &App) -> Vec<Split> {
    let held = app.prefs.get(GROUPS_KEY);
    held.and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

fn save(app: &mut App, groups: &[Split]) {
    learn(app, groups);
    let groups = serde_json::to_value(groups).expect("ids and names");
    app.prefs.set(GROUPS_KEY, groups);
}

fn learn(app: &mut App, groups: &[Split]) {
    if !groups.is_empty() && app.prefs.bool(LEARNED) != Some(true) {
        app.prefs.set(LEARNED, true);
    }
}

/// The groups of the space on screen, less the members no longer in it. One
/// left with fewer than two is no group here. The project filter has no say.
/// Over the settled list there are none, since no live task is in it.
pub fn here(app: &App) -> Vec<Split> {
    // Asked on every redraw, and most readers have none.
    let settled = app.nav.settled && app.store.settled.is_some();
    if settled || app.prefs.get(GROUPS_KEY).is_none() {
        return Vec::new();
    }
    let space = app.space();
    let mut groups = saved(app);
    groups.retain(|g| g.space.as_deref() == space);
    if groups.is_empty() {
        return groups;
    }
    let shown = app
        .store
        .sessions
        .iter()
        .filter(|i| space::shows(&app.store.projects, space, &i.project_path));
    let shown: HashSet<&str> = shown.map(|i| i.session_id.as_str()).collect();
    for group in &mut groups {
        group
            .columns
            .iter_mut()
            .for_each(|c| c.retain(|id| shown.contains(id.as_str())));
        group.columns.retain(|c| !c.is_empty());
    }
    groups.retain(|g| g.members().nth(1).is_some());
    groups
}

/// The group the selected session is in, which selecting a member is what puts up.
pub fn active(app: &App) -> Option<Split> {
    let selected = app.nav.session.as_deref()?;
    let groups = here(app);
    group_of(&groups, selected).cloned()
}

/// The grid is what the main column shows, not a page or another view over it.
pub fn shown(app: &App) -> Option<Split> {
    active(app).filter(|_| on_chat(app))
}

pub(crate) fn on_chat(app: &App) -> bool {
    app.nav.page == Page::Task && app.nav.view == View::Chat
}

/// What letting `dropped` go there would do, or `None` where it would do nothing.
pub fn label(app: &App, on: &Target, dropped: &str) -> Option<&'static str> {
    drop_label(&here(app), &on.session, dropped, on.region)
}

/// Whether a pane of the grid on screen shows it.
fn drawn(app: &App, session: &str) -> bool {
    shown(app).is_some_and(|g| g.holds(session))
}

/// Selects a task. One already `drawn` has not come on screen, so what was held
/// for this visit stays.
fn open(app: &mut App, session: &str, drawn: bool, tx: &mut Tx) {
    let visit = app.nav.visit;
    app.act(Action::Open(session.into()), tx);
    if drawn {
        app.nav.visit = visit;
    }
}

/// Lets `dropped` go on a pane. The one dropped is the one just opened, so it
/// takes the focus; a drop refused opens nothing.
pub fn drop_on(app: &mut App, on: &Target, dropped: &str, tx: &mut Tx) {
    if label(app, on, dropped).is_none() {
        return;
    }
    let was = drawn(app, dropped);
    if on.session != EMPTY_VIEW {
        let space = app.space().map(String::from);
        let next = open_beside(&saved(app), &on.session, dropped, on.region, space.as_deref());
        save(app, &next);
    }
    open(app, dropped, was, tx);
}

/// Takes a pane out of its group. The focused one hands the focus to the next
/// left, read down each column.
pub fn close(app: &mut App, session: &str, tx: &mut Tx) {
    let grid = active(app).filter(|_| app.nav.session.as_deref() == Some(session));
    let next = grid.and_then(|g| g.members().find(|id| *id != session).map(String::from));
    let was = next.as_ref().is_some_and(|next| drawn(app, next));
    save(app, &close_pane(&saved(app), session));
    tx.instant();
    if let Some(next) = next {
        open(app, &next, was, tx);
    }
}

/// Makes a pane the one the composer, the panel and the titlebar serve.
pub fn focus(app: &mut App, session: &str, tx: &mut Tx) {
    let was = drawn(app, session);
    open(app, session, was, tx);
}

/// A deleted or settled member leaves its group. Only this machine's live list
/// says so: before it lands there is nothing to judge by. Answers whether one went.
pub fn tidy(app: &mut App) -> bool {
    if !app.store.lists_read.contains(LOCAL) || app.prefs.get(GROUPS_KEY).is_none() {
        return false;
    }
    let live = app.store.sessions.iter().filter(|i| !i.archived);
    let present: HashSet<&str> = live.map(|i| i.session_id.as_str()).collect();
    let groups = saved(app);
    let next = prune(&groups, &present);
    learn(app, &groups);
    let Some(next) = next else { return false };
    save(app, &next);
    true
}

/// A task's project as a title names it (`projectTitle`).
pub fn project_title(path: &str) -> String {
    if is_scratch(path) {
        return "No project".into();
    }
    let path = split(path).1.trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().unwrap_or(path).into()
}

/// What the composer names as its target in a grid: the focused task's title,
/// with its project in front where the panes span projects, and its machine
/// where that is not this one. `None` outside a grid.
pub fn composer_target(app: &App) -> Option<String> {
    let grid = active(app)?;
    let selected = app.store.session(app.nav.session.as_deref()?)?;
    let other = |i: &SessionIndexItem| i.project_path != selected.project_path;
    let spans = grid.members().filter_map(|id| app.store.session(id)).any(other);
    // A bot's chat is titled with the bot's name, so naming its project says it twice.
    let named = match app.store.bot_at(&selected.cwd) {
        _ if !spans => selected.title.clone(),
        Some(bot) => bot.name.clone(),
        None => format!("{} / {}", project_title(&selected.project_path), selected.title),
    };
    let server = server_of_path(&selected.project_path);
    Some(match server {
        LOCAL => named,
        _ => format!("{named} · {}", app.cloud.server_name(server)),
    })
}
