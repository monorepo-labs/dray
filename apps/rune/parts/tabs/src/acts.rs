//! What the strip's tabs, keys and menus do.

use std::time::{Duration, Instant};

use rune::{Drag as Gesture, Phase, Tx};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::kit::At;
use ui_base::store::Read;
use ui_base::{Action, App, PanelTab, TabAct, TerminalPlace, Turn, Value, View, json, new_id};

use crate::drag::{DEAD_ZONE, Drag};
use crate::order::{Kept, Key, move_key, moved_to};
use crate::panel::{Moving, PanelMove, panel_move};
use crate::rename;
use crate::row::{Item, Row, Rows, RunTab, bot_tasks, hidden_parent, items, kept, own_view, row, rows};
use crate::tab::ease;
use crate::tasks::{
    Pick, PickKind, TaskTab, close_pick, close_picks_on, close_task_tab, new_pick_target, open_task_tab,
};

/// The second click of a rename lands within this of the first.
const DOUBLE: Duration = Duration::from_millis(400);
/// How long the pointer rests on a tab before its transcript is read ahead of the click.
const REST: Duration = Duration::from_millis(100);

/// The row's Browser, Diff, Files… put on screen, stepping out of a lit task.
fn show(app: &mut App, row: &Row, view: View, tx: &mut Tx) {
    app.set_view(&row.id, view);
    if app.nav.session.as_deref() != Some(&row.id) {
        app.act(Action::Open(row.id.clone()), tx);
    }
}

fn show_pick(app: &mut App, row: &Row, id: &str, tx: &mut Tx) {
    let Some(bot) = row.bot() else { return };
    app.part_mut::<Rows>().pick_lit.insert(bot.into(), id.into());
    show(app, row, View::Pick, tx);
}

fn show_run(app: &mut App, row: &Row, run: &str, tx: &mut Tx) {
    app.runs.insert(row.id.clone(), run.into());
    show(app, row, View::Run, tx);
}

/// Steps into a task's tab: its chat on screen, the bot's row kept above it.
fn show_task(app: &mut App, bot: &str, id: &str, tx: &mut Tx) {
    app.part_mut::<Rows>().via = Some(bot.into());
    app.set_view(id, View::Chat);
    app.act(Action::Open(id.into()), tx);
}

fn pick_store(app: &App, row: &Row, id: &str) -> Option<String> {
    Some(rows(app).pick(row.bot()?, id)?.store())
}

/// Puts a tab on screen.
pub fn pick(app: &mut App, row: &Row, item: &Item, tx: &mut Tx) {
    // The tabs beside it, and what they hold, make room on the one curve.
    tx.motion_curve(ease());
    let key = item.key.as_str();
    if let Some(id) = key.strip_prefix("task:") {
        if let Some(bot) = row.bot() {
            show_task(app, bot, id, tx);
        }
    } else if let Some(id) = key.strip_prefix("pick:") {
        show_pick(app, row, id, tx);
    } else if let Some((id, path)) = key.strip_prefix("pickfile:").and_then(|k| k.split_once(':')) {
        show_pick(app, row, id, tx);
        if let Some(store) = pick_store(app, row, id) {
            app.tab(&store, TabAct::Pick(&format!("file:{path}")), tx);
        }
    } else if let Some(run) = key.strip_prefix("subagent:") {
        show_run(app, row, run, tx);
    } else if let Some(view) = item.view {
        show(app, row, view, tx);
        app.tab(&row.id, TabAct::Pick(key), tx);
    } else {
        let view = match key {
            "changes" => View::Changes,
            "files" => View::Files,
            _ => View::Chat,
        };
        show(app, row, view, tx);
    }
}

/// A tab in the row on screen, by its key.
fn find(app: &App, key: &str) -> Option<(Row, Vec<Item>, usize)> {
    let row = row(app)?;
    let items = items(app, &row);
    let at = items.iter().position(|i| i.key == key)?;
    Some((row, items, at))
}

/// A click on a tab, or Enter. Only presses on a tab already lit count towards
/// a rename, so a double-click that picks a tab does not also start one.
pub fn press(app: &mut App, key: &str, tx: &mut Tx) {
    let Some((row, items, at)) = find(app, key) else { return };
    let item = &items[at];
    pick(app, &row, item, tx);
    let now = item.active.then(Instant::now);
    let last = std::mem::replace(&mut app.part_mut::<Rows>().clicked, now);
    if item.renames && now.zip(last).is_some_and(|(now, last)| now - last < DOUBLE) {
        rename::start(app, &row.id, tx);
    }
}

/// Enter or Space on a tab, which counts towards no double-click.
pub fn press_key(app: &mut App, key: &str, tx: &mut Tx) {
    if let Some((row, items, at)) = find(app, key) {
        pick(app, &row, &items[at], tx);
    }
}

/// Picks the tab `at` names among those drawn, by a key rather than the pointer.
pub fn press_at(app: &mut App, at: impl FnOnce(&[Item]) -> Option<usize>, tx: &mut Tx) {
    let Some(row) = row(app) else { return };
    let items = items(app, &row);
    if let Some(item) = at(&items).and_then(|i| items.get(i)) {
        pick(app, &row, item, tx);
    }
}

/// Closing the tab on screen moves to the one beside it in the row, as a
/// browser does, rather than to whatever its own kind would pick. The last
/// file is the exception: Files takes its slot, so the reader stays there.
pub fn close(app: &mut App, key: &str, tx: &mut Tx) {
    let Some((row, items, at)) = find(app, key) else { return };
    let item = &items[at];
    if item.locked || !item.closes {
        return;
    }
    if item.active && !item.keeps_view {
        let left = at.checked_sub(1).and_then(|i| items.get(i));
        if let Some(near) = left.or_else(|| items.get(at + 1)) {
            pick(app, &row, near, tx);
        }
    }
    let own = kept(app, &row, key);
    let Some(theirs) = take(app, &row, item, tx) else {
        return;
    };
    let kept = if own == Kept::Nothing { theirs } else { own };
    app.part_mut::<Rows>().closed.push(&row.id, key, kept, Some(at));
}

/// Takes a tab out of the row, and answers what whoever kept it needs to put it
/// back, or `None` where they held on to it: a file with unsaved work.
fn take(app: &mut App, row: &Row, item: &Item, tx: &mut Tx) -> Option<Kept> {
    let theirs = |answer: Option<Value>| match answer {
        Some(Value::Bool(false)) => None,
        answer => Some(answer.map_or(Kept::Nothing, Kept::Theirs)),
    };
    let key = item.key.as_str();
    let bot = row.bot().map(String::from);
    if let Some((id, path)) = key.strip_prefix("pickfile:").and_then(|k| k.split_once(':')) {
        let store = pick_store(app, row, id)?;
        return theirs(app.tab(&store, TabAct::Close(&format!("file:{path}")), tx));
    }
    if item.view.is_some() {
        return theirs(app.tab(&row.id, TabAct::Close(key), tx));
    }
    let rows = app.part_mut::<Rows>();
    if let Some(id) = key.strip_prefix("task:") {
        close_task_tab(&mut rows.tasks, id);
    } else if let Some((id, bot)) = key.strip_prefix("pick:").zip(bot) {
        close_pick(&mut rows.picks, &bot, id);
    } else if let Some(run) = key.strip_prefix("subagent:") {
        if let Some(runs) = rows.runs.get_mut(&row.id) {
            runs.retain(|r| r.run != run);
        }
    } else {
        rows.remember(&row.id, |m| match key {
            "changes" => m.changes = false,
            _ => m.files = false,
        });
    }
    Some(Kept::Nothing)
}

/// Closes the lit tab the way its cross does. False where it cannot be closed.
pub fn close_lit(app: &mut App, tx: &mut Tx) -> bool {
    let Some(row) = row(app) else { return false };
    let lit = items(app, &row).into_iter().find(|i| i.active && i.closes && !i.locked);
    let Some(item) = lit else { return false };
    close(app, &item.key, tx);
    true
}

/// Puts the last tab closed back in its slot and leaves the reader where they are.
pub fn reopen(app: &mut App, tx: &mut Tx) {
    let Some(row) = row(app) else { return };
    let Some(closed) = app.part_mut::<Rows>().closed.pop(&row.id) else {
        return;
    };
    let mut key = closed.key;
    match closed.kept {
        Kept::Pick { kind, target } => {
            let Some(bot) = row.bot() else { return };
            key = format!("pick:{}", add_pick(app, bot, kind, &target));
        }
        // Only into the pick still on that target, or it lands in a store nothing draws.
        Kept::File { store, path } => {
            let picks = row.bot().and_then(|b| rows(app).picks.get(b));
            if !picks.into_iter().flatten().any(|p| p.store() == store) {
                return;
            }
            app.tab(&store, TabAct::Reopen(&format!("file:{path}"), &Value::Null), tx);
        }
        Kept::Run { title } => {
            let run = key.trim_start_matches("subagent:").to_string();
            let read = app.transcript(&row.id).is_some_and(|t| t.runs().any(|r| r.id == run));
            if row.lit_task().is_some() || !read {
                return;
            }
            // Lit among the subagents, though the reader stays on the view they are on.
            app.runs.insert(row.id.clone(), run.clone());
            add_run(app, &row.id, run, title);
        }
        Kept::Theirs(kept) => {
            let new = app.tab(&row.id, TabAct::Reopen(&key, &kept), tx);
            if let Some(new) = new.as_ref().and_then(Value::as_str) {
                key = new.into();
            }
        }
        Kept::Nothing => {
            if let Some((id, bot)) = key.strip_prefix("task:").zip(row.bot()) {
                let title = app.store.session(id).map_or_else(|| "Task".into(), |i| i.title.clone());
                let tab = TaskTab {
                    session: id.into(),
                    title,
                };
                open_task_tab(&mut app.part_mut::<Rows>().tasks, bot, tab);
            } else {
                rows(app).remember(&row.id, |m| match key.as_str() {
                    "changes" => m.changes = true,
                    "files" => m.files = true,
                    _ => {}
                });
            }
        }
    }
    if let Some(at) = closed.at {
        rows(app).remember(&row.id, |m| m.order = move_key(&m.order, &key, at));
    }
}

fn add_run(app: &mut App, session: &str, run: String, title: String) {
    let runs = app.part_mut::<Rows>().runs.entry(session.into()).or_default();
    if !runs.iter().any(|r| r.run == run) {
        runs.push(RunTab { run, title });
    }
}

/// A new Diff or Files tab in a bot's row, unlit. Answers its id.
fn add_pick(app: &mut App, bot: &str, kind: PickKind, target: &str) -> String {
    let id = new_id();
    let pick = Pick {
        id: id.clone(),
        kind,
        target: target.into(),
    };
    app.part_mut::<Rows>().picks.entry(bot.into()).or_default().push(pick);
    id
}

/// Diff and Files in +'s menu. A bot's row takes a new pick each time; any other gains
/// the tab it lacks. Answers the key of a tab it added.
pub fn add_view(app: &mut App, kind: PickKind, tx: &mut Tx) -> Option<Key> {
    let row = row(app)?;
    if let Some(bot) = row.bot() {
        let tasks = bot_tasks(app, bot);
        let tasks: Vec<_> = tasks
            .iter()
            .map(|t| (t.session_id.as_str(), t.modified.as_str()))
            .collect();
        let target = new_pick_target(kind, bot, &tasks)?.to_string();
        let id = add_pick(app, bot, kind, &target);
        show_pick(app, &row, &id, tx);
        return Some(format!("pick:{id}"));
    }
    let open = kind == PickKind::Files && app.tabs(View::Files, &row.id).is_some_and(|t| !t.is_empty());
    let added = rows(app).remember(&row.id, |m| {
        let on = match kind {
            PickKind::Changes => &mut m.changes,
            PickKind::Files => &mut m.files,
        };
        !open && !std::mem::replace(on, true)
    });
    show(app, &row, kind.view(), tx);
    let key = if kind == PickKind::Changes { "changes" } else { "files" };
    added.then(|| key.into())
}

/// A new browser tab awaiting its address: Browser in +'s menu, and its chord from anywhere.
pub fn new_page(app: &mut App, tx: &mut Tx) {
    let Some(row) = row(app) else { return };
    show(app, &row, View::Browser, tx);
    app.tab(&row.id, TabAct::NewPage, tx);
}

/// Every pick is a new shell. Answers its key.
pub fn new_terminal(app: &mut App, place: &TerminalPlace, tx: &mut Tx) -> Option<Key> {
    let row = row(app)?;
    let (server, home, task) = match place {
        TerminalPlace::Own { server } => (server, false, None),
        TerminalPlace::Task { server, session, .. } => (server, false, Some(session.as_str())),
        TerminalPlace::Machine { server } => (server, true, None),
    };
    show(app, &row, View::Terminal, tx);
    let key = app.tab(&row.id, TabAct::NewTerminal { server, home, task }, tx)?;
    key.as_str().map(String::from)
}

/// The new-tab page's cards: the blank on screen becomes the view in its own
/// slot. A view the row already holds is lit instead of doubled, and the blank
/// simply goes.
pub fn turn(app: &mut App, turn: &Turn, tx: &mut Tx) {
    let Some(row) = row(app) else { return };
    let blank = items(app, &row)
        .into_iter()
        .find(|i| i.active && i.key.starts_with("blank:"));
    let Some(blank) = blank else { return };
    let key = match turn {
        Turn::Terminal(place) => new_terminal(app, place, tx),
        Turn::Diff | Turn::Files => {
            let kind = if *turn == Turn::Diff {
                PickKind::Changes
            } else {
                PickKind::Files
            };
            let key = add_view(app, kind, tx);
            // A bot with no task has nothing to diff, so the page stays.
            if key.is_none() && row.bot().is_some() {
                return;
            }
            key
        }
    };
    app.tab(&row.id, TabAct::Close(&blank.key), tx);
    if let Some(key) = key {
        rows(app).remember(&row.id, |m| {
            m.order.retain(|k| *k != key);
            m.order
                .iter_mut()
                .filter(|k| **k == blank.key)
                .for_each(|k| *k = key.clone());
        });
    }
}

/// The right-click menu's id: `tabs/menu/<key>`.
pub const TAB_MENU: &str = "tabs/menu/";

pub fn open_tab_menu(app: &mut App, key: &str, (x, y): (f32, f32)) {
    if find(app, key).is_some_and(|(_, items, at)| items[at].duplicates) {
        app.open_menu(format!("{TAB_MENU}{key}"), At::Point(x, y));
    }
}

pub fn duplicate(app: &mut App, key: &str, tx: &mut Tx) {
    let Some(row) = row(app) else { return };
    show(app, &row, View::Browser, tx);
    app.tab(&row.id, TabAct::Duplicate(key), tx);
}

/// A tab dragged along the row. The move is written once, on release.
pub fn drag(app: &mut App, key: &str, d: &mut Gesture, tx: &mut Tx) {
    match d.phase {
        Phase::Down => {
            let Some((_, items, at)) = find(app, key) else { return };
            let keys: Vec<Key> = items.into_iter().map(|i| i.key).collect();
            let rows = app.part_mut::<Rows>();
            let spans: Option<Vec<_>> = keys.iter().map(|k| rows.spans.get(k).copied()).collect();
            rows.drag = spans.map(|spans| Drag::new(keys, spans, at));
        }
        Phase::Move => {
            let Some(drag) = &mut app.part_mut::<Rows>().drag else {
                return;
            };
            let to = drag.to;
            drag.follow(d.dx);
            // The held tab keeps to the pointer; the ones it passes glide.
            if drag.to != to {
                tx.animated();
            }
        }
        Phase::Up => {
            let Some(drag) = app.part_mut::<Rows>().drag.take() else {
                return;
            };
            let Some(row) = row(app) else { return };
            let drawn: Vec<Key> = items(app, &row).into_iter().map(|i| i.key).collect();
            tx.instant();
            // A row that changed under the drag no longer matches its indexes.
            let moved = drag.moved && drag.to != drag.from && drawn == drag.keys;
            if moved && !d.cancelled() {
                rows(app).remember(&row.id, |m| m.order = moved_to(&m.order, &drawn, key, drag.to));
            }
            // A browser clicks wherever the press and the release share an
            // element, so a drop on the tab itself picks it. Under 4pt the
            // press is still one, and picks it on its own.
            let over = (0.0..d.w).contains(&d.x) && (0.0..d.h).contains(&d.y);
            if over && !d.cancelled() && d.dx.hypot(d.dy) > DEAD_ZONE {
                press(app, key, tx);
            }
        }
    }
}

/// Reads a task's transcript once the pointer has rested on its tab.
pub fn hover(app: &mut App, key: &str, on: bool, tx: &mut Tx) {
    let hovered = &mut app.part_mut::<Rows>().hovered;
    if !on {
        if hovered.as_deref() == Some(key) {
            *hovered = None;
        }
        return tx.live_only();
    }
    *hovered = Some(key.into());
    let ahead = find(app, key).and_then(|(_, items, at)| items[at].prefetch.clone());
    let Some((session, handle)) = ahead.zip(app.handle()) else {
        return;
    };
    let key = key.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(REST);
        handle.update(move |app, _| {
            if rows(app).hovered.as_deref() == Some(&key) && !app.store.chats.contains_key(&session) {
                app.store.open(&session);
                app.read(Read::Transcript(session));
            }
        });
    });
}

/// A task clicked in a bot's chat or its Tasks tab, or a subtask of the one
/// lit, opens as a tab in the bot's row. ⌘-click, or a session that is no task
/// of this bot, goes to it alone.
pub fn open_task(app: &mut App, id: &str, alone: bool, tx: &mut Tx) {
    let row = row(app);
    let Some(bot) = row.as_ref().and_then(Row::bot).filter(|_| !alone) else {
        return open_alone(app, id, tx);
    };
    let bot = bot.to_string();
    let lit = row.is_some_and(|r| r.lit_task().is_some());
    let known = bot_tasks(app, &bot).into_iter().find(|t| t.session_id == id);
    let listed = || app.store.sessions.iter().find(|i| lit && i.session_id == id);
    if let Some(title) = known.or_else(listed).map(|t| t.title.clone()) {
        return open_beside(app, &bot, id, title, tx);
    }
    // From a lit task only what the lists hold opens beside it.
    if lit {
        return open_alone(app, id, tx);
    }
    // A settled task is in no list, so it is asked for and its parents walked
    // up to the bot's folder. Its chat still names it, so it opens as a tab again.
    let id = id.to_string();
    look_up(app, id.clone(), tx, move |app, found, tx| match found {
        Some(task) => climb(app, bot, task.clone(), task, 0, tx),
        None => open_alone(app, &id, tx),
    });
}

fn open_alone(app: &mut App, id: &str, tx: &mut Tx) {
    app.part_mut::<Rows>().via = None;
    app.act(Action::Open(id.into()), tx);
}

fn open_beside(app: &mut App, bot: &str, id: &str, title: String, tx: &mut Tx) {
    let tab = TaskTab {
        session: id.into(),
        title,
    };
    open_task_tab(&mut app.part_mut::<Rows>().tasks, bot, tab);
    show_task(app, bot, id, tx);
}

type Found = Box<dyn FnOnce(&mut App, Option<SessionIndexItem>, &mut Tx) + Send>;

/// A session's entry, asked of the server where the lists here lack it.
fn look_up(
    app: &mut App,
    id: String,
    tx: &mut Tx,
    then: impl FnOnce(&mut App, Option<SessionIndexItem>, &mut Tx) + Send + 'static,
) {
    if let Some(item) = app.store.session(&id).cloned() {
        return then(app, Some(item), tx);
    }
    app.call(
        "session_index_item",
        json!({ "sessionId": id }),
        move |app, reply, tx| {
            let item = reply.ok().and_then(|v| serde_json::from_value(v).ok());
            then(app, item, tx);
        },
    );
}

/// Up from `at` to a session in `bot`'s folder: any of its chat's, since a task
/// started before an agent switch names the old one.
fn climb(app: &mut App, bot: String, task: SessionIndexItem, at: SessionIndexItem, hops: usize, tx: &mut Tx) {
    let Some(parent) = at.parent_session_id.filter(|_| hops < 8) else {
        return open_alone(app, &task.session_id, tx);
    };
    let adopted = at.adopted_by;
    let on: Found = Box::new(move |app, parent, tx| match parent {
        Some(p) if app.store.bot_at(&p.cwd).is_some_and(|b| b.id == bot) => {
            open_beside(app, &bot, &task.session_id, task.title, tx)
        }
        Some(p) => climb(app, bot, task, p, hops + 1, tx),
        None => open_alone(app, &task.session_id, tx),
    });
    // A deleted parent is bridged by the session that adopted the task.
    look_up(app, parent, tx, move |app, found, tx| match (found, adopted) {
        (None, Some(adopted)) => look_up(app, adopted, tx, on),
        (found, _) => on(app, found, tx),
    });
}

/// A subagent's conversation, as a tab in its own session's row. A task lit in
/// a bot's row, or a pane, opens it in the panel instead: that row is not its own.
pub fn open_run(app: &mut App, session: &str, run: &str, title: &str, tx: &mut Tx) {
    let Some(row) = row(app).filter(|r| r.id == session) else {
        return app.act(Action::Panel(Some(PanelTab::More)), tx);
    };
    add_run(app, session, run.into(), title.into());
    show_run(app, &row, run, tx);
}

/// Settling leaves a task's work to review but nothing to open, so its tab and
/// its Files picks close; deleting its worktree leaves no diff either.
pub fn session_changed(app: &mut App, payload: &Value) {
    let Some(id) = payload["sessionId"].as_str() else {
        return;
    };
    let rows = app.part_mut::<Rows>();
    if payload["archived"] == true {
        close_task_tab(&mut rows.tasks, id);
    }
    if payload["worktreeRemoved"] == true {
        rows.seen.remove(id);
        close_picks_on(&mut rows.picks, id, None);
    } else if payload["archived"] == true {
        close_picks_on(&mut rows.picks, id, Some(PickKind::Files));
    }
}

pub fn session_deleted(app: &mut App, payload: &Value) {
    let Some(id) = payload["sessionId"].as_str() else {
        return;
    };
    let rows = app.part_mut::<Rows>();
    close_task_tab(&mut rows.tasks, id);
    close_picks_on(&mut rows.picks, id, None);
    rows.forget(id);
}

/// What React does in effects once a change is on screen: the panel's coming
/// and going with the view, a view left with nothing lit, a field whose tab
/// went. Doing it again with nothing moved does nothing.
pub fn settle(app: &mut App, tx: &mut Tx) {
    let Some(row) = row(app) else {
        app.part_mut::<Rows>().rename = None;
        return;
    };
    // A pick or run closed while it was on screen leaves its session on Chat.
    if let Some(view) = own_view(app, &row).filter(|v| *v != app.nav.view) {
        app.nav.view = view;
    }
    // One panel for the whole of a bot's row, whichever tab is lit.
    move_panel(app, &row.id);
    let items = items(app, &row);
    if !items.iter().any(|i| i.active && i.renames) || rows(app).rename.as_ref().is_some_and(|r| r.row != row.id) {
        app.part_mut::<Rows>().rename = None;
    }
    keep_seen(app, &row);
    // The browser with nothing lit for it, its tab shut by the agent or by ⌘W,
    // moves to the tab that sat beside it.
    let loaded = own_view(app, &row) == Some(View::Browser) && app.tabs(View::Browser, &row.id).is_some();
    if loaded && !items.iter().any(|i| i.active) {
        let (keys, at) = rows(app).remember(&row.id, |m| m.lit.clone());
        let near = keys[..at.min(keys.len())].iter().rev().chain(keys.iter().skip(at + 1));
        let heir = near.filter_map(|k| items.iter().find(|i| i.key == *k)).next();
        if let Some(heir) = heir.or(items.first()) {
            pick(app, &row, heir, tx);
        }
    }
}

/// Leaving a session's chat for a view that wants the width shuts its panel,
/// and coming back gives it back.
fn move_panel(app: &mut App, row: &str) {
    let now = (row.to_string(), app.nav.view);
    let enabled = app.prefs.bool("ade.autoHidePanelInBrowser").unwrap_or(true);
    let panel = app.nav.panel;
    let rows = app.part_mut::<Rows>();
    let was = rows.settled.replace(now.clone()).unwrap_or(now);
    let moved = panel_move(Moving {
        from: was.1,
        to: app.nav.view,
        row_moved: was.0 != row,
        enabled,
        open: panel.is_some(),
        claimed: app.part::<Rows>().is_some_and(|r| r.claims.contains_key(row)),
    });
    let rows = app.part_mut::<Rows>();
    match moved.zip(panel).or(moved.map(|m| (m, PanelTab::default()))) {
        Some((PanelMove::Hide, tab)) => {
            rows.claims.insert(row.into(), tab);
            app.nav.panel = None;
        }
        Some((PanelMove::Restore, _)) => {
            let tab = rows.claims.remove(row);
            app.nav.panel = panel.or(tab);
        }
        None => {}
    }
}

/// Holds on to the entries a pick's title and a breadcrumb read, which leave
/// the list when their session settles.
fn keep_seen(app: &mut App, row: &Row) {
    let picks = row.bot().and_then(|b| rows(app).picks.get(b)).into_iter().flatten();
    let mut wanted: Vec<String> = picks
        .map(|p| p.target.clone())
        .filter(|t| Some(t.as_str()) != row.bot())
        .collect();
    wanted.extend(hidden_parent(app, row));
    for id in wanted {
        let live = app.store.sessions.iter().find(|i| i.session_id == id).cloned();
        let rows = app.part_mut::<Rows>();
        if let Some(item) = live {
            rows.asked.remove(&id);
            rows.seen.insert(id, item);
        } else if rows.asked.insert(id.clone()) {
            // Settling can delete the worktree after it leaves the list, so ask again then.
            app.call(
                "session_index_item",
                json!({ "sessionId": id }),
                move |app, reply, _| {
                    if let Some(item) = reply.ok().and_then(|v| serde_json::from_value(v).ok()) {
                        app.part_mut::<Rows>().seen.insert(id, item);
                    }
                },
            );
        }
    }
}
