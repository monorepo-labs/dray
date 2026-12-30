//! Starting a task from an issue, or handing the issue to a bot (`startIssueTask`,
//! `sendIssueToBot` and `makeCheckout` in `App.tsx`, `lostSends.ts`).

use std::collections::HashMap;
use std::time::Duration;

use dray_core::bots::Bot;
use dray_core::harness::Harness;
use dray_core::issues::IssueRef;
use dray_core::models::Model;
use dray_core::projects::Project;
use dray_core::store::{SessionIndexItem, SessionStatus};
use rune::{TextEdit, Tx};
use ui_base::new_task::{Machines, TaskPicks, last_task_picks, models_of, new_task_args, repo_machines, usable_pick};
use ui_base::servers::LOCAL;
use ui_base::store::time::now_millis;
use ui_base::store::{server_of_path, unreached};
use ui_base::{Action, App, ModelPick, Value, dray_core, error_text, json, new_id};
use ui_issues::{IssueName, data, tracker_id};

use crate::issue_start::{issue_prompt, issue_remote, issue_slug, project_for, tasks_for};
use crate::page::clear;

const LAST_BOT: &str = "dray.issueSendBot";
pub const LAST_MODE: &str = "dray.prStartMode";
/// A checkout still to be made: cloned into `~/dray` as the task starts.
const CLONE: &str = "/~/dray/";
/// How long a session with no prompt in its log may still be starting.
const STARTING_MS: i64 = 60_000;

/// One action's progress, and its outcome for a few seconds after.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Busy,
    Done(String),
    Failed(String),
}

/// The repository a start is cloning, and where.
pub struct Cloning {
    pub slug: String,
    on: String,
    /// git's own line, empty before its first.
    pub said: String,
}

/// The box at the pane's foot, for one issue.
#[derive(Default)]
pub struct Composer {
    /// Which opening of the box this is, so an old one's answer can't land in it.
    id: u64,
    pub identifier: String,
    pub note: TextEdit,
    pub picks: Option<TaskPicks>,
    pub place: Option<String>,
    /// The server that is on, whose models the pick is from.
    pub server: String,
    pub starting: bool,
    pub cloning: Option<Cloning>,
    pub said: Option<(String, bool)>,
    serial: u64,
}

/// The last start, until its server answers it.
#[derive(Clone)]
struct Sent {
    words: String,
    session: String,
    server: String,
    at: i64,
    /// Still unanswered.
    out: bool,
    /// The link dropped after it went, so it may have landed all the same.
    unsure: bool,
}

#[derive(Default)]
pub struct Start {
    /// What each row's two buttons are doing, by the issue and which button.
    acts: HashMap<(String, Button), (Act, u64)>,
    serial: u64,
    pub composer: Composer,
    sent: Option<Sent>,
    /// Counts connections, to tell a refusal from a link that dropped.
    links: u64,
    /// What each agent can run on each server, for the pickers.
    pub models: HashMap<(String, Harness), Vec<Model>>,
}

impl Start {
    /// What `harness` can run where the composer's task would start.
    pub fn models_of(&self, harness: Harness) -> Option<&Vec<Model>> {
        self.models.get(&(self.composer.server.clone(), harness))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Task,
    Bot,
}

type Done = Box<dyn FnOnce(&mut App, Result<(), String>, &mut Tx) + Send>;

pub fn start(app: &App) -> &Start {
    app.part::<Start>().expect("made in init")
}

/// Where a GitHub or GitLab issue's task can run. `None` for a Linear issue,
/// which names no repository, so the reader picks a project.
pub fn machines_for(app: &App, issue: &IssueRef) -> Option<Machines> {
    let remote = issue_remote(issue)?;
    let checkout = |real: &[Project], clones: &[Project]| {
        let place = project_for(real, issue).or(clones.first());
        place.map(|p| p.path.clone())
    };
    Some(repo_machines(app, &remote, |_| false, checkout))
}

pub fn is_clone(path: &str) -> bool {
    path.contains(CLONE)
}

/// The bot Send to bot names: the last one anything here was sent to.
pub fn last_bot(app: &App) -> Option<&Bot> {
    let bots = app.bots_here();
    let last = app.prefs.str(LAST_BOT);
    let last = bots.iter().find(|b| Some(b.id.as_str()) == last);
    last.or(bots.first()).copied()
}

/// Tasks linked to an issue, newest first. A bot's own chat can link the issue
/// it was sent; its task is the work.
pub fn tasks<'a>(app: &'a App, issue: &IssueRef) -> Vec<&'a SessionIndexItem> {
    let store = &app.store;
    let all = store.sessions.iter().chain(store.settled.iter().flatten());
    let mut tasks = tasks_for(data(app).plugins(), all, issue);
    tasks.retain(|t| store.bot_at(&t.cwd).is_none());
    tasks
}

/// Opens a task: a bot's as a tab in that bot's row, any other on its own.
pub fn opening(app: &App, task: &SessionIndexItem) -> Action {
    let id = task.session_id.clone();
    match bot_of(app, task) {
        Some(_) => Action::OpenTask { id, alone: false },
        None => Action::Open(id),
    }
}

/// The bot a task is one of, up through whoever started it.
pub fn bot_of<'a>(app: &'a App, task: &SessionIndexItem) -> Option<&'a Bot> {
    let store = &app.store;
    let find = |id: &str| {
        let mut all = store.sessions.iter().chain(store.settled.iter().flatten());
        all.find(|i| i.session_id == id)
    };
    task.parent_session_id.as_ref()?;
    let mut at = find(&task.session_id);
    for _ in 0..8 {
        let item = at?;
        if let Some(bot) = store.bot_at(&item.cwd) {
            return Some(bot);
        }
        // A settled or deleted parent is not held: the adoption bridges it.
        let up = |id: &Option<String>| id.as_deref().and_then(find);
        at = up(&item.parent_session_id).or_else(|| up(&item.adopted_by));
    }
    None
}

/// A task's state in a word.
pub fn status_of(app: &App, task: &SessionIndexItem) -> &'static str {
    if task.archived {
        return "Settled";
    }
    if app.store.asking(&task.session_id) {
        return "Waiting on you";
    }
    match app.store.status(task) {
        SessionStatus::InProgress => "Working",
        SessionStatus::Completed => "Done",
        _ => "Idle",
    }
}

pub fn act_of<'a>(app: &'a App, identifier: &str, button: Button) -> Option<&'a Act> {
    let key = (identifier.to_string(), button);
    start(app).acts.get(&key).map(|(act, _)| act)
}

fn set_act(app: &mut App, identifier: &str, button: Button, act: Act) {
    let wait = match act {
        Act::Busy => None,
        Act::Done(_) => Some(Duration::from_millis(2500)),
        Act::Failed(_) => Some(Duration::from_millis(6000)),
    };
    let state = app.part_mut::<Start>();
    state.serial += 1;
    let serial = state.serial;
    let key = (identifier.to_string(), button);
    state.acts.insert(key.clone(), (act, serial));
    if let Some(wait) = wait {
        later(app, wait, move |app| {
            let acts = &mut app.part_mut::<Start>().acts;
            if acts.get(&key).is_some_and(|(_, at)| *at == serial) {
                acts.remove(&key);
            }
        });
    }
}

fn outcome(identifier: String, button: Button, said: String) -> Done {
    Box::new(move |app, result, _| {
        let act = match result {
            Ok(()) => Act::Done(said),
            Err(why) => Act::Failed(why),
        };
        set_act(app, &identifier, button, act);
    })
}

/// Start task on a row: the issue's own checkout, on the last settings.
pub fn quick_start(app: &mut App, issue: IssueRef, tx: &mut Tx) {
    set_act(app, &issue.identifier, Button::Task, Act::Busy);
    let done = outcome(issue.identifier.clone(), Button::Task, "Started".into());
    let run = Run {
        picks: last_task_picks(app),
        note: String::new(),
        issue,
        composer: None,
        done,
    };
    begin(app, run, None, tx);
}

/// Send to bot on a row.
pub fn quick_send(app: &mut App, issue: IssueRef, bot: &str) {
    let Some(name) = remember_bot(app, bot) else { return };
    set_act(app, &issue.identifier, Button::Bot, Act::Busy);
    let done = outcome(issue.identifier.clone(), Button::Bot, format!("Sent to {name}"));
    send_to_bot(app, issue, bot, "", done);
}

fn remember_bot(app: &mut App, bot: &str) -> Option<String> {
    let name = app.store.bots.iter().find(|b| b.id == bot)?.name.clone();
    app.prefs.set(LAST_BOT, bot);
    Some(name)
}

/// The bot is told in a hidden prompt, with the reader's note, and starts it once free.
fn send_to_bot(app: &mut App, issue: IssueRef, bot: &str, note: &str, done: Done) {
    let note = Some(note.trim()).filter(|n| !n.is_empty());
    let home = app.store.bots.iter().find(|b| b.id == bot);
    let server = home.map_or(LOCAL, |b| server_of_path(&b.path)).to_string();
    let issue = json!({
        "tracker": tracker_id(issue.tracker), "id": issue.id, "identifier": issue.identifier,
        "title": issue.title, "url": issue.url,
    });
    let args = json!({ "botId": bot, "issue": issue, "note": note });
    let name = app.cloud.server_name(&server);
    app.call_to(Some(&server), "send_issue_to_bot", args, move |app, reply, tx| {
        let said = |e: Value| match error_text(&e) {
            old if old.contains("unknown command") => format!("{name} needs an update"),
            said => said,
        };
        done(app, reply.map(drop).map_err(said), tx);
    });
}

/// Opens the pane's box on `issue`, unless it is open there already.
pub fn compose(app: &mut App, issue: &IssueRef) {
    if start(app).composer.identifier == issue.identifier {
        return;
    }
    let picks = last_task_picks(app);
    let harness = picks.on.harness;
    shut(app);
    let server = place(app, issue).map_or(LOCAL.into(), |p| server_of_path(&p).to_string());
    let state = app.part_mut::<Start>();
    state.composer.server = server.clone();
    state.composer.identifier = issue.identifier.clone();
    state.composer.picks = Some(picks);
    // An old list may lack the model last picked, and would put another in its place.
    state.models.remove(&(server, harness));
    read_models(app, harness);
}

/// The pane went, and the note, the picks and any error in its box with it.
pub fn shut(app: &mut App) {
    let state = app.part_mut::<Start>();
    state.serial += 1;
    state.composer = Composer {
        id: state.serial,
        ..Composer::default()
    };
}

/// The box a start was made from, while it is still open.
fn opened(app: &mut App, id: u64) -> Option<&mut Composer> {
    let composer = &mut app.part_mut::<Start>().composer;
    (composer.id == id).then_some(composer)
}

/// What `harness` can run, and the composer's pick mended against it.
fn read_models(app: &mut App, harness: Harness) {
    let server = start(app).composer.server.clone();
    app.call_to(
        Some(&server.clone()),
        "list_models",
        json!({ "harness": harness }),
        move |app, reply, _| {
            let models = models_of(reply.ok());
            if !models.is_empty() {
                let state = app.part_mut::<Start>();
                state.models.insert((server, harness), models);
                mend(state);
            }
        },
    );
}

fn mend(state: &mut Start) {
    let server = state.composer.server.clone();
    let Some(picks) = &mut state.composer.picks else { return };
    if let Some(models) = state.models.get(&(server, picks.on.harness)) {
        picks.on = usable_pick(picks.on.clone(), models);
    }
}

/// The composer's agent and model, as its picker answers.
pub fn pick_model(app: &mut App, pick: ModelPick) {
    let state = app.part_mut::<Start>();
    let Some(picks) = &mut state.composer.picks else { return };
    let harness = pick.harness;
    picks.on = pick;
    // The picker keeps its own list, and Refresh there may have found a model
    // this one lacks.
    read_models(app, harness);
}

/// A machine or a checkout came or went, and with it where the composer's task
/// would run.
pub fn models_moved(app: &mut App) {
    let Some(issue) = ui_issues::data(app).picked().cloned() else {
        return;
    };
    let server = place(app, &issue).map_or(LOCAL.into(), |p| server_of_path(&p).to_string());
    let composer = &mut app.part_mut::<Start>().composer;
    let Some(harness) = composer.picks.as_ref().map(|p| p.on.harness) else {
        return;
    };
    if composer.server != server {
        composer.server = server;
        read_models(app, harness);
    }
}

/// The composer's project, whose machine may run other models.
pub fn pick_place(app: &mut App, path: String) {
    let composer = &mut app.part_mut::<Start>().composer;
    composer.server = server_of_path(&path).into();
    composer.place = Some(path);
    if let Some(harness) = composer.picks.as_ref().map(|p| p.on.harness) {
        read_models(app, harness);
    }
}

/// Where the composer's task would run.
pub fn place(app: &App, issue: &IssueRef) -> Option<String> {
    let picked = &start(app).composer.place;
    match machines_for(app, issue) {
        Some(m) => Some(m.pick(picked.as_deref()).to_string()).filter(|p| !p.is_empty()),
        None => picked.clone(),
    }
}

/// The composer's send: to `bot`, or as a task of its own.
pub fn submit(app: &mut App, issue: IssueRef, bot: Option<String>, tx: &mut Tx) {
    if start(app).composer.starting {
        return;
    }
    let place = place(app, &issue);
    if bot.is_none() && place.is_none() {
        return;
    }
    let name = bot.as_deref().and_then(|b| remember_bot(app, b));
    let composer = &mut app.part_mut::<Start>().composer;
    composer.starting = true;
    composer.said = None;
    composer.serial += 1;
    let (id, note, picks) = (composer.id, composer.note.text.clone(), composer.picks.clone());
    let said = name.map_or("Task started.".into(), |name| format!("Sent to {name}."));
    let done: Done = Box::new(move |app, result, _| {
        let Some(composer) = opened(app, id) else { return };
        composer.starting = false;
        composer.cloning = None;
        if let Err(why) = result {
            composer.said = Some((why, true));
            return;
        }
        clear(&mut composer.note);
        composer.said = Some((said, false));
        let serial = composer.serial;
        later(app, Duration::from_secs(3), move |app| {
            if let Some(composer) = opened(app, id).filter(|c| c.serial == serial) {
                composer.said = None;
            }
        });
    });
    match bot {
        Some(bot) => send_to_bot(app, issue, &bot, &note, done),
        None => {
            let run = Run {
                picks: picks.unwrap_or_else(|| last_task_picks(app)),
                note,
                issue,
                composer: Some(id),
                done,
            };
            begin(app, run, place, tx);
        }
    }
}

/// git's progress while the composer's clone runs.
pub fn clone_progress(app: &mut App, payload: &Value) {
    let line = payload["line"].as_str().unwrap_or_default();
    let from = app.machines.from().to_string();
    // "Cloning into '<staging path>'" names a folder the reader never sees.
    if let Some(cloning) = &mut app.part_mut::<Start>().composer.cloning
        && payload["slug"] == cloning.slug.as_str()
        && cloning.on == from
        && !line.starts_with("Cloning into")
    {
        cloning.said = line.into();
    }
}

/// Starts a task in `place`, else in the issue's own checkout, cloned if need be.
fn begin(app: &mut App, run: Run, place: Option<String>, tx: &mut Tx) {
    let Some(place) = place.or_else(|| machines_for(app, &run.issue).map(|m| m.initial)) else {
        return (run.done)(app, Err("Pick a project for this issue first.".into()), tx);
    };
    let clone = Some(&place).filter(|p| is_clone(p));
    let (Some(_), Some(slug), Some(remote)) = (clone, issue_slug(&run.issue), issue_remote(&run.issue)) else {
        return in_checkout(app, run, place);
    };
    let shows = run.composer;
    let on = server_of_path(&place).to_string();
    if let Some(composer) = shows.and_then(|id| opened(app, id)) {
        composer.cloning = Some(Cloning {
            slug: slug.clone(),
            on: on.clone(),
            said: String::new(),
        });
    }
    let before: Vec<String> = app.store.projects.iter().map(|p| p.path.clone()).collect();
    app.call_to(
        Some(&on.clone()),
        "clone_github_repo",
        json!({ "slug": slug }),
        move |app, reply, tx| {
            if let Some(composer) = shows.and_then(|id| opened(app, id)) {
                composer.cloning = None;
            }
            let list = match reply {
                Ok(list) => list,
                Err(e) => {
                    let why = format!("Could not clone {slug} into ~/dray: {}", error_text(&e));
                    return (run.done)(app, Err(why), tx);
                }
            };
            app.land_projects(&on, list);
            // Never by folder name: two checkouts can share one.
            let ours = |p: &&Project| p.remote.as_ref() == Some(&remote) && server_of_path(&p.path) == on;
            let made = app.store.projects.iter().filter(ours);
            let new = made.clone().find(|p| !before.contains(&p.path));
            match new.or(made.clone().next()).map(|p| p.path.clone()) {
                Some(path) => in_checkout(app, run, path),
                None => {
                    let why = "The checkout was made but is not in the project list.";
                    (run.done)(app, Err(why.into()), tx);
                }
            }
        },
    );
}

struct Run {
    issue: IssueRef,
    note: String,
    picks: TaskPicks,
    /// The box it was started from, which shows a clone's progress.
    composer: Option<u64>,
    done: Done,
}

fn in_checkout(app: &mut App, run: Run, path: String) {
    let name = IssueName::from(&run.issue);
    // One that can't be read still starts, on its title and link alone.
    ui_issues::read_issue_detail(app, name, move |app, detail, _| {
        let body = detail.ok().and_then(|d| d.description.clone());
        let harness = run.picks.on.harness;
        // Mended against the models of the machine it runs on.
        let server = server_of_path(&path).to_string();
        app.call_to(
            Some(&server),
            "list_models",
            json!({ "harness": harness }),
            move |app, reply, tx| {
                let on = usable_pick(run.picks.on.clone(), &models_of(reply.ok()));
                let (issue, agent) = (&run.issue, harness.wire_name());
                let words = [tracker_id(issue.tracker), &issue.identifier, &path, &agent, &run.note].join("|");
                let prompt = issue_prompt(issue, body.as_deref(), &run.note);
                let mut args = new_task_args(&run.picks, &on, &path, prompt);
                args["issueIds"] = json!([issue.identifier]);
                start_once(app, words, args, run.done, tx);
            },
        );
    });
}

/// Runs `f` on the UI thread after `wait`. Never in a snapshot, whose clock stands still.
fn later(app: &App, wait: Duration, f: impl FnOnce(&mut App) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(move |app, _| f(app));
    });
}

/// Sends a start, unless the last one was these words, went unanswered and
/// landed: then that one's session is the answer (#2494).
fn start_once(app: &mut App, words: String, args: Value, done: Done, _: &mut Tx) {
    let unsure = |s: &Sent| match s.server == LOCAL {
        true => s.out || s.unsure || !app.connected(),
        false => app.machines.servers.connected(&s.server),
    };
    let last = start(app).sent.clone().filter(|s| s.words == words && unsure(s));
    let Some(last) = last else {
        return send_start(app, words, new_id(), args, done);
    };
    let ask = json!({ "sessionId": last.session, "turns": 8 });
    let server = last.server.clone();
    app.call_to(Some(&server), "get_session_by_id", ask, move |app, reply, tx| {
        let made = match reply {
            Ok(made) => made,
            Err(e) => return done(app, Err(error_text(&e)), tx),
        };
        // The row alone proves nothing, written before the agent starts: only the log does.
        let prompted = |e: &Value| e["payload"]["type"] == "user_message";
        if made.is_null() {
            // The server answers a second start of one id with the first's session.
            send_start(app, words, last.session, args, done);
        } else if made["events"].as_array().is_some_and(|all| all.iter().any(prompted)) {
            forget(app, &last.session);
            done(app, Ok(()), tx);
        } else if made["status"] == "in_progress" || now_millis() - last.at < STARTING_MS {
            let why = "The task is still starting. Try again in a moment.";
            done(app, Err(why.into()), tx);
        } else {
            send_start(app, words, new_id(), args, done);
        }
    });
}

fn send_start(app: &mut App, words: String, session: String, mut args: Value, done: Done) {
    args["sessionId"] = json!(session);
    app.part_mut::<Start>().sent = Some(Sent {
        words,
        session: session.clone(),
        server: server_of_path(args["cwd"].as_str().unwrap_or_default()).into(),
        at: now_millis(),
        out: true,
        unsure: false,
    });
    app.call("send_msg", args, move |app, reply, tx| {
        match &reply {
            Ok(_) => forget(app, &session),
            Err(e) => refused(app, session, &error_text(e)),
        }
        done(app, reply.map(drop).map_err(|e| error_text(&e)), tx);
    });
}

fn forget(app: &mut App, session: &str) {
    app.part_mut::<Start>().sent.take_if(|s| s.session == session);
}

/// A refusal is an answer, so trying again is a new start. This machine's
/// dropped link fails a call the same way, and says it is down only after, hence
/// the wait; another's says so itself.
fn refused(app: &mut App, session: String, error: &str) {
    let sent = &mut app.part_mut::<Start>().sent;
    let Some(own) = sent.as_mut().filter(|s| s.session == session) else {
        return;
    };
    if own.server != LOCAL {
        if !unreached(error) {
            *sent = None;
        }
        return;
    }
    own.out = false;
    let links = start(app).links;
    later(app, Duration::from_millis(500), move |app| {
        if app.connected() && start(app).links == links {
            forget(app, &session);
        }
    });
}

/// The link is back: a start still unanswered may have landed before it dropped.
pub fn reconnected(app: &mut App) {
    let state = app.part_mut::<Start>();
    state.links += 1;
    if let Some(sent) = &mut state.sent {
        sent.unsure = true;
    }
}
