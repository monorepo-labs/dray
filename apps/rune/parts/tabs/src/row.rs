//! The tabs in the row on screen: which there are, in what order, which is lit.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use rune::{Color, El, TextEdit};
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::store::time::millis;
use ui_base::{App, Page, PanelTab, TerminalPlace, Turn, View};

use crate::drag::{Drag, Span};
use crate::marks::Mark;
use crate::order::{ClosedTabs, Kept, Key, reconcile};
use crate::tasks::{Pick, PickKind, Picks, Strip, TaskTabs, strip_of};

/// This Mac, or whatever machine the app attached to.
pub const LOCAL: &str = "local";

/// The machine a path lives on: another's is `dray://<server>/abs/path` (`transport.ts`).
pub fn server_of(path: &str) -> &str {
    let Some(rest) = path.strip_prefix("dray://") else {
        return LOCAL;
    };
    rest.split('/').next().unwrap_or(rest)
}

/// Where a fresh session's row starts.
const DEFAULT_ORDER: [&str; 3] = ["chat", "changes", "files"];

/// A machine a terminal can open on.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub id: String,
    pub name: String,
}

/// A subagent's conversation opened from the chat.
#[derive(Clone, Debug, PartialEq)]
pub struct RunTab {
    pub run: String,
    pub title: String,
}

/// The title being edited in place of the chat tab's label.
pub struct Rename {
    pub row: String,
    pub edit: TextEdit,
}

/// One row as the reader left it. In memory, as every row's arrangement is.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    pub order: Vec<Key>,
    /// Which of Diff and Files are in the row. + adds them, their cross takes them away.
    pub changes: bool,
    pub files: bool,
    /// The row as last drawn with a tab lit, and which: where an unlit browser hands over.
    pub lit: (Vec<Key>, usize),
    /// The lit tab as last drawn, and whether it had moved from another: a
    /// tab gaining or giving up its full width eases, and nothing else does.
    pub was: Option<Key>,
    pub eases: bool,
}

/// What the part remembers.
#[derive(Default)]
pub struct Rows {
    /// Brought up to date while drawing, as React's own module map is: what a
    /// row holds moves with every other part's state, and folding the same
    /// tabs in twice changes nothing.
    memory: RefCell<HashMap<String, Memory>>,
    pub closed: ClosedTabs,
    pub tasks: TaskTabs,
    /// The bot a task tab was last picked from.
    pub via: Option<String>,
    pub picks: Picks,
    /// The pick each bot's row shows while its view is [`View::Pick`].
    pub pick_lit: HashMap<String, String>,
    /// Picked sessions as last seen: one settled under a pick leaves the active
    /// list while its folder may still be there to show.
    pub seen: HashMap<String, SessionIndexItem>,
    /// Those the server has been asked for since they left the list.
    pub asked: HashSet<String>,
    pub runs: HashMap<String, Vec<RunTab>>,
    /// Panels that going to a full-width view shut, by row, to give back on Chat.
    pub claims: HashMap<String, PanelTab>,
    pub rename: Option<Rename>,
    pub drag: Option<Drag>,
    /// Where each tab on screen was laid out.
    pub spans: HashMap<Key, Span>,
    /// The picker's own width, which its menu takes.
    pub picker_width: f32,
    /// The other machines this app reaches. Empty until `ui-machines` lists them.
    pub machines: Vec<Machine>,
    /// When the pointer last pressed a tab already lit: a second within 400ms renames it.
    pub clicked: Option<Instant>,
    /// The session on screen and its view when [`crate::settle`] last looked.
    pub settled: Option<(String, View)>,
    /// This computer's own name, once read.
    pub host: Option<String>,
    /// The tab the pointer rests on, for reading its transcript ahead.
    pub hovered: Option<Key>,
}

impl Rows {
    pub fn remember<T>(&self, row: &str, change: impl FnOnce(&mut Memory) -> T) -> T {
        let mut rows = self.memory.borrow_mut();
        change(rows.entry(row.into()).or_insert_with(|| Memory {
            order: DEFAULT_ORDER.map(String::from).to_vec(),
            ..Memory::default()
        }))
    }

    pub fn forget(&mut self, session: &str) {
        self.memory.get_mut().remove(session);
        self.closed.forget(session);
        self.runs.remove(session);
        self.claims.remove(session);
        self.seen.remove(session);
    }

    pub fn pick(&self, bot: &str, id: &str) -> Option<&Pick> {
        self.picks.get(bot)?.iter().find(|p| p.id == id)
    }

    /// The pick on screen where `bot`'s row is on one.
    pub fn lit_pick(&self, bot: &str) -> Option<&Pick> {
        self.pick(bot, self.pick_lit.get(bot)?)
    }
}

/// The part's state. Made at launch, so drawing always finds it.
pub fn rows(app: &App) -> &Rows {
    app.part::<Rows>().expect("made in `init`")
}

/// The row on screen: a session's own, or its bot's with the session lit in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The session whose row it is.
    pub id: String,
    pub strip: Option<Strip>,
}

impl Row {
    pub fn bot(&self) -> Option<&str> {
        self.strip.as_ref().map(|s| s.bot.as_str())
    }

    pub fn lit_task(&self) -> Option<&str> {
        self.strip.as_ref()?.lit.as_deref()
    }
}

/// The row to draw, or `None` where the page has no session on it.
pub fn row(app: &App) -> Option<Row> {
    if app.nav.page != Page::Task {
        return None;
    }
    let selected = app.nav.session.as_deref()?;
    let rows = rows(app);
    let own = item_of(app, selected).and_then(|i| app.store.bot_at(&i.cwd));
    let chat_of = |bot: &str| {
        let bot = app.store.bots.iter().find(|b| b.id == bot)?;
        app.store.bot_session(bot).map(|i| i.session_id.clone())
    };
    let own = own.map(|b| b.id.as_str());
    let strip = strip_of(&rows.tasks, Some(selected), own, rows.via.as_deref(), chat_of);
    let id = strip.as_ref().map_or(selected, |s| &s.owner).to_string();
    Some(Row { id, strip })
}

/// A session's entry, settled ones last seen under a pick among them.
pub fn item_of<'a>(app: &'a App, id: &str) -> Option<&'a SessionIndexItem> {
    app.store.session(id).or_else(|| rows(app).seen.get(id))
}

/// The session that started a hidden one, which is the way back from it: a
/// hidden session has no row in the sidebar. A bot's row needs none.
pub fn hidden_parent(app: &App, row: &Row) -> Option<String> {
    let item = item_of(app, &row.id).filter(|i| i.hidden && row.strip.is_none())?;
    item.adopted_by.clone().or_else(|| item.parent_session_id.clone())
}

pub fn working(app: &App, id: &str) -> bool {
    app.store.status_of(id) == SessionStatus::InProgress
}

/// The view the row shows of its own: none with a task lit in it, and Chat
/// where the pick or run it was on has closed.
pub fn own_view(app: &App, row: &Row) -> Option<View> {
    if row.lit_task().is_some() {
        return None;
    }
    let held = match app.view_of(&row.id) {
        View::Pick => row.bot().is_some_and(|bot| rows(app).lit_pick(bot).is_some()),
        View::Run => run_tabs(app, row).iter().any(|t| app.runs.get(&row.id) == Some(&t.run)),
        _ => true,
    };
    Some(if held { app.view_of(&row.id) } else { View::Chat })
}

/// A lit task's own runs open no tab in its bot's row.
fn run_tabs<'a>(app: &'a App, row: &Row) -> &'a [RunTab] {
    match row.lit_task() {
        Some(_) => &[],
        None => rows(app).runs.get(&row.id).map_or(&[], Vec::as_slice),
    }
}

/// The bot's unsettled tasks, however deep, the last at work first
/// (`crewRows`). A routine's run is the bot's own scheduled work, not a task.
pub fn bot_tasks<'a>(app: &'a App, bot: &str) -> Vec<&'a SessionIndexItem> {
    let live: HashMap<&str, &SessionIndexItem> = app
        .store
        .sessions
        .iter()
        .filter(|i| !i.archived)
        .map(|i| (i.session_id.as_str(), i))
        .collect();
    let is_bot = |i: &SessionIndexItem| app.store.bot_at(&i.cwd).is_some_and(|b| b.id == bot);
    let under = |item: &SessionIndexItem| {
        let mut at = item;
        // As deep as the list at most, so a cycle in it ends.
        for _ in 0..live.len() {
            if at.routine_run.is_some() {
                return false;
            }
            let Some(up) = parent(at, &live) else { return false };
            if is_bot(up) {
                return true;
            }
            at = up;
        }
        false
    };
    let mut tasks: Vec<_> = live.values().copied().filter(|i| !is_bot(i) && under(i)).collect();
    tasks.sort_by(|a, b| (millis(&b.modified), &a.session_id).cmp(&(millis(&a.modified), &b.session_id)));
    tasks
}

/// A deleted or settled parent is bridged by the session that adopted the task.
fn parent<'a>(item: &SessionIndexItem, live: &HashMap<&str, &'a SessionIndexItem>) -> Option<&'a SessionIndexItem> {
    let up = [&item.parent_session_id, &item.adopted_by];
    up.into_iter().flatten().find_map(|id| live.get(id.as_str()).copied())
}

/// What a pick's tab and its picker call the session it shows.
pub fn pick_title(app: &App, bot: &str, target: &str) -> String {
    if target == bot {
        let bot = app.store.bots.iter().find(|b| b.id == bot);
        return bot.map_or_else(|| "Bot".into(), |b| b.name.clone());
    }
    item_of(app, target).map_or_else(|| "Task gone".into(), |i| i.title.clone())
}

/// What a tab's icon is.
pub enum Icon {
    Mark(Mark),
    Theirs(El),
}

/// One tab as drawn.
pub struct Item {
    pub key: Key,
    pub icon: Icon,
    pub label: String,
    pub active: bool,
    pub closes: bool,
    pub duplicates: bool,
    /// Being recorded: not closed until that ends.
    pub locked: bool,
    /// Sized by its own label rather than by the row.
    pub fixed: bool,
    pub renames: bool,
    pub overlay: Option<El>,
    pub fill: Option<Color>,
    /// The last file of its view: closing it hands its slot back to the view's
    /// stand-in, which stays lit, rather than moving to a neighbour.
    pub keeps_view: bool,
    pub machine: Option<String>,
    /// A session whose transcript a resting pointer reads ahead of the click.
    pub prefetch: Option<String>,
    /// The view of a tab some other part keeps.
    pub view: Option<View>,
}

impl Item {
    pub fn new(key: impl Into<Key>, mark: Mark, label: impl Into<String>, active: bool) -> Item {
        Item {
            key: key.into(),
            icon: Icon::Mark(mark),
            label: label.into(),
            active,
            closes: true,
            duplicates: false,
            locked: false,
            fixed: false,
            renames: false,
            overlay: None,
            fill: None,
            keeps_view: false,
            machine: None,
            prefetch: None,
            view: None,
        }
    }

    /// A tab another part keeps, lit while its view is up.
    pub fn theirs(tab: ui_base::Tab, view: View, up: bool) -> Item {
        Item {
            icon: Icon::Theirs(tab.icon),
            duplicates: tab.duplicates && !tab.locked,
            locked: tab.locked,
            fixed: tab.fixed,
            overlay: tab.overlay,
            fill: tab.fill,
            machine: tab.machine,
            view: Some(view),
            ..Item::new(tab.key, Mark::Chat, tab.label, up && tab.active)
        }
    }
}

/// The chat's tab, which stands for the session: `project / title`, or the
/// title alone where the sidebar is already filtered down to the project.
fn chat_label(app: &App, id: &str) -> String {
    let Some(item) = item_of(app, id) else {
        return String::new();
    };
    // A bot's chat is titled with the bot's name, so "<bot> / <title>" says it twice.
    if let Some(bot) = app.store.bot_at(&item.cwd).filter(|_| !filtered(app)) {
        return bot.name.clone();
    }
    if filtered(app) {
        return item.title.clone();
    }
    let project = app
        .store
        .bot_at(&item.project_path)
        .map_or_else(|| project_title(&item.project_path), |b| b.name.clone());
    format!("{project} / {}", item.title)
}

fn filtered(app: &App) -> bool {
    app.prefs.str("ade.projectFilter").is_some_and(|f| !f.is_empty())
}

/// A task's project as a title names it: its folder, or No project for a
/// scratch one (`lib/scratch.ts`).
pub fn project_title(path: &str) -> String {
    if dray_proto::is_scratch_path(path) {
        return "No project".into();
    }
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed).into()
}

/// Every tab of the row, in its order, and the order brought up to date.
pub fn items(app: &App, row: &Row) -> Vec<Item> {
    let rows = rows(app);
    let own = own_view(app, row);
    let bot = row.bot();
    // The view on screen always has its tab, however it was reached — a file
    // link in the chat, a chord — so the row never shows one with nothing lit.
    let (changes, files) = rows.remember(&row.id, |m| {
        m.changes |= own == Some(View::Changes);
        m.files |= own == Some(View::Files);
        (m.changes, m.files)
    });

    let mut present = Vec::new();
    let busy = working(app, &row.id) && own != Some(View::Chat);
    present.push(Item {
        closes: false,
        // A bot's chat is renamed with the bot.
        renames: item_of(app, &row.id).is_some_and(|i| app.store.bot_at(&i.cwd).is_none()),
        // A bot's chat, out of view while one of its tasks is lit.
        prefetch: bot.map(|_| row.id.clone()),
        ..Item::new(
            "chat",
            if busy { Mark::Working } else { Mark::Chat },
            chat_label(app, &row.id),
            own == Some(View::Chat),
        )
    });
    if changes {
        present.push(Item {
            fixed: true,
            ..Item::new("changes", Mark::Diff, "Diff", own == Some(View::Changes))
        });
    }
    let theirs = |view: View| {
        let up = own == Some(view);
        app.tabs(view, &row.id)
            .unwrap_or_default()
            .into_iter()
            .map(move |t| (t, up))
    };
    present.extend(theirs(View::Browser).map(|(t, up)| Item::theirs(t, View::Browser, up)));
    let open: Vec<_> = theirs(View::Files).collect();
    if open.is_empty() && files {
        present.push(Item {
            fixed: true,
            ..Item::new("files", Mark::Folder, "Files", own == Some(View::Files))
        });
    }
    let last = open.len() == 1;
    present.extend(open.into_iter().map(|(t, up)| Item {
        keeps_view: last,
        ..Item::theirs(t, View::Files, up)
    }));
    let tasks = bot.and_then(|b| rows.tasks.get(b)).map_or(&[][..], Vec::as_slice);
    present.extend(theirs(View::Terminal).map(|(mut t, up)| {
        // A task's own shell held in its bot's row, which also holds the bot's own.
        if let Some(task) = t.task.take().and_then(|id| tasks.iter().find(|t| t.session == id)) {
            t.label = format!("{} · {}", t.label, task_title(app, &task.session, &task.title));
        }
        Item::theirs(t, View::Terminal, up)
    }));
    for pick in bot.and_then(|b| rows.picks.get(b)).into_iter().flatten() {
        let bot = bot.expect("a pick is in a bot's row");
        let lit = own == Some(View::Pick) && rows.pick_lit.get(bot) == Some(&pick.id);
        let open = match pick.kind {
            // A Files pick is the Files tab over again: its files are tabs of
            // the row, and the stand-in holds their place while none is open.
            PickKind::Files => app.tabs(View::Files, &pick.store()).unwrap_or_default(),
            PickKind::Changes => Vec::new(),
        };
        if open.is_empty() {
            let mark = match pick.kind {
                PickKind::Changes => Mark::Diff,
                PickKind::Files => Mark::Folder,
            };
            let title = pick_title(app, bot, &pick.target);
            present.push(Item::new(format!("pick:{}", pick.id), mark, title, lit));
            continue;
        }
        let last = open.len() == 1;
        present.extend(open.into_iter().map(|mut tab| {
            let path = tab.key.strip_prefix("file:").unwrap_or(&tab.key);
            tab.key = format!("pickfile:{}:{path}", pick.id);
            Item {
                keeps_view: last,
                ..Item::theirs(tab, View::Pick, lit)
            }
        }));
    }
    let run = app.runs.get(&row.id);
    present.extend(run_tabs(app, row).iter().map(|tab| {
        let mark = if run_working(app, &row.id, &tab.run) {
            Mark::Gyro
        } else {
            Mark::Chat
        };
        let lit = own == Some(View::Run) && run == Some(&tab.run);
        Item::new(format!("subagent:{}", tab.run), mark, &tab.title, lit)
    }));
    present.extend(tasks.iter().map(|task| {
        let id = &task.session;
        let mark = if working(app, id) {
            Mark::Working
        } else {
            Mark::Face(id.clone())
        };
        Item {
            prefetch: Some(id.clone()),
            machine: elsewhere(app, id),
            ..Item::new(
                format!("task:{id}"),
                mark,
                task_title(app, id, &task.title),
                row.lit_task() == Some(id),
            )
        }
    }));

    let keys: Vec<Key> = present.iter().map(|i| i.key.clone()).collect();
    let lit = present.iter().find(|i| i.active).map(|i| i.key.clone());
    let order = rows.remember(&row.id, |m| {
        m.order = reconcile(&m.order, &keys);
        if m.was != lit {
            m.eases = m.was.is_some();
            m.was = lit.clone();
        }
        if let Some(at) = m.order.iter().position(|k| Some(k) == lit.as_ref()) {
            m.lit = (m.order.clone(), at);
        }
        m.order.clone()
    });
    let mut by_key: HashMap<Key, Item> = present.into_iter().map(|i| (i.key.clone(), i)).collect();
    order.iter().filter_map(|key| by_key.remove(key)).collect()
}

/// The entry's title now, or the one it was opened with once it is gone from the list.
fn task_title(app: &App, id: &str, opened_as: &str) -> String {
    app.store.session(id).map_or(opened_as, |i| &i.title).into()
}

/// Whether the subagent a call spawned has not reported back.
fn run_working(app: &App, session: &str, run: &str) -> bool {
    use ui_base::dray_core::events::AgentEventPayload as P;
    let Some(chat) = app.store.chats.get(session) else {
        return false;
    };
    // The newest word on the run wins: a resumed one starts again.
    let last = chat.events.iter().rev().find_map(|e| match &e.payload {
        P::SubagentCompleted { .. } if e.subagent.as_ref().is_some_and(|s| s.id == run) => Some(false),
        P::SubagentStarted { .. } if e.subagent.as_ref().is_some_and(|s| s.id == run) => Some(true),
        P::ToolCallCompleted { call_id, .. } if call_id == run => Some(false),
        P::ToolCallStarted { call_id, .. } if call_id == run => Some(true),
        _ => None,
    });
    last == Some(true)
}

/// Every machine a terminal can open on at home, this one first.
pub fn machines(app: &App) -> impl Iterator<Item = &str> {
    std::iter::once(LOCAL).chain(rows(app).machines.iter().map(|m| m.id.as_str()))
}

/// The machine a session runs on.
pub fn machine_of<'a>(app: &'a App, session: &str) -> &'a str {
    item_of(app, session).map_or(LOCAL, |i| server_of(&i.project_path))
}

/// Its name, or `None` for this computer: no name is what says local.
pub fn elsewhere(app: &App, session: &str) -> Option<String> {
    let machine = machine_of(app, session);
    (machine != LOCAL).then(|| server_name(app, machine))
}

/// A machine as the menus list it: this computer by its own name.
pub fn machine_name(app: &App, id: &str) -> String {
    let host = rows(app).host.as_ref().filter(|h| id == LOCAL && !h.is_empty());
    host.cloned().unwrap_or_else(|| server_name(app, id))
}

/// `serverName`.
pub fn server_name(app: &App, id: &str) -> String {
    if id == LOCAL {
        return if cfg!(target_os = "macos") {
            "This Mac"
        } else {
            "This PC"
        }
        .into();
    }
    let known = rows(app).machines.iter().find(|m| m.id == id);
    known.map_or_else(|| id.into(), |m| m.name.clone())
}

/// Where +'s Terminal can open a shell.
pub fn terminal_places(app: &App, row: &Row) -> Vec<TerminalPlace> {
    let tasks = row.bot().and_then(|b| rows(app).tasks.get(b)).into_iter().flatten();
    let own = machine_of(app, &row.id);
    let mut places = vec![TerminalPlace::Own { server: own.into() }];
    places.extend(tasks.map(|t| TerminalPlace::Task {
        server: machine_of(app, &t.session).into(),
        session: t.session.clone(),
        title: task_title(app, &t.session, &t.title),
        working: working(app, &t.session),
    }));
    places.extend(
        machines(app)
            .filter(|m| *m != own)
            .map(|m| TerminalPlace::Machine { server: m.into() }),
    );
    places
}

/// What the new-tab page on screen may become: a bot's row has no Diff to
/// offer until it has a task.
pub fn turns(app: &App) -> Option<Vec<Turn>> {
    let row = row(app)?;
    let diff = row.bot().is_none_or(|bot| !bot_tasks(app, bot).is_empty());
    let mut turns = Vec::new();
    turns.extend(diff.then_some(Turn::Diff));
    turns.push(Turn::Files);
    turns.extend(terminal_places(app, &row).into_iter().map(Turn::Terminal));
    Some(turns)
}

/// What to keep of a tab about to close, where the row itself knows how to put it back.
pub fn kept(app: &App, row: &Row, key: &str) -> Kept {
    let rows = rows(app);
    if let Some(pick) = key.strip_prefix("pick:").and_then(|id| rows.pick(row.bot()?, id)) {
        return Kept::Pick {
            kind: pick.kind,
            target: pick.target.clone(),
        };
    }
    if let Some((id, path)) = key.strip_prefix("pickfile:").and_then(|k| k.split_once(':'))
        && let Some(pick) = row.bot().and_then(|bot| rows.pick(bot, id))
    {
        return Kept::File {
            store: pick.store(),
            path: path.into(),
        };
    }
    let run = key.strip_prefix("subagent:");
    let tab = run.and_then(|run| rows.runs.get(&row.id)?.iter().find(|t| t.run == run));
    tab.map_or(Kept::Nothing, |t| Kept::Run { title: t.title.clone() })
}
