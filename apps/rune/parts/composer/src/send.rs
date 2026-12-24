//! What Enter does: a prompt on its way out (`handleSendMsg` in
//! `useSessions.ts`, `sendFromComposer` in `App.tsx`).
//!
//! ```text
//! submit → begin → (was it lost?) → place → enter → wake → upload → check → switch → dispatch
//! ```
//!
//! Each step runs on the UI thread and starts the next from its answer, so a
//! [`Job`] carries all a step needs. Whatever stops one ends in [`failed`].

use std::sync::Arc;

use rune::Tx;
use ui_attachments as files;
use ui_base::cloud::{CLOUD_NOUN, CloudFailure, Error, OnStep, Placed, is_unknown_command, place_task};
use ui_base::dray_core::attachments::Attachment;
use ui_base::dray_core::events::{AgentEvent, ApprovalPolicy, ReplyRef};
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::projects::Project;
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::store::place::{attach_remote, is_no_project, qualify, server_of};
use ui_base::store::time::now_millis;
use ui_base::store::{Chat, LOCAL, Load};
use ui_base::{Action, App, Picks, Start, Value, error_text, json, new_id, set_reply, stance, take_reply};

use crate::line::Line;
use crate::lost::{self, Landed, Lost};
use crate::state::{self, Key, state, words_back};
use crate::{MAX_UPLOAD_BYTES, picks};

/// What the sends on their way out share.
#[derive(Default)]
pub struct Out {
    line: Line<Job>,
    lost: Lost,
}

/// One prompt on its way out.
pub struct Job {
    id: String,
    /// It starts a task.
    new: bool,
    /// A bot's chat moving to another agent, which is a new session in its folder.
    handover: bool,
    /// An existing task moving to another agent, in place.
    moving: bool,
    key: Key,
    text: String,
    files: Vec<Attachment>,
    reply: Option<ReplyRef>,
    picks: Picks,
    harness: Harness,
    stance: ApprovalPolicy,
    cwd: String,
    project: String,
    ran: Ran,
    worktree: bool,
    branch: Option<String>,
    base: Option<String>,
    from_draft: bool,
    /// What names this start, for one whose answer is lost.
    start: String,
    /// The reader's moves when it was made.
    moves: u64,
    /// The row drawn for it before the server has said it back.
    row: String,
    /// Its place on disk while a machine wakes.
    held: Option<String>,
    /// The server has been asked to take it.
    out: bool,
}

/// What made the folder a new task runs in.
#[derive(Clone, Copy, PartialEq)]
enum Ran {
    /// It was there: a checkout, or a bot's folder.
    There,
    /// A machine of its own, with a clone.
    Placed,
    /// A clone on a machine that lacked the project.
    Cloned,
    /// A scratch folder, with no project.
    Scratch,
}

impl Job {
    fn server(&self) -> &str {
        server_of(&self.cwd)
    }

    fn paths(&self) -> Vec<String> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }

    fn words(&self) -> String {
        lost::words_of(&self.text, &self.paths())
    }
}

/// Whether Enter would send what `key`'s composer holds.
pub fn can_send(app: &App, key: &Key) -> bool {
    let session = key.as_deref();
    !app.send_blocked(session)
        && app.send_held(session).is_none()
        && !crate::attach_line::blocks(app, key)
        && (!state::text(app, key).trim().is_empty() || !files::pinned(app, session).is_empty())
}

/// Sends what the box on screen holds. False where there is nothing to send, or
/// something in the way.
pub fn submit(app: &mut App, tx: &mut Tx) -> bool {
    let Some(key) = state::current(app).filter(|key| can_send(app, key)) else {
        return false;
    };
    let pinned = files::files(app, key.as_deref());
    // A file the server would refuse can only fail the send. Its tile says so.
    let server = state::cwd(app, &key).map_or(LOCAL.to_string(), |cwd| server_of(&cwd).into());
    if server != LOCAL && pinned.iter().any(|f| f.size > MAX_UPLOAD_BYTES) {
        return false;
    }
    let text = state::text(app, &key).trim().to_string();
    let sent = Action::Sent {
        session: key.clone(),
        text: text.clone(),
    };
    app.act(sent, tx);
    begin(app, key, text, pinned, true, tx)
}

/// Sends `text` to the session on screen, leaving what is in its box alone.
pub fn prompt(app: &mut App, text: String, tx: &mut Tx) -> bool {
    match state::current(app).filter(|k| k.as_deref().is_some_and(|id| app.store.session(id).is_some())) {
        Some(key) => begin(app, key, text, Vec::new(), false, tx),
        None => false,
    }
}

fn fail(app: &mut App, error: impl Into<String>) -> bool {
    state(app).error = Some(error.into());
    false
}

fn begin(app: &mut App, key: Key, text: String, files: Vec<Attachment>, typed: bool, tx: &mut Tx) -> bool {
    let session = key.as_deref().and_then(|id| app.store.session(id)).cloned();
    let picks = match &session {
        Some(session) => picks::of_session(app, session),
        None => picks::new_task(app),
    };
    let harness = state::harness(app, &key);
    let moving = session.as_ref().is_some_and(|s| s.harness != harness);
    let bot = |app: &App, cwd: &str| app.store.bot_at(cwd).is_some();
    let handover = moving && session.as_ref().is_some_and(|s| bot(app, &s.cwd));
    if moving
        && session
            .as_ref()
            .is_some_and(|s| app.store.status(s) == SessionStatus::InProgress)
    {
        let agent = agent_label(app, harness);
        return fail(
            app,
            format!("Wait for this turn to finish before switching to {agent}."),
        );
    }
    let new = session.is_none() || handover;
    let start = app.part::<Start>().cloned().unwrap_or_default();
    let Some(cwd) = session.as_ref().map(|s| s.cwd.clone()).or(start.project.clone()) else {
        return fail(app, "Attach a project first.");
    };
    if new
        && let Some(remote) = attach_remote(&cwd)
        && ui_prs::github_slug(remote).is_none()
    {
        return fail(app, "Only a GitHub project can be added to another machine.");
    }

    state(app).error = None;
    app.cloud.set_cloud_failure(None);
    let reply = session
        .as_ref()
        .filter(|_| typed)
        .and_then(|s| take_reply(app, &s.session_id));
    let mut job = Job {
        id: session
            .as_ref()
            .filter(|_| !new)
            .map_or_else(new_id, |s| s.session_id.clone()),
        new,
        handover,
        moving: moving && !handover,
        from_draft: start.draft.is_some() && session.is_none(),
        worktree: start.worktree && session.is_none(),
        branch: start.branch.clone().filter(|_| session.is_none()),
        base: start.base.clone(),
        project: session.as_ref().map_or_else(|| cwd.clone(), |s| s.project_path.clone()),
        stance: picks.permission_mode,
        start: String::new(),
        moves: state(app).moves,
        row: format!("{}{}", ui_wire::resync::PROVISIONAL_PREFIX, new_id()),
        ran: Ran::There,
        held: None,
        out: false,
        key,
        text,
        files,
        reply,
        picks,
        harness,
        cwd,
    };
    job.start = start_words(app, &job, session.as_ref());
    let unsure = app.part_mut::<Out>().lost.unsure_start(&job.start).cloned();
    let unsure = unsure.filter(|s| job.new && connected(app, &s.server));
    if let Some(start) = &unsure {
        job.id = start.session.clone();
    }

    if session.is_none() {
        follow(app, &job.cwd, tx);
        // A send is a move like any other: one still out from this page comes
        // back to nothing it left.
        state(app).moves += 1;
        job.moves = state(app).moves;
        // Before the text goes: an open draft closes here, or the clearing
        // would be saved as its prompt.
        app.act(Action::Sending(job.id.clone()), tx);
        state::arrive(app, tx);
    }
    if typed {
        state::emptied(app, &job.key, tx);
        // The page moved from a draft's box to its own, which is as empty.
        files::clear(app, job.key.as_deref(), tx);
    }
    match unsure {
        Some(start) => find(app, job, start, tx),
        None => place(app, job, tx),
    }
    true
}

/// A task in a project other than the filtered one would land outside the list
/// it was started from, so the filter follows it.
fn follow(app: &mut App, cwd: &str, tx: &mut Tx) {
    app.act(Action::Follow(cwd.into()), tx);
}

/// Keyed by repo where there is one: a clone the first try made moves the pick.
fn start_words(app: &App, job: &Job, from: Option<&SessionIndexItem>) -> String {
    let (agent, words) = (job.harness.wire_name(), job.words());
    if let Some(from) = from {
        return format!("{}|{agent}|{words}", from.session_id);
    }
    let remote = remote_of(app, &job.cwd);
    let slug = ui_prs::attach_slug(&job.cwd).or_else(|| ui_prs::github_slug(remote?));
    let repo = slug.unwrap_or(&job.cwd).to_lowercase();
    format!("{}|{repo}|{agent}|{words}", job.server())
}

fn remote_of<'a>(app: &'a App, path: &str) -> Option<&'a str> {
    app.store.projects.iter().find(|p| p.path == path)?.remote.as_deref()
}

fn connected(app: &App, server: &str) -> bool {
    if server == LOCAL {
        app.connected()
    } else {
        app.cloud.server_connected(server)
    }
}

/// Asks after a start whose answer was lost.
fn find(app: &mut App, mut job: Job, start: lost::Start, tx: &mut Tx) {
    let args = json!({ "sessionId": start.session, "turns": 8 });
    let server = start.server.clone();
    let _ = tx;
    app.call_to(Some(&server), "get_session_by_id", args, move |app, reply, tx| {
        let made = match reply {
            Ok(made) => made,
            Err(e) => return turned_back(app, job, Some(error_text(&e)), tx),
        };
        let events = events_of(&made);
        let running = made["status"] == "in_progress";
        match start.read((!made.is_null()).then_some((running, events.as_slice())), now_millis()) {
            Landed::Made => {
                app.part_mut::<Out>().lost.answered(&job.id, None);
                if let Ok(item) = serde_json::from_value::<SessionIndexItem>(made.clone()) {
                    app.store.file(item);
                }
                app.store.land_transcript(&job.id, Ok(made));
                if job.moves == state(app).moves {
                    app.act(Action::Open(job.id.clone()), tx);
                    state::arrive(app, tx);
                }
                ended(app, &mut job, true, tx);
            }
            Landed::Again => place(app, job, tx),
            Landed::Starting => turned_back(app, job, Some(lost::STARTING.into()), tx),
            Landed::Dead => {
                // The page gives its text up under one id, so it takes it back
                // under that one before it goes again under another.
                app.part_mut::<Out>().lost.answered(&job.id, None);
                let here = job.moves == state(app).moves;
                turned_back(app, job, None, tx);
                if here {
                    submit(app, tx);
                }
            }
        }
    });
}

fn events_of(snapshot: &Value) -> Vec<Arc<AgentEvent>> {
    let events = snapshot["events"].as_array().into_iter().flatten();
    events
        .filter_map(|e| serde_json::from_value(e.clone()).ok())
        .map(Arc::new)
        .collect()
}

/// Finds a new task somewhere to run: a machine of its own, a clone, a scratch
/// folder, or the project as it is.
fn place(app: &mut App, mut job: Job, tx: &mut Tx) {
    if !job.new || job.handover {
        return enter(app, job, tx);
    }
    let projects = app.store.projects.clone();
    let path = Some(job.cwd.as_str());
    let boat = app.cloud.boat_target(&projects, path);
    if remote_of(app, &job.cwd).is_some() && (boat.is_some() || app.cloud.on_cloud(&projects, path)) {
        job.held = Some(app.cloud.hold_through_resume(None, &job.text));
        let cloud = app.cloud.clone();
        let step = cloud.clone();
        let on_step: OnStep = Arc::new(move |s| step.set_placing(Some(s)));
        let warm = boat.as_ref().and_then(|b| cloud.take_boat_warm(b, on_step.clone()));
        let noun = match &boat {
            Some(b) => format!("{} machine", cloud.sandbox_label(&b.provider)),
            None => CLOUD_NOUN.into(),
        };
        let io = match &boat {
            Some(b) => cloud.sandbox_io(&b.provider),
            None => cloud.cloud_io(),
        };
        let remote = remote_of(app, &job.cwd).map(String::from);
        let work = async move { place_task(remote.as_deref(), &*io, on_step, &noun, warm).await };
        return app.wait(work, move |app, placed, tx| {
            app.cloud.set_placing(None);
            match placed {
                Ok(Placed { server, path, cloned }) => {
                    merge_projects(app, &server, cloned);
                    job.ran = Ran::Placed;
                    job.worktree = true;
                    job.project = path.clone();
                    job.cwd = path;
                    let_go(app, &mut job);
                    enter(app, job, tx);
                }
                Err(e) => cloud_failed(app, job, None, e.to_string(), tx),
            }
        });
    }
    if attach_remote(&job.cwd).is_some() {
        return clone(app, job, tx);
    }
    if is_no_project(&job.cwd) {
        let server = job.server().to_string();
        let args = json!({ "hint": job.text });
        app.call_to(
            Some(&server.clone()),
            "new_scratch_dir",
            args,
            move |app, reply, tx| match reply {
                Ok(path) => {
                    job.cwd = qualify(path.as_str().unwrap_or_default(), &server);
                    job.project = job.cwd.clone();
                    job.ran = Ran::Scratch;
                    enter(app, job, tx)
                }
                Err(e) => {
                    let e = error_text(&e);
                    let why = match e.contains("unknown command") {
                        true => "Update this server to start a task with no project.".into(),
                        false => e,
                    };
                    turned_back(app, job, Some(why), tx)
                }
            },
        );
        return;
    }
    enter(app, job, tx)
}

/// A machine without the project clones the repo through its own `gh` first. The
/// composer refuses one that can't reach the repo, so a refusal here is only a
/// stale answer.
fn clone(app: &mut App, mut job: Job, tx: &mut Tx) {
    let server = job.server().to_string();
    let slug = ui_prs::attach_slug(&job.cwd).unwrap_or_default().to_string();
    let name = app.cloud.server_name(&server);
    job.held = Some(app.cloud.hold_through_resume(None, &job.text));
    ui_prs::set_cloning(app, Some(job.cwd.clone()));
    let refused = |app: &mut App, job: Job, why: String, tx: &mut Tx| {
        ui_prs::set_cloning(app, None);
        cloud_failed(app, job, None, why, tx);
    };
    ui_prs::ask_repo_access(
        app,
        &server.clone(),
        &slug.clone(),
        false,
        tx,
        move |app, access, tx| {
            if ui_prs::blocks_clone(Some(&access)) {
                return refused(app, job, format!("{name}'s GitHub can't reach {slug}."), tx);
            }
            let args = json!({ "slug": slug });
            app.call_to(
                Some(&server.clone()),
                "clone_github_repo",
                args,
                move |app, reply, tx| {
                    let list = reply.map_err(|e| error_text(&e));
                    let list = list.and_then(|l| serde_json::from_value::<Vec<Project>>(l).map_err(|e| e.to_string()));
                    let list = match list {
                        Ok(list) => list,
                        Err(e) => return refused(app, job, e, tx),
                    };
                    let same = |p: &&Project| {
                        let of = p.remote.as_deref().and_then(ui_prs::github_slug);
                        of.is_some_and(|s| s.eq_ignore_ascii_case(&slug))
                    };
                    let made = list.iter().find(same).map(|p| p.path.clone());
                    merge_projects(app, &server, list);
                    let Some(made) = made else {
                        return refused(
                            app,
                            job,
                            format!("{slug} was cloned on {name} but is not listed there."),
                            tx,
                        );
                    };
                    if app
                        .part::<Start>()
                        .is_some_and(|s| s.project.as_ref() == Some(&job.cwd))
                    {
                        app.act(Action::PickProject(Some(made.clone())), tx);
                    }
                    ui_prs::set_cloning(app, None);
                    job.project = made.clone();
                    job.cwd = made;
                    job.ran = Ran::Cloned;
                    let_go(app, &mut job);
                    enter(app, job, tx);
                },
            );
        },
    );
}

/// One machine's projects as it just listed them, in place of what was held of it.
fn merge_projects(app: &mut App, server: &str, list: Vec<Project>) {
    let held = &mut app.store.projects;
    let at = held
        .iter()
        .position(|p| server_of(&p.path) == server)
        .unwrap_or(held.len());
    held.retain(|p| server_of(&p.path) != server);
    let at = at.min(held.len());
    held.splice(at..at, list);
    app.store.list_version += 1;
}

/// The prompt is drawn and its session reads as working, before the server knows.
fn enter(app: &mut App, mut job: Job, tx: &mut Tx) {
    let bot = app.store.bot_at(&job.cwd).is_some();
    job.worktree &= !bot && job.ran != Ran::Scratch;
    job.stance = match job.new {
        true => stance::stance_for(app, job.harness, job.picks.permission_mode),
        false => stance::task_stance(app, job.harness, job.picks.permission_mode),
    };
    if job.new {
        app.wire().note_session(&job.id, job.server());
        let chat = app.store.open(&job.id);
        chat.load = Load::Ready;
        app.store.file(shell(&job));
    }
    // A session whose transcript was never read has nowhere to draw it.
    let seq = app.store.chats.get(&job.id).map_or(0, Chat::next_seq);
    app.store.sending(&job.id, provisional(&job, seq));
    if job.new && job.moves == state(app).moves {
        app.act(Action::Open(job.id.clone()), tx);
        state::arrive(app, tx);
        job.moves = state(app).moves;
    }
    let session = job.id.clone();
    if let Some(job) = app.part_mut::<Out>().line.join(&session, job) {
        wake(app, job, tx);
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// The prompt's row, till the server says it back.
fn provisional(job: &Job, seq: u64) -> AgentEvent {
    let images = job.files.iter().filter(|f| f.is_image);
    let images: Vec<_> = images
        .map(|f| json!({ "path": f.path, "url": f.preview, "mimeType": f.mime_type }))
        .collect();
    let mut payload = json!({
        "type": "user_message", "text": job.text, "images": images,
        "issues": [], "baseline": null, "queued": false, "from": null, "cwd": null,
    });
    if let Some(reply) = &job.reply {
        payload["replyTo"] = json!(reply);
    }
    let event = json!({
        "id": job.row, "sessionId": job.id, "harness": job.harness, "seq": seq,
        "ts": now(), "turnId": null, "subagent": null, "payload": payload,
    });
    serde_json::from_value(event).expect("an event of our own")
}

/// A new task's row before the server has made one. A machine-made worktree
/// name, a better title and the branch come with its answer.
fn shell(job: &Job) -> SessionIndexItem {
    let title: String = job.text.trim().replace('\n', " ").chars().take(60).collect();
    let branch = job.branch.as_ref().filter(|_| !job.worktree && job.ran == Ran::There);
    let item = json!({
        "sessionId": job.id, "harness": job.harness, "cwd": job.cwd, "projectPath": job.project,
        "branch": branch, "worktreeName": null, "title": title, "model": job.picks.model,
        "effort": job.picks.effort, "permissionMode": job.stance, "fast": job.picks.fast,
        "status": "in_progress", "issues": [], "created": now(), "modified": now(),
        "archived": false, "pinned": false,
    });
    serde_json::from_value(item).expect("a row of our own")
}

/// A stopped sandbox is woken by the send, which goes once that is done.
fn wake(app: &mut App, mut job: Job, tx: &mut Tx) {
    let server = job.server().to_string();
    if server == LOCAL || !app.cloud.asleep_by_id(&server) {
        return upload(app, job, tx);
    }
    if job.held.is_none() {
        let key = (!job.new).then_some(job.id.as_str());
        job.held = Some(app.cloud.hold_through_resume(key, &job.text));
    }
    let resume = app.cloud.resume_boat(&server);
    app.wait(resume, move |app, woke, tx| match woke {
        Ok(()) => upload(app, job, tx),
        Err(e) if app.cloud.is_cloud(&server) => {
            let id = Some(job.id.clone());
            cloud_failed(app, job, id, format!("Couldn't resume its cloud machine: {e}"), tx)
        }
        Err(e) => failed(app, job, Some(e.to_string()), tx),
    });
}

/// An attachment is a path here, which another machine cannot read, so the send
/// names the copy uploaded as it was pinned, and waits for any still on its way.
fn upload(app: &mut App, job: Job, tx: &mut Tx) {
    let server = job.server().to_string();
    if server == LOCAL || job.files.is_empty() {
        let paths = job.paths();
        // One started for a machine this task was on before may still be held.
        if !paths.is_empty() {
            files::forget(app, &paths, tx);
        }
        return check(app, job, paths, tx);
    }
    files::wait_for(app, &job.row, &server, &job.paths());
    let pinned = job.files.clone();
    files::upload_all(app, &server, &pinned, tx, move |app, landed, tx| {
        files::stop_waiting(app, &job.row);
        match landed {
            Ok(paths) => {
                files::forget(app, &job.paths(), tx);
                check(app, job, paths, tx)
            }
            Err(e) => failed(app, job, Some(e), tx),
        }
    });
}

fn queued(app: &App, id: &str) -> Vec<lost::Queued> {
    let all = app.store.queued.get(id).and_then(Value::as_array);
    let text = |q: &Value, key: &str| q[key].as_str().unwrap_or_default().to_string();
    let all = all.into_iter().flatten();
    all.map(|q| (text(q, "id"), text(q, "text"))).collect()
}

/// The same words again after a send with no answer: they may have landed.
fn check(app: &mut App, job: Job, paths: Vec<String>, tx: &mut Tx) {
    let words = job.words();
    if job.new || job.moving || !app.part_mut::<Out>().lost.unsure(&job.id, &words) {
        return switch(app, job, paths, tx);
    }
    let args = json!({ "sessionId": job.id, "turns": 8 });
    let server = job.server().to_string();
    app.call_to(Some(&server), "get_session_by_id", args, move |app, reply, tx| {
        let logged = match reply {
            Ok(snapshot) => events_of(&snapshot),
            Err(e) => return failed(app, job, Some(error_text(&e)), tx),
        };
        let name = |p: &String| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string();
        let names: Vec<_> = job.paths().iter().map(name).collect();
        let waiting = queued(app, &job.id);
        let out = app.part_mut::<Out>();
        if !out.lost.landed(&job.id, &job.text, &names, &waiting, &logged) {
            return switch(app, job, paths, tx);
        }
        out.lost.answered(&job.id, None);
        unsay(app, &job);
        app.store.release(&job.id);
        app.read(ui_base::store::Read::Transcript(job.id.clone()));
        done(app, job, true, tx);
    });
}

/// A task moving to another agent moves ahead of its send, so a server too old
/// to move one refuses here rather than the old agent answering in its name.
fn switch(app: &mut App, job: Job, paths: Vec<String>, tx: &mut Tx) {
    if !job.moving {
        return dispatch(app, job, paths);
    }
    let _ = tx;
    let args = json!({
        "sessionId": job.id, "harness": job.harness, "model": job.picks.model,
        "effort": job.picks.effort, "permissionMode": job.stance, "fast": job.picks.fast,
    });
    let server = job.server().to_string();
    app.call_to(
        Some(&server.clone()),
        "switch_agent",
        args,
        move |app, reply, tx| match reply {
            Ok(_) => dispatch(app, job, paths),
            Err(e) => {
                let e = Error {
                    text: error_text(&e),
                    too_old: None,
                };
                let why = match is_unknown_command(&e) {
                    true => app.cloud.too_old(&server).text,
                    false => e.text,
                };
                failed(app, job, Some(why), tx)
            }
        },
    );
}

fn dispatch(app: &mut App, mut job: Job, paths: Vec<String>) {
    let server = job.server().to_string();
    if job.new {
        let lost = &mut app.part_mut::<Out>().lost;
        lost.starting(job.start.clone(), &server, &job.id, now_millis());
    } else {
        let held = app.store.chats.get(&job.id).into_iter().flat_map(|c| &c.events);
        let held: Vec<_> = held.map(|e| e.id.clone()).collect();
        let waiting = queued(app, &job.id);
        let lost = &mut app.part_mut::<Out>().lost;
        lost.sending(&job.id, job.words(), held, waiting);
    }
    job.out = true;
    let tree = job.new && job.worktree;
    let mut args = json!({
        "sessionId": job.id,
        "prompt": job.text,
        "attachmentPaths": paths,
        "harness": job.harness,
        "model": job.picks.model,
        "effort": job.picks.effort,
        "permissionMode": job.stance,
        "fast": job.picks.fast,
        "cwd": job.cwd,
        // Recorded, not acted on: the picker already checked it out.
        "branch": job.branch.as_ref().filter(|_| job.new && !tree && matches!(job.ran, Ran::There | Ran::Cloned)),
        "useWorktree": tree,
        "worktreeName": null,
        "baseRef": job.base.as_ref().filter(|_| tree && job.ran != Ran::Placed),
        "isNewSession": job.new,
        "device": device(),
        // The reader's own time: a bot is told it, whichever machine it runs on.
        "sentAt": chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        "firstPickShown": true,
    });
    if let Some(reply) = &job.reply {
        args["replyTo"] = json!(reply);
    }
    if job.new && job.from_draft {
        args["fromDraft"] = true.into();
    }
    app.call_to(Some(&server), "send_msg", args, move |app, reply, tx| match reply {
        Ok(outcome) => landed(app, job, outcome, tx),
        Err(e) => failed(app, job, Some(error_text(&e)), tx),
    });
}

fn device() -> Option<&'static str> {
    match std::env::consts::OS {
        "macos" => Some("mac"),
        os @ ("windows" | "linux") => Some(os),
        _ => None,
    }
}

/// The server took it: sent, queued behind the turn that runs, or a task made.
fn landed(app: &mut App, job: Job, mut outcome: Value, tx: &mut Tx) {
    app.part_mut::<Out>().lost.answered(&job.id, None);
    let queued = outcome["queued"].take();
    if let Some(id) = queued["id"].as_str() {
        // The queue draws a row of its own, which `queue_changed` brings.
        unsay(app, &job);
        if !job.files.is_empty() {
            state(app).queued_files.insert(id.into(), job.files.clone());
        }
    }
    let snapshot = outcome["snapshot"].take();
    if snapshot.is_null() {
        let issues = serde_json::from_value(outcome["issues"].take()).unwrap_or_default();
        let (picks, harness, stance, at) = (&job.picks, job.harness, job.stance, now());
        app.store.amend(&job.id, |i| {
            i.issues = Vec::clone(&issues);
            // The agent itself moves on the server's word alone, never on this
            // send's, which it may have answered on another.
            if job.new || i.harness != harness {
                return;
            }
            i.model = serde_json::from_value(json!(picks.model)).unwrap_or(i.model.clone());
            i.effort = serde_json::from_value(picks.effort.clone()).unwrap_or(i.effort);
            (i.permission_mode, i.fast) = (stance, picks.fast);
            i.aside = false;
            i.modified = at.clone();
        });
    } else {
        if let Ok(item) = serde_json::from_value::<SessionIndexItem>(snapshot.clone()) {
            app.store.file(item);
        }
        app.store.land_transcript(&job.id, Ok(snapshot));
    }
    done(app, job, true, tx);
}

fn unsay(app: &mut App, job: &Job) {
    if let Some(chat) = app.store.chats.get_mut(&job.id) {
        chat.unsay(&job.row);
    }
}

/// It never went. What was drawn for it goes, and what was typed comes back.
fn failed(app: &mut App, mut job: Job, why: Option<String>, tx: &mut Tx) {
    if job.out {
        let lost = &mut app.part_mut::<Out>().lost;
        lost.answered(&job.id, why.as_deref());
    }
    let here = job.moves == state(app).moves;
    app.store.release(&job.id);
    unsay(app, &job);
    if job.new {
        let selected = app.nav.session.as_deref() == Some(&job.id);
        app.store.chats.remove(&job.id);
        // The server may have written the row before it failed, and then it stays.
        let id = job.id.clone();
        let server = job.server().to_string();
        let args = json!({ "sessionId": id });
        app.call_to(Some(&server), "session_index_item", args, move |app, reply, _| {
            if reply.is_ok_and(|item| item.is_null()) {
                app.store.unfile(&id);
            }
        });
        if job.handover && selected {
            app.nav.session = None;
            app.nav.page = ui_base::Page::NewTask;
        }
    }
    bring_back(app, &mut job, here, tx);
    if here && let Some(why) = why {
        state(app).error = Some(why);
    }
    done(app, job, false, tx);
}

/// Hands the text, the files and the reply back to the composer they came from,
/// for a reader still at it. The page a new task was written on puts its own
/// text back.
fn bring_back(app: &mut App, job: &mut Job, here: bool, tx: &mut Tx) {
    if job.new && !job.handover {
        ended(app, job, false, tx);
        if here {
            state::arrive(app, tx);
        }
    } else if here && state::text(app, &job.key).is_empty() {
        state::write(app, &job.key.clone(), job.text.clone(), tx);
    }
    if !here {
        return;
    }
    files::restore(app, job.key.as_deref(), std::mem::take(&mut job.files), tx);
    if let (Some(reply), Some(id)) = (job.reply.take(), &job.key)
        && ui_base::reply(app, id).is_none()
    {
        set_reply(app, id, reply);
    }
}

fn ended(app: &mut App, job: &mut Job, made: bool, tx: &mut Tx) {
    let_go(app, job);
    if job.new && !job.handover {
        app.act(Action::SendEnded(job.id.clone(), made), tx);
    }
}

/// A new task that failed before it had a row.
fn turned_back(app: &mut App, mut job: Job, why: Option<String>, tx: &mut Tx) {
    let here = job.moves == state(app).moves;
    bring_back(app, &mut job, here, tx);
    if here && let Some(why) = why {
        state(app).error = Some(why);
    }
}

/// A machine that would not start, wake or clone has a notice of its own.
fn cloud_failed(app: &mut App, job: Job, session: Option<String>, message: String, tx: &mut Tx) {
    let failure = CloudFailure {
        session_id: session.clone(),
        message,
    };
    if session.is_none() || job.moves == state(app).moves {
        app.cloud.set_cloud_failure(Some(failure));
    }
    match session {
        None => turned_back(app, job, None, tx),
        Some(_) => failed(app, job, None, tx),
    }
}

fn let_go(app: &mut App, job: &mut Job) {
    if let Some(held) = job.held.take() {
        app.cloud.let_go(&held);
    }
}

/// Lets the next send to this session go, or tells it there is none to go to.
fn done(app: &mut App, mut job: Job, sent: bool, tx: &mut Tx) {
    let has_task = sent || !job.new;
    if sent {
        ended(app, &mut job, true, tx);
    }
    let_go(app, &mut job);
    while let Some(next) = app.part_mut::<Out>().line.leave(&job.id) {
        if has_task {
            return wake(app, next, tx);
        }
        // Behind the prompt that failed, which is already back in its box.
        unsay(app, &next);
        words_back(app, &next.text, tx);
        files::restore(app, None, next.files, tx);
    }
}

/// Takes back the newest prompt still waiting on a turn, into the box.
pub fn take_back(app: &mut App, id: String) {
    let moves = state(app).moves;
    let drawn: Vec<String> = queued(app, &id).into_iter().map(|q| q.0).collect();
    let args = json!({ "sessionId": id });
    app.call("cancel_queued", args, move |app, reply, tx| {
        let taken = match reply {
            Ok(taken) => taken,
            Err(e) => {
                if moves == state(app).moves {
                    state(app).error = Some(error_text(&e));
                }
                return;
            }
        };
        let Some(own) = taken["id"].as_str() else {
            // Rows the server no longer holds, whose Esc would do nothing for
            // ever. Only those drawn at the press: one queued since is held.
            return drop_queued(app, &id, &drawn);
        };
        drop_queued(app, &id, &[own.to_string()]);
        if let Some(pinned) = state(app).queued_files.remove(own) {
            let paths: Vec<_> = pinned.iter().map(|f| f.path.clone()).collect();
            files::forget(app, &paths, tx);
            files::restore(app, Some(&id), pinned, tx);
        }
        let words = taken["text"].as_str().unwrap_or_default();
        let key = Some(id);
        let text = match state::text(app, &key) {
            "" => words.to_string(),
            there => format!("{there}\n{words}"),
        };
        if state::current(app).as_ref() == Some(&key) {
            state::focus(app, tx);
        }
        state::write(app, &key, text, tx);
    });
}

fn drop_queued(app: &mut App, id: &str, gone: &[String]) {
    let Some(all) = app.store.queued.get_mut(id).and_then(Value::as_array_mut) else {
        return;
    };
    all.retain(|q| !gone.iter().any(|g| q["id"] == g.as_str()));
    if all.is_empty() {
        app.store.queued.remove(id);
    }
    if let Some(chat) = app.store.chats.get_mut(id) {
        chat.version += 1;
    }
}

/// Stop: the turn alone. What it left running goes on.
pub fn stop(app: &mut App, id: String) {
    let moves = state(app).moves;
    app.call("interrupt_session", json!({ "sessionId": id }), move |app, reply, _| {
        if let Err(e) = reply
            && moves == state(app).moves
        {
            state(app).error = Some(error_text(&e));
        }
    });
}

/// What copy calls an agent.
fn agent_label(app: &App, harness: Harness) -> String {
    let mut agents = app.store.agents.iter().flatten();
    let named = agents.find(|a| a.harness == harness && a.acp.is_some());
    named.map_or_else(|| harness.label().to_string(), |a| a.label.clone())
}
