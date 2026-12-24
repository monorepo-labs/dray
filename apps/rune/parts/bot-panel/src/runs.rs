//! A bot's subagents and background tasks, with the ones older than the loaded
//! chat read back off the server's logs (`BotRuns.tsx`).

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use ui_base::dray_core::store::{SessionStatus, SubagentCursor, SubagentList, SubagentSummary};
use ui_base::store::time::millis;
use ui_base::turns::{Run, Transcript};
use ui_base::{App, json};

/// Finished runs per page: a page is read back from the log until it has these.
const PAGE: u32 = 10;
/// Tries after the first before the older runs are left out.
const RETRIES: u32 = 5;

#[derive(Default)]
pub struct Runs {
    /// The bot chat the rest is of. Empty outside one.
    session: String,
    /// Moves with `session`, so a reply or a retry for a chat since left is dropped.
    visit: u32,
    /// Whether the finished runs are unfolded.
    pub open: bool,
    /// What the logs have so far, and where the next page starts.
    pub older: Option<SubagentList>,
    pub loading: bool,
    /// The run whose row is expanded.
    pub selected: Option<String>,
}

/// One row: a run of the loaded chat, or one the logs alone still hold.
pub struct Listed {
    pub run: Run,
    /// Read off the log alone, so there are no events here to open.
    pub logged: bool,
}

/// What the two sections list.
#[derive(Default)]
pub struct Sections {
    pub running: Vec<Listed>,
    pub finished: Vec<Listed>,
    pub shells: Vec<Listed>,
    /// More finished runs wait in the logs.
    pub more: bool,
}

pub fn of<'a>(app: &'a App, session: &str) -> Option<&'a Runs> {
    app.part::<Runs>()
        .filter(|r| !session.is_empty() && r.session == session)
}

/// The tasks the chat's child still holds, by handle.
fn tasks(app: &App, session: &str) -> HashSet<String> {
    let tasks = app.store.tasks.get(session).into_iter().flatten();
    tasks.map(|t| t.task_id.clone()).collect()
}

/// Whether a child is there to stop anything with.
pub fn live(app: &App, session: &str) -> bool {
    app.store.status_of(session) == SessionStatus::InProgress || !tasks(app, session).is_empty()
}

pub fn sections(app: &App, session: &str) -> Sections {
    let Some(state) = of(app, session) else {
        return Sections::default();
    };
    let transcript = app.transcript(session).unwrap_or_default();
    split(&transcript, state, &tasks(app, session))
}

fn split(transcript: &Transcript, state: &Runs, live: &HashSet<String>) -> Sections {
    let loaded: Vec<&Run> = transcript.runs().collect();
    let held: HashSet<&str> = loaded.iter().map(|r| r.id.as_str()).collect();
    let here = |run: &Run| Listed {
        run: run.clone(),
        logged: false,
    };
    let older = state.older.iter().flat_map(|o| &o.runs);
    let agents = loaded.iter().filter(|r| !r.is_shell()).map(|r| here(r)).chain(
        older.filter(|s| !held.contains(s.id.as_str())).map(|s| Listed {
            run: from_log(s, live),
            logged: true,
        }),
    );
    let (finished, running) = agents.partition(|l| l.run.done);
    let shells = loaded
        .iter()
        .filter(|r| r.is_shell() && (!r.done || state.selected.as_ref() == Some(&r.id)));
    Sections {
        running,
        finished,
        shells: shells.map(|r| here(r)).collect(),
        more: state.older.as_ref().is_some_and(|o| o.next.is_some()),
    }
}

/// Live tasks no loaded run and no listed one accounts for, by either id a task goes by.
fn unseen(live: &HashSet<String>, loaded: &Transcript, listed: &[SubagentSummary]) -> Vec<String> {
    let loaded = loaded.runs().map(|r| (&r.id, &r.task_id));
    let known: HashSet<&String> = loaded
        .chain(listed.iter().map(|s| (&s.id, &s.task_id)))
        .flat_map(|(id, task)| [Some(id), task.as_ref()])
        .flatten()
        .collect();
    live.iter().filter(|id| !known.contains(id)).cloned().collect()
}

/// A run the chat has not loaded. One the log never closed is still going only
/// while its child holds the task; otherwise it died with its child.
fn from_log(s: &SubagentSummary, live: &HashSet<String>) -> Run {
    Run {
        id: s.id.clone(),
        task_id: s.task_id.clone(),
        label: s.label.clone(),
        description: s.description.clone(),
        status: None,
        last_tool: None,
        done: s.ended_at.is_some() || !live.contains(s.task_id.as_ref().unwrap_or(&s.id)),
        background: false,
        usage: None,
        events: Vec::new(),
        inline: false,
        opens_when_done: false,
        spawn: None,
        last_at: s.ended_at.clone().or_else(|| Some(s.started_at.clone())),
    }
}

/// The sessions the bot's chat was held in before `session`, newest first: each
/// switch of agent starts another.
fn earlier(app: &App, session: &str) -> Vec<String> {
    let bot = app.store.session(session).and_then(|i| app.store.bot_at(&i.cwd));
    let Some(bot) = bot else { return Vec::new() };
    let at = |path: &str| path.trim_end_matches('/').to_string();
    let home = at(&bot.path);
    let mut chat: Vec<_> = app
        .store
        .sessions
        .iter()
        .filter(|i| !i.archived && i.routine_run.is_none() && at(&i.cwd) == home)
        .collect();
    chat.sort_by_key(|i| millis(&i.created));
    let here = chat.iter().position(|i| i.session_id == session).unwrap_or(chat.len());
    chat[..here].iter().rev().map(|i| i.session_id.clone()).collect()
}

/// Shows `session`'s runs, or none where it is no bot's chat, reading the first
/// page off the logs. Answers whether that is another chat than before.
pub fn enter(app: &mut App, session: &str) -> bool {
    let state = app.part_mut::<Runs>();
    if state.session == session {
        return false;
    }
    *state = Runs {
        session: session.into(),
        visit: state.visit + 1,
        selected: state.selected.take(),
        ..Runs::default()
    };
    if !session.is_empty() {
        first(app, 0);
    }
    true
}

/// The first page, for the count. A failure is tried again, waiting longer each
/// time, or a dropped connection would leave the older runs out until the chat
/// is opened again.
fn first(app: &mut App, tries: u32) {
    ask(app, None, move |app, page| match page {
        Some(page) => app.part_mut::<Runs>().older = Some(page),
        None if tries < RETRIES => {
            let Some(handle) = app.handle() else { return };
            let visit = app.part_mut::<Runs>().visit;
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(1 << tries));
                handle.update(move |app, _| {
                    if app.part_mut::<Runs>().visit == visit {
                        first(app, tries + 1);
                    }
                });
            });
        }
        None => {}
    });
}

/// The next page, under what is already listed.
pub fn more(app: &mut App) {
    let state = app.part_mut::<Runs>();
    let next = state.older.as_ref().and_then(|o| o.next.clone());
    let Some(next) = next.filter(|_| !state.loading) else {
        return;
    };
    state.loading = true;
    ask(app, Some(next), |app, page| {
        let state = app.part_mut::<Runs>();
        state.loading = false;
        if let (Some(older), Some(page)) = (&mut state.older, page) {
            append(older, page);
        }
    });
}

/// A run still going that was found past a full page comes back on the page that reaches it.
fn append(older: &mut SubagentList, page: SubagentList) {
    let had: HashSet<String> = older.runs.iter().map(|r| r.id.clone()).collect();
    older
        .runs
        .extend(page.runs.into_iter().filter(|r| !had.contains(&r.id)));
    older.next = page.next;
}

fn ask(
    app: &mut App,
    cursor: Option<SubagentCursor>,
    land: impl FnOnce(&mut App, Option<SubagentList>) + Send + 'static,
) {
    let state = app.part_mut::<Runs>();
    let (session, visit) = (state.session.clone(), state.visit);
    let listed = state.older.as_ref().map(|o| o.runs.clone()).unwrap_or_default();
    let loaded: Rc<Transcript> = app.transcript(&session).unwrap_or_default();
    let args = json!({
        "sessionId": session,
        "also": earlier(app, &session),
        "cursor": cursor,
        "limit": PAGE,
        "live": unseen(&tasks(app, &session), &loaded, &listed),
    });
    app.call("list_subagents", args, move |app, reply, _| {
        if app.part_mut::<Runs>().visit == visit {
            land(app, reply.ok().and_then(|v| serde_json::from_value(v).ok()));
        }
    });
}

pub fn stop(app: &mut App, session: &str, task: &str) {
    app.send("stop_task", json!({ "sessionId": session, "taskId": task }));
}
