//! Every bot's stalled tasks, kept for the bot on screen and the ones that are
//! not (`hooks/useStalledTasks.ts`): the card's rows, what each bot is told of
//! its tasks, and the notice for a reader who is elsewhere.
//!
//! A bot whose server judges stalls itself draws that server's card, and its
//! server nudges the bot with no app open. A server too old to, or not
//! connected, is judged here.

use std::collections::{BTreeSet, HashMap, HashSet};

use rune::Tx;
use ui_base::dray_core::stalls::FixAsk;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::crew::{self, CrewRow, Heard};
use ui_base::store::place::{LOCAL, server_of};
use ui_base::store::time::{millis, now_millis};
use ui_base::to_task::{self, fix_asks, prune_fix_asks, record_fix_ask};
use ui_base::{Action, App, NoticeKind, Value, json};
use ui_prs::{PrMark, Watch};

use crate::card::{self, Card};
use crate::merge;
use crate::server_stalls::{self, Cards, server_card};
use crate::stalled::{DISMISSED, Kind, Stall, card_rows, fresh_stalls, need_line, on_card, stalled_tasks};
use crate::subtasks::{self, Subtasks};

/// Stalls already handed to their bot, by key: kept across launches, so a
/// relaunch never nudges the bot about the same one twice.
const NUDGED: &str = "ade.nudgedStalls";
const NUDGED_CAP: usize = 400;

/// How long after launch nudges hold, so the tasks' pull requests have been read
/// before they are judged: unread, a task with one ready looks idle on the reader.
const NUDGE_HOLD: i64 = 60_000;

/// What only this part remembers.
#[derive(Default)]
pub struct State {
    pub cards: Cards,
    /// The servers bots live on, as last asked for their cards.
    asked: BTreeSet<String>,
    /// The clock stalls are judged and aged by, which moves once a minute.
    pub now: i64,
    started: Option<i64>,
    pub ticking: bool,
    seen: Option<Basis>,
    by_bot: HashMap<String, Crew>,
    /// The repos asked for.
    watched: BTreeSet<String>,
    ready_since: HashMap<String, i64>,
    /// When this app saw each task's `modified` change, on its own clock: that
    /// stamp is the server's, and a clock running behind would let a mark read
    /// before the task's push pass as newer than it.
    moved_at: HashMap<String, (String, i64)>,
    /// Nudges out and not yet answered. A key is stored only once its nudge was
    /// taken, so one nobody could read is tried again.
    sending: HashSet<String>,
    /// The tick each unsent nudge was last tried on, so a retry waits for the
    /// next one rather than going out on every change to the list.
    tried: HashMap<String, i64>,
    /// Stalls a notice was raised for, and the bots whose first read was taken
    /// in silence, or every row already standing would raise one.
    told: HashSet<String>,
    seeded: HashSet<String>,
    pub card: Card,
    /// How many bot replies were ever read.
    pub reads: u64,
    pub subtasks: Subtasks,
}

/// All that a judging reads, to tell when there is nothing new to judge.
#[derive(Clone, PartialEq)]
struct Basis {
    list: u64,
    marks: u64,
    cards: u64,
    now: i64,
    offline: BTreeSet<String>,
    session: Option<String>,
}

/// One bot that has a chat.
struct Crew {
    /// What the card draws, bar what the reader dismissed.
    card: Vec<Stall>,
    /// What was judged here, whose bot this app tells.
    local: Vec<Stall>,
    fixes: Vec<FixAsk>,
}

pub fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

pub fn state_mut(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

/// Now, off the real clock where the app is live.
fn clock(app: &App) -> i64 {
    match app.handle() {
        Some(_) => now_millis(),
        None => app.now,
    }
}

/// The rows of the bot whose chat this is, oldest stall first. None for a task.
pub fn stalls<'a>(app: &'a App, chat: &str) -> &'a [Stall] {
    let bot = app.store.session(chat).and_then(|i| app.store.bot_at(&i.cwd));
    let crew = bot.and_then(|bot| state(app).by_bot.get(&bot.id));
    crew.map_or(&[], |crew| &crew.card)
}

/// Those the reader has not dismissed.
pub fn shown<'a>(app: &'a App, chat: &str) -> Vec<&'a Stall> {
    card_rows(stalls(app, chat), &keys(app, DISMISSED))
}

/// A list of stall keys kept across launches.
pub fn keys<'a>(app: &'a App, pref: &str) -> Vec<&'a str> {
    let kept = app.prefs.get(pref).and_then(Value::as_array);
    kept.into_iter().flatten().filter_map(Value::as_str).collect()
}

/// Adds to one, dropping its oldest past `cap`.
pub fn keep(app: &mut App, pref: &str, more: Vec<String>, cap: usize) {
    let mut kept: Vec<String> = keys(app, pref).into_iter().map(Into::into).collect();
    kept.extend(more);
    let over = kept.len().saturating_sub(cap);
    app.prefs.set(pref, json!(kept[over..]));
}

/// A minute went by: stalls ripen with time alone, and an unsent nudge is tried again.
pub fn tick(app: &mut App, tx: &mut Tx) {
    state_mut(app).now = now_millis();
    look(app, tx);
}

/// Judges every bot's tasks again where anything it reads has moved, and acts
/// on what is new. True where it did.
pub fn look(app: &mut App, tx: &mut Tx) -> bool {
    ask_cards(app);
    if app.handle().is_none() {
        state_mut(app).now = app.now;
    }
    let held = state(app);
    let basis = Basis {
        list: app.store.list_version,
        marks: ui_prs::marks_version(app),
        cards: held.cards.version,
        now: held.now,
        offline: app.store.offline.keys().cloned().collect(),
        session: app.nav.session.clone(),
    };
    if held.seen.as_ref() == Some(&basis) {
        return false;
    }
    let state = state_mut(app);
    let started = *state.started.get_or_insert(basis.now);
    let settled = basis.now - started >= NUDGE_HOLD;
    state.seen = Some(basis);
    let read = judge(app);
    file_fixes(app, &read.asked);
    if settled {
        nudge(app);
    }
    tell(app);
    watch_repos(app, read.repos);
    subtasks::follow(app);
    card::sync(app, tx);
    merge::watch(app);
    true
}

/// Pull requests were read again. One that says the same still counts as fresh.
pub fn pulls_read(app: &mut App, tx: &mut Tx) {
    state_mut(app).seen = None;
    look(app, tx);
}

/// Asks each server that has bots for its cards, once: one that could not be
/// reached says them itself on its next connect.
fn ask_cards(app: &mut App) {
    let servers: BTreeSet<String> = app.store.bots.iter().map(|b| server_of(&b.path).into()).collect();
    if state(app).asked == servers {
        return;
    }
    state_mut(app).asked = servers.clone();
    for server in servers {
        server_stalls::ask(app, &server);
    }
}

/// Every bot with a chat, its current session and its earlier ones, oldest first.
fn chats(app: &App) -> Vec<(&ui_base::dray_core::bots::Bot, Vec<&str>)> {
    let of = |bot| {
        let mut chat: Vec<&SessionIndexItem> = app.store.bot_chat(bot).collect();
        chat.sort_by_key(|i| millis(&i.created));
        chat.iter().map(|i| i.session_id.as_str()).collect::<Vec<_>>()
    };
    let bots = app.store.bots.iter().map(|bot| (bot, of(bot)));
    bots.filter(|(_, chat)| !chat.is_empty()).collect()
}

/// Everything `id` started, `also` naming a bot chat's earlier sessions.
pub fn crew_of<'a>(app: &'a App, id: &'a str, also: &[&'a str]) -> Vec<CrewRow<'a>> {
    let store = &app.store;
    let heard = Heard {
        status: &|i| store.status(i),
        asking: &|id| store.asking(id),
        tasked: &|id| store.tasks.get(id).is_some_and(|t| !t.is_empty()),
        serving: &|id| store.serving.get(id).cloned().unwrap_or_default(),
    };
    let items: Vec<_> = store.sessions.iter().collect();
    crew::rows(&items, id, also, heard)
}

/// The repo a task's pull request is read by while its machine is down: by
/// name, through this one.
fn offline_repo(app: &App, item: &SessionIndexItem) -> Option<String> {
    let down = app.store.offline.contains_key(server_of(&item.cwd));
    let slug = ui_prs::known_slug(app, &item.project_path).filter(|_| down)?;
    Some(ui_prs::slug_key(slug))
}

fn pr_of<'a>(app: &'a App, row: &CrewRow) -> Option<&'a PrMark> {
    let mark = |item: &SessionIndexItem| {
        let branch = ui_prs::session_branch(item, None);
        let named = offline_repo(app, item).and_then(|repo| ui_prs::pr_for(app, &repo, branch.as_deref()));
        named.or_else(|| ui_prs::pr_for(app, &item.project_path, branch.as_deref()))
    };
    crew::own_pr(row, mark, |id| app.store.session(id))
}

fn read_at(app: &App, row: &CrewRow) -> Option<i64> {
    let named = offline_repo(app, row.item).and_then(|repo| ui_prs::marks_read_at(app, &repo));
    named.or_else(|| ui_prs::marks_read_at(app, &row.item.project_path))
}

/// What a judging says of every bot's tasks beside their stalls.
struct Read {
    /// The repos their pull requests are in.
    repos: BTreeSet<String>,
    /// Where each task asked to mend its own stands now.
    asked: Vec<(String, PrMark)>,
}

/// Keeps their pull requests read, whether the reader is here or not.
fn watch_repos(app: &mut App, repos: BTreeSet<String>) {
    let state = state_mut(app);
    if state.watched == repos {
        return;
    }
    let paths: Vec<String> = repos.iter().cloned().collect();
    state.watched = repos;
    let watch = Watch {
        background: paths.clone(),
        paths,
        listed: Vec::new(),
    };
    ui_prs::watch_as(app, "bot-waiting", watch);
}

fn judge(app: &mut App) -> Read {
    let (now, clock) = (state(app).now, clock(app));
    // Taken out while the store is read, and put back below.
    let mut ready_since = std::mem::take(&mut state_mut(app).ready_since);
    let mut moved_at = std::mem::take(&mut state_mut(app).moved_at);
    let mut by_bot = HashMap::new();
    let asks = fix_asks(&app.prefs);
    let mut read = Read {
        repos: BTreeSet::new(),
        asked: Vec::new(),
    };
    for (bot, chat) in chats(app) {
        let Some((id, earlier)) = chat.split_last() else {
            continue;
        };
        let rows = crew_of(app, id, earlier);
        let server = server_of(&bot.path);
        let connected = server == LOCAL || !app.store.offline.contains_key(server);
        let judged = state(app).cards.of(server).flatten().filter(|_| connected);
        if judged.is_none() {
            for row in &rows {
                let item = row.item;
                if moved_at
                    .get(&item.session_id)
                    .is_none_or(|(at, _)| *at != item.modified)
                {
                    moved_at.insert(item.session_id.clone(), (item.modified.clone(), clock));
                }
            }
        }
        let fresh = |row: &CrewRow| {
            let moved = moved_at.get(&row.item.session_id).map(|(_, at)| *at);
            moved.is_some_and(|moved| read_at(app, row).unwrap_or(0) > moved)
        };
        let mut here = |rows: &[CrewRow]| stalled_tasks(rows, |row| pr_of(app, row), &mut ready_since, now, fresh);
        let crew = match judged {
            Some(judged) => {
                let card = judged.iter().find(|c| c.bot_id == bot.id);
                // A task on a machine too old to send the server its facts is
                // judged here, and nudged from here.
                let known: HashSet<&str> = card.iter().flat_map(|c| &c.judged).map(String::as_str).collect();
                let rest = rows.iter().filter(|r| !known.contains(r.item.session_id.as_str()));
                let local = here(&rest.cloned().collect::<Vec<_>>());
                // What was set aside or settled here while its machine was down
                // is the `machines` job's to hold.
                let mut stalls = server_card(card, &rows, server, &[]);
                stalls.extend(local.iter().cloned());
                stalls.sort_by_key(|s| s.since);
                stalls.retain(on_card);
                Crew {
                    card: stalls,
                    local,
                    fixes: card.map(|c| c.fixes.clone()).unwrap_or_default(),
                }
            }
            None => {
                let local = here(&rows);
                Crew {
                    card: local.iter().filter(|s| on_card(s)).cloned().collect(),
                    local,
                    fixes: Vec::new(),
                }
            }
        };
        let fixing = |id: &str| asks.contains_key(id) || crew.fixes.iter().any(|f| f.session_id == id);
        for row in &rows {
            read.repos.insert(row.item.project_path.clone());
            read.repos.extend(offline_repo(app, row.item));
            let id = &row.item.session_id;
            if let Some(pr) = pr_of(app, row).filter(|_| fixing(id)) {
                read.asked.push((id.clone(), pr.clone()));
            }
        }
        by_bot.insert(bot.id.clone(), crew);
    }
    let state = state_mut(app);
    (state.ready_since, state.moved_at, state.by_bot) = (ready_since, moved_at, by_bot);
    read
}

/// Notes the fixes each server asked for, and drops each whose pull request has
/// moved off it. Here rather than in the Tasks tab, which is on screen for one
/// bot at most.
fn file_fixes(app: &mut App, asked: &[(String, PrMark)]) {
    let fixes: Vec<FixAsk> = state(app).by_bot.values().flat_map(|b| b.fixes.clone()).collect();
    for fix in fixes {
        let ask = to_task::FixAsk {
            pr: fix.pr,
            status: fix.status,
            at: fix.at,
        };
        // One already past goes unwritten, or each judging would write it and
        // take it out again.
        if !asked.iter().any(|(id, pr)| *id == fix.session_id && ask.done(pr)) {
            record_fix_ask(&mut app.prefs, &fix.session_id, ask.pr, &ask.status, ask.at);
        }
    }
    prune_fix_asks(&mut app.prefs, asked.iter().map(|(id, pr)| (id.as_str(), Some(pr))));
}

/// Hands each stall judged here to its bot, once, as a hidden message from the
/// task: a pull request it can mend; a task idle on the reader, which the bot
/// answers or writes the need line of; or one ready to merge.
fn nudge(app: &mut App) {
    let nudged: HashSet<&str> = keys(app, NUDGED).into_iter().collect();
    let state = state(app);
    let now = state.now;
    let due = |s: &&Stall| {
        // A ready one is told even under a need, which a waiting stall wrote and
        // the nudge clears. Only GitHub can say whether a checking one still is.
        (s.kind == Kind::Ready || need_line(s).is_none())
            && !s.checking
            && !nudged.contains(s.key.as_str())
            && !state.sending.contains(&s.key)
            && state.tried.get(&s.key) != Some(&now)
    };
    let due: Vec<Stall> = state
        .by_bot
        .values()
        .flat_map(|b| &b.local)
        .filter(due)
        .cloned()
        .collect();
    for stall in due {
        let state = state_mut(app);
        state.sending.insert(stall.key.clone());
        state.tried.insert(stall.key.clone(), now);
        let number = stall.pr.as_ref().map(|pr| pr.number);
        let args = json!({
            "sessionId": stall.id(),
            "problem": stall.problem.as_ref().map(|(says, _)| says),
            "ready": number.filter(|_| stall.kind == Kind::Ready),
        });
        app.call("nudge_bot", args, move |app, reply, _| {
            let state = state_mut(app);
            state.sending.remove(&stall.key);
            // `false`: nobody will read it yet, so it is tried again. `null` is a
            // server from before it said so: it may have sent it, so it stands as
            // nudged, but only `true` says a fix is under way.
            let Some(sent) = reply.ok().filter(|sent| *sent != Value::Bool(false)) else {
                return;
            };
            state.tried.remove(&stall.key);
            if let (Value::Bool(true), Some((_, word)), Some(pr)) = (sent, &stall.problem, number) {
                let at = clock(app);
                record_fix_ask(&mut app.prefs, stall.id(), pr, word, at);
            }
            keep(app, NUDGED, vec![stall.key], NUDGED_CAP);
        });
    }
}

/// One notice per bot, once new rows land on its card while the window is in the
/// background, saying how many it draws.
fn tell(app: &mut App) {
    let bots: Vec<(String, String, String, bool)> = chats(app)
        .iter()
        .filter_map(|(bot, chat)| {
            let here = server_of(&bot.path) == LOCAL;
            Some((bot.id.clone(), bot.name.clone(), chat.last()?.to_string(), here))
        })
        .collect();
    for (id, name, chat, here) in bots {
        let mut told = std::mem::take(&mut state_mut(app).told);
        let rows = shown(app, &chat);
        let fresh = fresh_stalls(&mut told, &rows);
        let count = rows.len();
        let away = fresh > 0 && !app.window.get().focused;
        let island = json!(rows.iter().map(|s| island_row(s)).collect::<Vec<_>>());
        let state = state_mut(app);
        state.told = told;
        if state.seeded.insert(id) || !away {
            continue;
        }
        let tasks = if count == 1 { "task" } else { "tasks" };
        let body = format!("{count} {tasks} waiting on you");
        // A chat the reader's phone shows is read there.
        app.viewed_elsewhere(&chat.clone(), move |app, held, tx| {
            if !held {
                raise(app, chat, name, body, island, here, tx);
            }
        });
    }
}

/// A row as Dray Island's pill grows into it (`WaitingTask` there). A checking
/// one goes as ready: the island holds this until the next notice, so Checking…
/// there would never turn back into Merge.
fn island_row(s: &Stall) -> Value {
    let item = &s.task.item;
    json!({
        "id": item.session_id,
        "title": item.title,
        "projectPath": item.project_path,
        "modified": item.modified,
        "need": need_line(s),
        "ready": s.kind == Kind::Ready,
        "pr": s.pr,
    })
}

/// Dray Island where it is up, the desktop banner otherwise: a banner twice
/// beats none. `here` is a bot on this machine, all the Linux and Windows
/// island can show.
fn raise(app: &mut App, chat: String, name: String, body: String, rows: Value, here: bool, tx: &mut Tx) {
    let said = body.clone();
    let banner = move |app: &mut App, session: String, tx: &mut Tx| {
        let kind = NoticeKind::Asking;
        let (title, body) = (name, said);
        app.act(
            Action::Banner {
                session,
                kind,
                title,
                body,
            },
            tx,
        );
    };
    let draws = cfg!(target_os = "macos") || here;
    if !draws || app.prefs.bool("ade.islandEnabled") == Some(false) {
        return banner(app, chat, tx);
    }
    app.call("island_running", json!({}), move |app, on, tx| {
        if on != Ok(Value::Bool(true)) {
            return banner(app, chat, tx);
        }
        let args = json!({ "sessionId": chat, "note": body, "rows": rows });
        app.call("island_done", args, move |app, reply, tx| {
            if reply.is_err() {
                banner(app, chat, tx);
            }
        });
    });
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
