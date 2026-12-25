//! What the strip's tabs, keys and menus do.

use std::time::{Duration, Instant};

use rune::Tx;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::kit::At;
use ui_base::store::bots::owner;
use ui_base::{Action, App, NewTaskBrowser, TabAct, TerminalPlace, Turn, Value, View, json, new_id};

use crate::files::FILE;
use crate::marks::Mark;
use crate::new_task;
use crate::order::{Kept, Key, move_key, moved_to};
use crate::rename;
use crate::row::{
    Item, Leave, Row, Rows, Staying, Watched, all_items, bot_tasks, browser_of, hidden_parent, items, keeper, own_view,
    row, row_of, rows,
};
use crate::tab::ease;
use crate::tasks::{
    Pick, PickKind, TaskTab, close_pick, close_picks_on, close_task_tab, new_pick_target, open_task_tab,
};
use crate::terminals;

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
    app.runs.light(&row.id, run);
    show(app, row, View::Run, tx);
}

/// Steps into a task's tab: its chat on screen, the bot's row kept above it.
fn show_task(app: &mut App, bot: &str, id: &str, tx: &mut Tx) {
    app.part_mut::<Rows>().via = Some(bot.into());
    app.set_view(id, View::Chat);
    app.act(Action::Open(id.into()), tx);
}

/// The key of a pick's view and files.
fn pick_key(app: &App, row: &Row, id: &str) -> Option<String> {
    let of = row.strip.as_ref()?;
    Some(rows(app).pick(&of.bot, id)?.key(of))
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
        if let Some(files) = pick_key(app, row, id) {
            app.tab(&files, TabAct::Pick(&format!("{FILE}{path}")), tx);
        }
    } else if let Some(run) = key.strip_prefix("subagent:") {
        show_run(app, row, run, tx);
    } else if let Some(view) = item.view {
        show(app, row, view, tx);
        let keeper = keeper(app, row, view).to_string();
        app.tab(&keeper, TabAct::Pick(key), tx);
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
    if asks(app, browser_of(app, &row.id), key) {
        return pick(app, &row, item, tx);
    }
    app.part_mut::<Rows>().leaving = None;
    if item.active && !item.keeps_view {
        let left = at.checked_sub(1).and_then(|i| items.get(i));
        if let Some(near) = left.or_else(|| items.get(at + 1)) {
            pick(app, &row, near, tx);
        }
    }
    if let Some(kept) = take(app, &row, item, tx) {
        app.part_mut::<Rows>().closed.push(&row.id, key, kept);
    }
    app.part_mut::<Rows>().closed.slot(&row.id, key, at);
}

fn page_id(key: &str) -> Option<i64> {
    key.strip_prefix("page:")?.parse().ok()
}

/// Whether a page waits on the reader to say if it may close. Closed again, it
/// is shown instead.
pub fn asks(app: &App, browser: &str, key: &str) -> bool {
    page_id(key).is_some_and(|id| rows(app).asking.contains(&(browser.into(), id)))
}

/// A member closed from its group's tab closes the tab itself. The lead hands
/// the main view to the next member first, as closing a lit tab hands it to its
/// neighbour. False where it cannot be closed.
pub fn close_member(app: &mut App, key: &str, tx: &mut Tx) -> bool {
    let Some(row) = row(app) else { return false };
    let all = all_items(app, &row);
    let groups = ui_splits::of(app).map(|s| s.panes.groups(&row.id).to_vec());
    let Some(group) = groups.into_iter().flatten().find(|g| g.keys.iter().any(|k| k == key)) else {
        return false;
    };
    let own = all.iter().find(|i| i.key == key);
    if own.is_some_and(|i| i.locked || !i.closes) || (own.is_none() && !key.starts_with("pick:")) {
        return false;
    }
    let lead = all.iter().find(|i| i.key == group.lead);
    if asks(app, browser_of(app, &row.id), key) {
        lead.into_iter().for_each(|lead| pick(app, &row, lead, tx));
        return true;
    }
    let lit = lead.is_some_and(|i| i.active);
    let next = group.keys.iter().find(|k| *k != key);
    let leave = Leave {
        row: row.id.clone(),
        key: key.into(),
        next: next.filter(|_| lit && key == group.lead).cloned(),
    };
    // A file or a page with unsaved edits asks first, and stays in the split until told.
    let page = key.starts_with("page:");
    let holds = page || key.starts_with(FILE);
    app.part_mut::<Rows>().leaving = holds.then(|| leave.clone());
    if !holds {
        leave_split(app, leave, tx);
    }
    let stand_in = Item::new(key, Mark::Folder, "", false);
    if let Some(kept) = take(app, &row, own.unwrap_or(&stand_in), tx) {
        app.part_mut::<Rows>().closed.push(&row.id, key, kept);
    }
    if page && !all_items(app, &row).iter().any(|i| i.key == key) {
        page_gone(app, tx);
    }
    true
}

/// The page [`Rows::leaving`] names has closed.
fn page_gone(app: &mut App, tx: &mut Tx) {
    if let Some(leave) = app.part_mut::<Rows>().leaving.take().filter(|l| still_split(app, l)) {
        leave_split(app, leave, tx);
    }
}

fn still_split(app: &App, leave: &Leave) -> bool {
    let of = |keys: &[String]| {
        [Some(&leave.key), leave.next.as_ref()]
            .into_iter()
            .flatten()
            .all(|k| keys.contains(k))
    };
    ui_splits::of(app).is_some_and(|s| s.panes.groups(&leave.row).iter().any(|g| of(&g.keys)))
}

/// Takes a closed member out of its split. The lead's place goes to the next.
fn leave_split(app: &mut App, leave: Leave, tx: &mut Tx) {
    app.part_mut::<ui_splits::Splits>().panes.remove(&leave.row, &leave.key);
    let Some((row, next)) = row(app).filter(|r| r.id == leave.row).zip(leave.next) else {
        return;
    };
    let all = all_items(app, &row);
    match (all.iter().find(|i| i.key == next), next.strip_prefix("pick:")) {
        (Some(next), _) => pick(app, &row, next, tx),
        (None, Some(id)) => show_pick(app, &row, id, tx),
        _ => {}
    }
}

/// The view a tab dragged out joins, where it can be dragged out at all.
fn split_lead(app: &App, key: &str) -> Option<(Row, Vec<Item>, String)> {
    let (row, items, at) = find(app, key)?;
    let drawn: Vec<_> = items.iter().map(|i| (i.key.as_str(), i.active)).collect();
    let whole = ui_splits::row::splittable(key, items[at].group.is_some());
    let lead = ui_splits::row::lead_for(&drawn, key).filter(|_| whole)?.to_string();
    Some((row, items, lead))
}

/// A tab held off the row, or back on it. Answers whether letting go would split it out.
pub fn held_over(app: &mut App, key: &str, at: Option<[f32; 2]>) -> bool {
    let Some((row, ..)) = find(app, key) else {
        // Closed in hand, by whoever else can: its hint must not outlive it.
        app.part_mut::<ui_splits::Splits>().panes.hint = None;
        return false;
    };
    let lead = split_lead(app, key).map(|l| l.2);
    ui_splits::row::over(app, &row.id, lead.as_deref(), key, at)
}

/// A tab let go over the main view: a card beside the lit one's.
pub fn split_out(app: &mut App, key: &str, tx: &mut Tx) {
    let Some((row, items, lead)) = split_lead(app, key) else {
        return;
    };
    let active = items.iter().any(|i| i.key == key && i.active);
    // As it was before the lead, which may be another page, is brought forward.
    let keeper = browser_of(app, &row.id).to_string();
    let pages = app.tabs(View::Browser, &keeper).unwrap_or_default();
    if let Some(lead) = items.iter().find(|i| i.key == lead).filter(|_| active) {
        pick(app, &row, lead, tx);
    }
    if key.starts_with("page:") {
        // The browser shows another of its pages, or its own would be up twice.
        let split = |k: &str| ui_splits::of(app).is_some_and(|s| s.panes.is_split(&row.id, k));
        let heir = pages
            .iter()
            .find(|p| p.key != key && p.key.starts_with("page:") && !split(&p.key));
        let heir = heir
            .filter(|_| pages.iter().any(|p| p.key == key && p.active))
            .map(|p| p.key.clone());
        if let Some(heir) = heir {
            app.tab(&keeper, TabAct::Pick(&heir), tx);
        }
    }
    ui_splits::row::split_out(app, &row.id, &lead, key);
}

/// Takes a tab out of the row, and answers what puts it back. `None` for a file
/// or a terminal, which [`gone`] hears of once it has closed: unsaved edits can
/// hold a file.
fn take(app: &mut App, row: &Row, item: &Item, tx: &mut Tx) -> Option<Kept> {
    let key = item.key.as_str();
    if let Some((id, path)) = key.strip_prefix("pickfile:").and_then(|k| k.split_once(':')) {
        let files = pick_key(app, row, id)?;
        app.tab(&files, TabAct::Close(&format!("{FILE}{path}")), tx);
        return None;
    }
    if let Some(view) = item.view {
        let keeper = keeper(app, row, view).to_string();
        let page = app.tab(&keeper, TabAct::Close(key), tx);
        return (view == View::Browser).then(|| page.map_or(Kept::Nothing, Kept::Page));
    }
    if let Some(run) = key.strip_prefix("subagent:") {
        app.close_run(&row.id, run);
        return Some(Kept::Nothing);
    }
    let rows = app.part_mut::<Rows>();
    if let Some(id) = key.strip_prefix("task:") {
        close_task_tab(&mut rows.tasks, id);
    } else if let Some((id, bot)) = key.strip_prefix("pick:").zip(row.bot()) {
        let pick = rows.pick(bot, id)?.clone();
        close_pick(&mut rows.picks, bot, id);
        app.store.files.forget_under(&pick.prefix());
        return Some(Kept::Pick {
            kind: pick.kind,
            target: pick.target,
        });
    } else {
        rows.remember(&row.id, |m| match key {
            "changes" => m.changes = false,
            _ => m.files = false,
        });
    }
    Some(Kept::Nothing)
}

/// A file or terminal closed, from the row or not. `tabs` is whose it was: a
/// session, or a pick by its files key.
pub fn gone(app: &mut App, tabs: &str, key: &str, tx: &mut Tx) {
    let leaving = &mut app.part_mut::<Rows>().leaving;
    // One the reader kept after all, and whose split has changed since, asks for nothing.
    let leave = leaving.take_if(|l| l.row == tabs && l.key == key);
    if let Some(leave) = leave.filter(|l| still_split(app, l)) {
        leave_split(app, leave, tx);
    }
    let closed = &mut app.part_mut::<Rows>().closed;
    let Some(pick) = tabs.strip_prefix("pick:") else {
        return closed.push(tabs, key, Kept::Nothing);
    };
    // On the row's own stack, where its chord and the slot are read.
    let id = pick.split(':').next().unwrap_or(pick);
    let row = row(app).filter(|r| r.bot().is_some_and(|bot| rows(app).pick(bot, id).is_some()));
    let Some((row, path)) = row.zip(key.strip_prefix(FILE)) else {
        return;
    };
    let Some(target) = row
        .bot()
        .and_then(|bot| rows(app).pick(bot, id))
        .map(|p| p.target.clone())
    else {
        return;
    };
    let kept = Kept::File {
        target,
        path: path.into(),
    };
    let key = format!("pickfile:{id}:{path}");
    app.part_mut::<Rows>().closed.push(&row.id, key, kept);
}

/// A closing page asks the reader whether to leave. The question is drawn over
/// the page, so one they closed themselves is back on screen for it.
pub fn page_asks(app: &mut App, browser: &str, id: i64, tx: &mut Tx) {
    let key = format!("page:{id}");
    app.part_mut::<Rows>().asking.insert((browser.into(), id));
    if new_task::up(app) {
        if app.part::<NewTaskBrowser>().is_some_and(|b| b.id() == browser) {
            new_task::pick(app, &key, tx);
        }
        return;
    }
    let Some(row) = row(app).filter(|r| browser_of(app, &r.id) == browser) else {
        return;
    };
    let Some(closed) = app.part_mut::<Rows>().closed.take(&row.id, &key) else {
        return;
    };
    let groups = ui_splits::of(app).map(|s| s.panes.groups(&row.id).to_vec());
    let group = groups.into_iter().flatten().find(|g| g.keys.contains(&key));
    // The one closing it moved them to. One in a split never left it.
    let lit = |i: &Item| i.active && group.is_none();
    let back = items(app, &row).into_iter().find(lit).map(|i| i.key);
    let shown = group.as_ref().map_or(&key, |g| &g.lead);
    if let Some(item) = all_items(app, &row).into_iter().find(|i| i.key == *shown) {
        pick(app, &row, &item, tx);
    }
    app.part_mut::<Rows>().staying.push(Staying {
        row: row.id,
        closed,
        back,
        page: (browser.into(), id),
    });
}

/// Cancel: the page stays, with nothing for ⌘⇧T to bring back.
pub fn page_kept(app: &mut App, browser: &str, id: i64) {
    let of = |s: &(String, i64)| (s.0.as_str(), s.1) == (browser, id);
    let rows = app.part_mut::<Rows>();
    rows.staying.retain(|s| !of(&s.page));
    rows.asking.retain(|p| !of(p));
    rows.closed.forget_page(id);
    rows.leaving.take_if(|l| page_id(&l.key) == Some(id));
}

/// Leave: the pages gone from `browser` are closed as they would have been at
/// once, `left` being those still there.
pub fn pages_left(app: &mut App, browser: &str, left: &[i64], tx: &mut Tx) {
    let rows = app.part_mut::<Rows>();
    rows.asking.retain(|(of, id)| of != browser || left.contains(id));
    let went = |l: &&Leave| page_id(&l.key).is_some_and(|id| !left.contains(&id));
    let split = rows.leaving.as_ref().filter(went).map(|l| l.row.clone());
    if split.is_some_and(|row| browser_of(app, &row) == browser) {
        page_gone(app, tx);
    }
    let gone: Vec<Staying> = app
        .part_mut::<Rows>()
        .staying
        .extract_if(.., |s| s.page.0 == browser && !left.contains(&s.page.1))
        .collect();
    for Staying {
        row: id, closed, back, ..
    } in gone
    {
        app.part_mut::<Rows>().closed.put(&id, closed);
        let Some(row) = row(app).filter(|r| r.id == id) else {
            continue;
        };
        if own_view(app, &row) != Some(View::Browser) {
            continue;
        }
        if let Some(near) = items(app, &row).into_iter().find(|i| Some(&i.key) == back.as_ref()) {
            pick(app, &row, &near, tx);
        }
    }
}

/// Closes the lit tab the way its cross does. False where it cannot be closed.
pub fn close_lit(app: &mut App, tx: &mut Tx) -> bool {
    let Some(row) = row(app) else { return false };
    let lit = |i: &Item| i.active && (i.closes || i.group.is_some()) && !i.locked;
    let Some(item) = items(app, &row).into_iter().find(lit) else {
        return false;
    };
    // A lit group closes its lead the way the lead's cross does.
    if item.group.is_some() {
        return close_member(app, &item.key, tx);
    }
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
        // Only into the pick still on that target, or it lands among files nothing draws.
        Kept::File { target, path } => {
            let id = key.split(':').nth(1).unwrap_or_default();
            let pick = row
                .strip
                .as_ref()
                .and_then(|of| Some((of, rows(app).pick(&of.bot, id)?)));
            let Some(files) = pick.filter(|(_, p)| p.target == target).map(|(of, p)| p.key(of)) else {
                return;
            };
            app.tab(&files, TabAct::Reopen(&format!("{FILE}{path}"), &Value::Null), tx);
        }
        Kept::Page(page) => {
            let keeper = browser_of(app, &row.id).to_string();
            let new = app.tab(&keeper, TabAct::Reopen(&key, &page), tx);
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
            } else if let Some(run) = key.strip_prefix("subagent:") {
                let read = app.transcript(&row.id).filter(|_| row.lit_task().is_none());
                let Some(run) = read.as_ref().and_then(|t| t.run(run)) else {
                    return;
                };
                // Lit among the subagents, though the reader stays on the view they are on.
                app.runs.open(&row.id, run);
            } else if key == "changes" || key == "files" {
                rows(app).remember(&row.id, |m| match key.as_str() {
                    "changes" => m.changes = true,
                    _ => m.files = true,
                });
            } else {
                app.tab(&row.id, TabAct::Reopen(&key, &Value::Null), tx);
            }
        }
    }
    if let Some(at) = closed.at {
        rows(app).remember(&row.id, |m| m.order = move_key(&m.order, &key, at));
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
    let keeper = browser_of(app, &row.id).to_string();
    app.tab(&keeper, TabAct::NewPage, tx);
}

/// Every pick is a new shell. Answers its key.
pub fn new_terminal(app: &mut App, place: &TerminalPlace, tx: &mut Tx) -> Option<Key> {
    let row = row(app)?;
    show(app, &row, View::Terminal, tx);
    Some(terminals::open(app, &row.id, place, tx))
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
    let keeper = browser_of(app, &row.id).to_string();
    app.tab(&keeper, TabAct::Close(&blank.key), tx);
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
    let keeper = browser_of(app, &row.id).to_string();
    app.tab(&keeper, TabAct::Duplicate(key), tx);
}

/// A tab let go at `to` among those `drawn` when its drag began.
pub fn dropped(app: &App, drawn: &[Key], key: &str, to: usize) {
    if let Some(row) = row(app) {
        rows(app).remember(&row.id, |m| m.order = moved_to(&m.order, drawn, key, to));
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
    let Some(session) = ahead else { return };
    let key = key.to_string();
    app.after(REST, move |app, _| {
        if rows(app).hovered.as_deref() == Some(&key) {
            app.prefetch(&session);
        }
    });
}

/// A task clicked in a bot's chat or its Tasks tab, or a subtask of the one
/// lit, opens as a tab in the bot's row. ⌘-click, or a session that is no task
/// of this bot, goes to it alone.
pub fn open_task(app: &mut App, id: &str, alone: bool, tx: &mut Tx) {
    let row = row(app);
    let bot = match &row {
        Some(row) => row.bot().map(str::to_string),
        // From a page there is no row yet, so it is the row of the task's own bot.
        None => owner_of(app, id),
    };
    let Some(bot) = bot.filter(|_| !alone) else {
        return open_alone(app, id, tx);
    };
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

/// The bot whose task `id` is, settled ones and parents counted.
fn owner_of(app: &App, id: &str) -> Option<String> {
    let store = &app.store;
    let all: Vec<_> = store.sessions.iter().chain(store.settled.iter().flatten()).collect();
    Some(owner(&store.bots, &all, id)?.id.clone())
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

/// Settling leaves a task's work to review but nothing to open, so its tab and
/// its Files picks close; deleting its worktree leaves no diff either.
pub fn session_changed(app: &mut App, payload: &Value) {
    let Some(id) = payload["sessionId"].as_str() else {
        return;
    };
    if payload["archived"] == true {
        close_task_tab(&mut app.part_mut::<Rows>().tasks, id);
    }
    if payload["worktreeRemoved"] == true {
        let rows = app.part_mut::<Rows>();
        rows.seen.remove(id);
        // Its entry says so now, so ask for it again.
        rows.asked.remove(id);
        rows.watched = None;
        drop_picks(app, id, None);
    } else if payload["archived"] == true {
        drop_picks(app, id, Some(PickKind::Files));
    }
}

/// Closes the picks on `target`, every kind or only `kind`, and lets go of the
/// files they and any other pick opened there.
fn drop_picks(app: &mut App, target: &str, kind: Option<PickKind>) {
    let picks: Vec<Pick> = rows(app).picks.values().flatten().cloned().collect();
    for pick in picks {
        if pick.target == target && kind.is_none_or(|k| k == pick.kind) {
            app.store.files.forget_under(&pick.prefix());
        } else {
            app.store.files.forget(&format!("{}{target}", pick.prefix()));
        }
    }
    close_picks_on(&mut app.part_mut::<Rows>().picks, target, kind);
}

pub fn session_deleted(app: &mut App, payload: &Value) {
    let Some(id) = payload["sessionId"].as_str() else {
        return;
    };
    drop_picks(app, id, None);
    app.runs.forget(id);
    app.views.remove(id);
    let rows = app.part_mut::<Rows>();
    close_task_tab(&mut rows.tasks, id);
    rows.forget(id);
}

/// What there is to settle now, or `None` where no session is on screen.
fn watched(app: &App) -> Option<Watched> {
    let row = row(app)?;
    let own = own_view(app, &row);
    let page = (own == Some(View::Browser)).then(|| app.tabs(View::Browser, browser_of(app, &row.id)));
    Some(Watched {
        session: app.nav.session.clone(),
        view: (app.nav.view, own),
        pick: row.bot().and_then(|bot| rows(app).lit_pick(bot)).cloned(),
        page: page.flatten().map(|tabs| tabs.iter().any(|t| t.active)),
        list: app.store.list_version,
        row: row.id,
    })
}

/// [`settle`]s ahead of the frame that would show the row before it.
pub fn tick(app: &mut App, tx: &mut Tx) -> bool {
    app.nav.row = row_of(app).filter(|r| r.lit_task().is_some()).map(|r| r.id);
    let split = row(app).is_some_and(|r| crate::row::split(app, &r));
    let now = watched(app);
    if rows(app).watched == now {
        return split;
    }
    app.part_mut::<Rows>().watched = now;
    settle(app, tx);
    true
}

/// What React does in effects once a change is on screen: a view left with
/// nothing lit, a field whose tab went. Doing it again with nothing moved does nothing.
pub fn settle(app: &mut App, tx: &mut Tx) {
    let Some(row) = row(app) else {
        app.part_mut::<Rows>().rename = None;
        return;
    };
    // A pick or run closed while it was on screen leaves its session on Chat.
    if let Some(view) = own_view(app, &row).filter(|v| *v != app.nav.view) {
        app.nav.view = view;
    }
    carry_files(app, &row);
    let items = items(app, &row);
    if !items.iter().any(|i| i.active && i.renames) || rows(app).rename.as_ref().is_some_and(|r| r.row != row.id) {
        app.part_mut::<Rows>().rename = None;
    }
    keep_seen(app, &row);
    // The browser with nothing lit for it, its tab shut by the agent or by ⌘W,
    // moves to the tab that sat beside it.
    let loaded =
        own_view(app, &row) == Some(View::Browser) && app.tabs(View::Browser, browser_of(app, &row.id)).is_some();
    if loaded && !items.iter().any(|i| i.active) {
        let (keys, at) = rows(app).remember(&row.id, |m| m.lit.clone());
        let near = keys[..at.min(keys.len())].iter().rev().chain(keys.iter().skip(at + 1));
        let heir = near.filter_map(|k| items.iter().find(|i| i.key == *k)).next();
        if let Some(heir) = heir.or(items.first()) {
            pick(app, &row, heir, tx);
        }
    }
}

/// A bot's own files tabs outlive an agent switch, which gives its chat a new
/// session, where Files keeps them by session to find their folder.
fn carry_files(app: &mut App, row: &Row) {
    let Some(of) = &row.strip else { return };
    let was = app.part_mut::<Rows>().chats.insert(of.bot.clone(), of.owner.clone());
    let Some(was) = was.filter(|was| *was != of.owner) else {
        return;
    };
    let picks = rows(app).picks.get(&of.bot).into_iter().flatten();
    let moved: Vec<_> = picks
        .filter(|p| p.kind == PickKind::Files && p.target == of.bot)
        .map(|p| (format!("{}{was}", p.prefix()), p.key(of)))
        .collect();
    let files = &mut app.store.files;
    for (from, to) in moved {
        let held = files.of(&from);
        let paths: Vec<_> = held.open.iter().map(|f| f.path.clone()).collect();
        let active = held.active.clone();
        for path in &paths {
            files.reopen(&to, path);
        }
        if let Some(active) = active {
            files.activate(&to, &active);
        }
        files.forget(&from);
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
    let list = app.store.list_version;
    for id in wanted {
        let live = app.store.sessions.iter().find(|i| i.session_id == id).cloned();
        let rows = app.part_mut::<Rows>();
        if let Some(item) = live {
            rows.asked.remove(&id);
            rows.seen.insert(id, item);
        } else if rows.asked.insert(id.clone(), list) != Some(list) {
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
