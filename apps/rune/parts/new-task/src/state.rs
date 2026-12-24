//! What the next task starts with, and everything that moves it: the
//! new-task half of `hooks/useSessions.ts` and `App.tsx`.

use std::collections::HashMap;

use rune::{TextEdit, Tx};
use ui_base::dray_core::git::BranchList;
use ui_base::store::time::now_millis;
use ui_base::{Action, App, Page, PanelTab, Picks, Reply, Start, Value, View, draft_key, error_text, json, new_id};

use crate::drafts::{Draft, Drafts, Job, Source};
use crate::groups;
use crate::machines::{self, Machines};
use crate::paths::{attach_remote, github_slug, is_projectless, is_stand_in, no_project, server_of};
use crate::prewarm::{Ask, Machine, Prewarm, Warm};

const PREFS: &str = "ade.composerPrefs";
/// How long ⌘S inside a draft lights the "Changes auto-saved" hint.
const NUDGE_MS: i64 = 2_500;

#[derive(Default)]
pub struct State {
    pub machines: Machines,
    pub drafts: Drafts,
    /// What the worktree branch menu is filtered by.
    pub filter: TextEdit,
    warm: Prewarm,
    /// Each composer's text, as it was last told. `None` is the new task's.
    text: HashMap<Option<String>, String>,
    /// The new-task composer is what a pick or a keystroke belongs to.
    composing: bool,
    /// The worktree branch picked, held with its project so it never follows
    /// the reader to another.
    base: (Option<String>, Option<String>),
    /// The sends out from a draft, by the id each named. Two can be: placing a
    /// machine or cloning takes minutes.
    sending: HashMap<String, Sending>,
    /// Moves with every way of leaving the composer, so a failed send puts its
    /// text back only where the reader still is.
    moves: u64,
    nudged_until: Option<i64>,
    /// The earliest wake already on its way.
    armed: Option<i64>,
}

struct Sending {
    draft: String,
    prompt: String,
    moves: u64,
}

pub fn of(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

pub fn start(app: &App) -> &Start {
    app.part::<Start>().expect("made in init")
}

fn state(app: &mut App) -> &mut State {
    app.part_mut()
}

fn begun(app: &mut App) -> &mut Start {
    app.part_mut()
}

/// Before the first frame.
pub fn init(app: &mut App) {
    state(app).composing = true;
    begun(app).worktree = pref(app, "useWorktree") == true;
}

/// The link came up: everything a server holds is read again.
pub fn connected(app: &mut App) {
    read_projects(app, true);
    machines::refresh(app, settle);
    state(app).drafts.reload();
    pump(app);
}

/// Read here as well as by the store, whose own read says nothing when it lands,
/// and raises what went wrong. `pick` lands on the last project where none is
/// picked; an import attaching some never moves the composer.
fn read_projects(app: &mut App, pick: bool) {
    app.call("list_projects", json!({}), move |app, reply, _| {
        if let Ok(list) = reply {
            app.store.land_projects(list);
            if pick && start(app).project.is_none() {
                let last = groups::last_selected(&app.store.projects).map(|p| p.path.clone());
                point_at(app, last);
            }
            settle(app);
        }
    });
}

pub fn event(app: &mut App, name: &str) {
    match name {
        "projects_changed" => read_projects(app, false),
        "drafts_changed" => {
            state(app).drafts.reload();
            settle(app);
        }
        "plugins_changed" => machines::refresh(app, settle),
        _ => {}
    }
}

/// Brings what follows from the rest back in step: React's effects. Runs after
/// anything that could move them.
pub fn settle(app: &mut App) {
    match app.nav.page {
        Page::NewTask => state(app).composing = true,
        Page::Task => state(app).composing = false,
        _ => {}
    }
    if vanished(app) {
        let first = app.store.projects.first().map(|p| p.path.clone());
        select(app, first);
    }
    let held = of(app);
    let base = held.base.1.clone().filter(|_| held.base.0 == start(app).project);
    let sandbox = sandbox_of(app);
    let start = begun(app);
    start.base = base;
    start.sandbox = sandbox;
    if let Some(id) = start.draft.clone() {
        match of(app).drafts.get(&id) {
            Some(_) => autosave_picks(app, &id),
            None => begun(app).draft = None,
        }
    }
    let rows = of(app).drafts.rows().to_vec();
    begun(app).drafts = rows;
    let next = to_warm(app);
    let asks = state(app).warm.set_picks(next, now_millis());
    warm(app, asks);
    pump(app);
    arm(app);
}

/// Whether the picked project was detached, here or by another client. A bot's
/// folder is no project, and neither is No project.
fn vanished(app: &App) -> bool {
    let Some(path) = &start(app).project else { return false };
    let projects = &app.store.projects;
    let held = match attach_remote(path) {
        Some(_) => !groups::checkouts_of(projects, path).is_empty(),
        None => projects.iter().any(|p| p.path == *path),
    };
    !held && !is_projectless(path) && app.store.bot_at(path).is_none()
}

/// The account the task gets a machine of its own on: picked for its project,
/// on GitHub, and still connected.
fn sandbox_of(app: &App) -> Option<String> {
    let path = start(app).project.as_deref()?;
    let project = app.store.projects.iter().find(|p| p.path == path)?;
    github_slug(project.remote.as_deref())?;
    let id = machines::picked(&app.prefs, groups::key(project))?;
    of(app).machines.account(&id).is_some().then_some(id)
}

/// Picks the project the next task runs in. A scratch folder is one task's, so
/// picking where one ran picks No project on its machine.
pub fn select(app: &mut App, path: Option<String>) {
    let path = match path {
        Some(path) if is_projectless(&path) => return point_at(app, Some(no_project(server_of(&path)))),
        // A bot's first chat runs in its folder, which is no project to come back to.
        Some(path) if app.store.bot_at(&path).is_some() => return point_at(app, Some(path)),
        path => path,
    };
    point_at(app, path.clone());
    // A machine without the project yet has nothing to stamp until it clones.
    let Some(path) = path.filter(|p| attach_remote(p).is_none()) else {
        return;
    };
    // Held here too: this is what picks a project's machine next time, and the
    // list is only read again on connect.
    if let Some(project) = app.store.projects.iter_mut().find(|p| p.path == path) {
        project.last_selected = iso_now();
    }
    // Losing the remembered pick costs one menu at the next launch.
    app.call("set_last_selected_project", json!({ "path": path }), |_, _, _| {});
}

fn point_at(app: &mut App, path: Option<String>) {
    if start(app).project == path {
        return;
    }
    begun(app).project = path;
    read_branches(app);
}

/// Branches change outside the app, so they are read for each project picked.
fn read_branches(app: &mut App) {
    let Some(cwd) = start(app).project.clone().filter(|p| !is_stand_in(p)) else {
        let start = begun(app);
        (start.branches, start.branch) = (None, None);
        return;
    };
    app.call("list_branches", json!({ "cwd": cwd }), move |app, reply, tx| {
        // A slower repo's answer must not land on the project picked since.
        if start(app).project.as_ref() != Some(&cwd) {
            return;
        }
        match branch_list(reply) {
            Ok(list) => take_branches(app, list),
            Err(e) => {
                let start = begun(app);
                (start.branches, start.branch) = (None, None);
                say(app, &e, tx);
            }
        }
        settle(app);
    });
}

/// Read again as the worktree picker opens: a task started since may have made
/// a remote-only branch local, or the reader fetched.
pub fn refresh_branches(app: &mut App) {
    let Some(cwd) = start(app).project.clone().filter(|p| !is_stand_in(p)) else {
        return;
    };
    app.call("list_branches", json!({ "cwd": cwd }), move |app, reply, _| {
        if let Ok(list) = branch_list(reply)
            && start(app).project.as_ref() == Some(&cwd)
        {
            begun(app).branches = Some(list);
        }
    });
}

/// Checks a branch out for real, so the picker is the only thing that moves the
/// tree. A clean one switches silently; a dirty one waits on the reader.
///
/// The dirty count is read again first: a stale zero would skip the question
/// and move the reader's work.
pub fn select_branch(app: &mut App, target: String) {
    let held = start(app);
    let current = held.branches.as_ref().and_then(|b| b.current.as_ref());
    let Some(cwd) = held.project.clone().filter(|_| current != Some(&target)) else {
        return;
    };
    app.call("list_branches", json!({ "cwd": cwd }), move |app, reply, tx| {
        switch_read(app, cwd, target, reply, tx)
    });
}

fn switch_read(app: &mut App, cwd: String, target: String, reply: Reply, tx: &mut Tx) {
    match branch_list(reply) {
        Ok(list) => {
            let dirty = list.dirty > 0;
            let here = start(app).project.as_ref() == Some(&cwd);
            if here {
                begun(app).branches = Some(list);
            }
            // The reader may have moved to another project meanwhile: the
            // pick is still for this repo, and there is nowhere left to ask.
            match dirty {
                true if here => begun(app).pending = Some(target),
                true => {}
                false => checkout(app, cwd, target, false),
            }
        }
        Err(e) => say(app, &e, tx),
    }
}

/// The reader's answer to a switch that waited on them. `None` stays here.
pub fn switch(app: &mut App, stash: Option<bool>) {
    let held = start(app);
    match (held.project.clone(), held.pending.clone(), stash) {
        (Some(cwd), Some(target), Some(stash)) => checkout(app, cwd, target, stash),
        _ => begun(app).pending = None,
    }
}

fn checkout(app: &mut App, cwd: String, target: String, stash: bool) {
    if is_stand_in(&cwd) {
        return;
    }
    let args = json!({ "cwd": cwd, "branch": target, "stash": stash });
    app.call("checkout_branch", args, move |app, reply, tx| {
        match branch_list(reply) {
            Ok(list) if start(app).project.as_ref() == Some(&cwd) => take_branches(app, list),
            Ok(_) => {}
            // Git refuses rather than clobbering, and its message names the files in the way.
            Err(e) => say(app, &e, tx),
        }
        begun(app).pending = None;
    });
}

fn take_branches(app: &mut App, list: BranchList) {
    let start = begun(app);
    start.branch = list.current.clone();
    start.branches = Some(list);
}

/// The core's type is only ever written, so it is read here by hand.
fn branch_list(reply: Reply) -> Result<BranchList, Value> {
    let list = reply?;
    let names = |key: &str| {
        let names = list[key].as_array().into_iter().flatten();
        names.filter_map(|b| b.as_str().map(Into::into)).collect()
    };
    Ok(BranchList {
        current: list["current"].as_str().map(Into::into),
        branches: names("branches"),
        // Absent from an older server's list.
        remote_branches: names("remoteBranches"),
        default_base: list["defaultBase"].as_str().map(Into::into),
        dirty: list["dirty"].as_u64().unwrap_or(0) as u32,
    })
}

/// Sticky: someone who works in worktrees works in worktrees.
pub fn toggle_worktree(app: &mut App) {
    let on = !start(app).worktree;
    begun(app).worktree = on;
    let mut prefs = app
        .prefs
        .get(PREFS)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    prefs.insert("useWorktree".into(), on.into());
    app.prefs.set(PREFS, prefs);
}

/// The branch a new worktree starts on, `None` for the default one.
pub fn pick_base(app: &mut App, branch: Option<String>) {
    let project = start(app).project.clone();
    state(app).base = (project, branch);
}

/// ⌘⇧P: the next project in the picker, wrapping. Nothing picked lands on the first.
pub fn next_project(app: &mut App) -> bool {
    let groups = groups::group(&app.store.projects);
    if groups.len() < 2 {
        return false;
    }
    let project = start(app).project.as_deref();
    let at = groups
        .iter()
        .position(|g| g.checkouts.iter().any(|p| Some(p.path.as_str()) == project));
    let next = at.map_or(0, |at| (at + 1) % groups.len());
    let path = last_used(app, &groups[next]);
    select(app, path);
    true
}

/// The checkout picking a project lands on.
pub fn last_used(app: &App, group: &groups::Group) -> Option<String> {
    let m = &of(app).machines;
    groups::last_used(&group.checkouts, |s| m.offered(s), |s| m.cloud(s)).map(|p| p.path.clone())
}

/// The picked project's next machine that is up.
pub fn next_server(app: &App) -> Option<String> {
    let path = start(app).project.as_deref()?;
    let m = &of(app).machines;
    let checkouts = groups::checkouts_of(&app.store.projects, path);
    groups::next_checkout(&checkouts, path, |s| m.offered(s)).map(|p| p.path.clone())
}

/// Whether the chord flips the worktree switch. On No project it does with
/// nothing on screen to show it, as in React.
pub fn offers_worktree(app: &App) -> bool {
    let start = start(app);
    start.project.is_some() && start.sandbox.is_none()
}

/// Every way of leaving the new-task composer or starting it afresh: the draft
/// closes, and the next task opens on the reader's own defaults.
fn reset(app: &mut App) {
    close_draft(app);
    state(app).moves += 1;
    let projects = &app.store.projects;
    let known = |path: &str| is_stand_in(path) || projects.iter().any(|p| p.path == path);
    let project = start(app).project.clone().filter(|p| known(p));
    let project = project.or_else(|| groups::last_selected(projects).map(|p| p.path.clone()));
    let worktree = pref(app, "useWorktree") == true;
    point_at(app, project.clone());
    let start = begun(app);
    start.worktree = worktree;
    start.branch = start.branches.as_ref().and_then(|b| b.current.clone());
    state(app).base = (project, None);
    // The pickers fill it again for wherever the reader is going.
    *app.part_mut::<Picks>() = Picks::default();
}

/// One emptied and then left goes, rather than sitting in the list as an empty row.
fn close_draft(app: &mut App) {
    if let Some(id) = begun(app).draft.take() {
        state(app).drafts.discard_if_empty(&id);
    }
}

/// A new task, whichever draft was open.
pub fn compose(app: &mut App) {
    reset(app);
    state(app).composing = true;
    settle(app);
}

/// A session is taking the column.
pub fn leave(app: &mut App) {
    reset(app);
    let state = state(app);
    state.composing = false;
    let mut asks = state.warm.dictating(false, now_millis());
    asks.extend(state.warm.set_picks(None, now_millis()));
    warm(app, asks);
    pump(app);
    arm(app);
}

/// The new-task composer, carrying a draft's text and picks.
pub fn open_draft(app: &mut App, id: &str, tx: &mut Tx) {
    let Some(draft) = of(app).drafts.get(id).cloned() else {
        return;
    };
    // Opening the one already open is not leaving it, however empty.
    if start(app).draft.as_deref() == Some(id) {
        begun(app).draft = None;
    }
    reset(app);
    *app.part_mut::<Picks>() = Picks {
        harness: draft.0["harness"].clone(),
        model: draft.0["model"].as_str().unwrap_or_default().into(),
        effort: draft.0["effort"].clone(),
        permission_mode: stance(&draft.0["permissionMode"]),
        fast: draft.0["fast"] == true,
    };
    app.act(Action::Picked, tx);
    let project = draft.project().map(String::from);
    select(app, project.clone());
    state(app).base = (project, draft.base().map(Into::into));
    begun(app).worktree = draft.worktree();
    app.act(Action::Write(Some(draft_key(id)), draft.prompt().into()), tx);
    begun(app).draft = Some(id.into());
    app.nav.page = Page::NewTask;
    settle(app);
}

pub fn delete_draft(app: &mut App, id: &str, tx: &mut Tx) {
    app.act(Action::Write(Some(draft_key(id)), String::new()), tx);
    state(app).drafts.remove(id);
    settle(app);
}

/// The reader typed in, or something wrote to, the composer `key` names.
pub fn heard(app: &mut App, key: &Option<String>, text: &str, by_hand: bool) {
    // Emptied is the same as absent, so a long run holds only composers with text.
    if text.is_empty() {
        state(app).text.remove(key);
    } else {
        state(app).text.insert(key.clone(), text.into());
    }
    let open = start(app).draft.clone();
    if open.is_some() && start(app).composer_key() == *key {
        let id = open.unwrap_or_default();
        state(app).drafts.update(&id, &json!({ "prompt": text }), now_millis());
    }
    settle(app);
    if by_hand && *key == start(app).composer_key() && of(app).composing {
        let asks = state(app).warm.typed(now_millis());
        warm(app, asks);
        arm(app);
    }
}

pub fn dictating(app: &mut App, on: bool) {
    settle(app);
    let asks = state(app).warm.dictating(on, now_millis());
    warm(app, asks);
    arm(app);
}

/// ⌘S on any composer: its text and picks become a draft, and the composer
/// empties for the next task. From a session the draft is a new task on that
/// session's settings, started from the default branch and never its work.
pub fn save_draft(app: &mut App) -> bool {
    let nav = &app.nav;
    let session = match nav.page {
        Page::NewTask => None,
        Page::Task if nav.view == View::Chat && nav.panel != Some(PanelTab::Docs) => nav.session.clone(),
        _ => return false,
    };
    if session.is_none() && nav.page == Page::Task {
        return false;
    }
    if session.is_none() && start(app).draft.is_some() {
        begun(app).nudged = true;
        state(app).nudged_until = Some(now_millis() + NUDGE_MS);
        arm(app);
        return true;
    }
    let prompt = of(app).text.get(&session).cloned().unwrap_or_default();
    let source = session.as_ref().and_then(|id| app.store.session(id));
    if session.is_some() && source.is_none() {
        return true;
    }
    let begun = start(app);
    let (project, worktree, base) = match source {
        Some(s) => (
            Some(s.project_path.clone()),
            s.worktree_name.is_some() || s.worktree_removed,
            None,
        ),
        None => (
            begun.project.clone(),
            begun.worktree,
            begun.base.clone().filter(|_| begun.worktree),
        ),
    };
    let Some(project) = project.filter(|_| !prompt.trim().is_empty()) else {
        return true;
    };
    let mut draft = picks_json(&picks(app));
    for (key, value) in [
        ("id", json!(new_id())),
        ("prompt", json!(prompt)),
        ("projectPath", json!(project)),
        ("useWorktree", json!(worktree)),
        ("base", json!(base)),
        ("created", json!(iso_now())),
    ] {
        draft[key] = value;
    }
    state(app).drafts.save(Draft(draft), Source(session));
    pump(app);
    true
}

/// The composer handed its text over. An open draft closes first: the composer
/// clears straight after, and that clear would be saved as the draft's prompt.
pub fn sending(app: &mut App, send: &str) {
    if start(app).sandbox.is_some() {
        state(app).warm.took_machine();
    }
    if let Some(id) = begun(app).draft.take() {
        let prompt = of(app)
            .drafts
            .get(&id)
            .map(|d| d.prompt().to_string())
            .unwrap_or_default();
        let moves = of(app).moves;
        let sending = Sending {
            draft: id,
            prompt,
            moves,
        };
        state(app).sending.insert(send.into(), sending);
        settle(app);
    }
}

/// How it ended. The draft goes once the task exists, and comes back open if
/// none was made and the reader has not moved on.
pub fn sent(app: &mut App, send: &str, made: bool, tx: &mut Tx) {
    let Some(sending) = state(app).sending.remove(send) else {
        return;
    };
    let key = Some(draft_key(&sending.draft));
    if made {
        state(app).drafts.remove(&sending.draft);
        app.act(Action::Write(key, String::new()), tx);
    } else if of(app).moves == sending.moves {
        app.act(Action::Write(key, sending.prompt), tx);
        begun(app).draft = Some(sending.draft);
    }
    settle(app);
}

fn autosave_picks(app: &mut App, id: &str) {
    let start = start(app);
    let Some(project) = &start.project else { return };
    let mut patch = picks_json(&picks(app));
    patch["useWorktree"] = start.worktree.into();
    patch["projectPath"] = json!(project);
    patch["base"] = json!(start.base);
    state(app).drafts.update(id, &patch, now_millis());
}

/// Makes the queue's next call, and the one after it once that lands.
fn pump(app: &mut App) {
    let Some(job) = state(app).drafts.next() else { return };
    let (cmd, args) = job.call();
    app.call(cmd, args, |app, reply, tx| {
        if let Err(e) = &reply {
            say(app, e, tx);
        }
        let landed = state(app).drafts.land(reply.map_err(|_| ()));
        if let Some(Job::Save {
            draft,
            from: Some(Source(key)),
        }) = landed
        {
            // Only what was saved leaves: text typed while the write was out stays.
            let now = of(app).text.get(&key).cloned().unwrap_or_default();
            if let Some(rest) = now.strip_prefix(draft.prompt()) {
                app.act(Action::Write(key, rest.into()), tx);
            }
            app.act(Action::Notice("Saved as draft".into()), tx);
        }
        settle(app);
    });
}

/// What a warm agent for the next task would start on, or `None` where there is
/// nothing to warm.
fn to_warm(app: &App) -> Option<Warm> {
    let start = start(app);
    let cwd = start.project.clone()?;
    let idle = !of(app).composing || is_stand_in(&cwd) || app.store.bot_at(&cwd).is_some();
    if idle {
        return None;
    }
    let machine = start.sandbox.as_ref().and_then(|account| {
        let project = app.store.projects.iter().find(|p| p.path == cwd)?;
        Some(Machine {
            cwd: cwd.clone(),
            remote: project.remote.clone()?,
            size: of(app).machines.sizes.get(account).map(|z| z.picked.clone()),
            key: crate::paths::LOCAL.into(),
            account: account.clone(),
        })
    });
    let worktree = machine.is_none() && start.worktree;
    // The server only readies the default branch's commit.
    let other_branch = worktree && start.base.is_some();
    let elsewhere = machine.is_none() && of(app).machines.cloud(server_of(&cwd));
    (!other_branch && !elsewhere).then(|| Warm {
        picks: picks(app),
        cwd,
        machine,
        worktree,
    })
}

fn warm(app: &mut App, asks: Vec<Ask>) {
    for ask in asks {
        // A server without either command loses nothing but the head start.
        match ask {
            Ask::Agent(warm) => {
                let mut args = picks_json(&warm.picks);
                args["cwd"] = warm.cwd.into();
                args["worktree"] = warm.worktree.into();
                app.call("prewarm_session", args, |_, _, _| {});
            }
            Ask::DropAgent(cwd) => app.call("drop_prewarm", json!({ "cwd": cwd }), |_, _, _| {}),
            // Starting a sandbox ahead is `lib/boatWarm.ts`, PARTS.md's "cloud".
            Ask::Machine(_) | Ask::DropMachine => {}
        }
    }
}

/// Has [`wake`] run when the next thing is due.
fn arm(app: &mut App) {
    let state = state(app);
    let due = [state.warm.due(), state.drafts.due(), state.nudged_until];
    let Some(at) = due.into_iter().flatten().min() else {
        return;
    };
    if state.armed.is_some_and(|armed| armed <= at) {
        return;
    }
    let Some(handle) = app.handle() else { return };
    self::state(app).armed = Some(at);
    std::thread::spawn(move || {
        let wait = (at - now_millis()).max(0) as u64;
        std::thread::sleep(std::time::Duration::from_millis(wait));
        handle.update(move |app, _| wake(app, at));
    });
}

fn wake(app: &mut App, at: i64) {
    let now = now_millis().max(at);
    let state = state(app);
    if state.armed == Some(at) {
        state.armed = None;
    }
    state.drafts.tick(now);
    let asks = state.warm.tick(now);
    if state.nudged_until.is_some_and(|until| until <= now) {
        state.nudged_until = None;
        begun(app).nudged = false;
    }
    warm(app, asks);
    pump(app);
    arm(app);
}

/// What the composer would send on. Until the pickers have said, the open
/// session's own, else what the reader last started a task on.
fn picks(app: &App) -> Picks {
    if let Some(picks) = app.part::<Picks>().filter(|p| !p.harness.is_null()) {
        return picks.clone();
    }
    let session = app.nav.session.as_deref().filter(|_| app.nav.page == Page::Task);
    if let Some(s) = session.and_then(|id| app.store.session(id)) {
        return Picks {
            harness: json!(s.harness),
            model: s.model.to_string(),
            effort: json!(s.effort),
            permission_mode: s.permission_mode,
            fast: s.fast,
        };
    }
    let harness = pref(app, "harness").as_str().unwrap_or("claude_code");
    // `DEFAULT_MODEL_FOR` in `lib/model.ts`. The rest open on their own settings.
    let seeded = match harness {
        "claude_code" => "opus",
        "codex" => "gpt-6.2-sol",
        "grok" => "grok-4.7",
        "antigravity" => "gemini-4-hydrogen",
        _ => "",
    };
    let model = pref(app, "modelByHarness")[harness].as_str().unwrap_or(seeded);
    Picks {
        harness: harness.into(),
        model: model.into(),
        effort: pref(app, "effortByModel")[model].clone(),
        permission_mode: stance(pref(app, "permissionMode")),
        fast: *pref(app, "fast") == true,
    }
}

fn picks_json(picks: &Picks) -> Value {
    json!({
        "harness": picks.harness,
        "model": picks.model,
        "effort": picks.effort,
        "permissionMode": picks.permission_mode,
        "fast": picks.fast,
    })
}

fn stance(value: &Value) -> ui_base::dray_core::events::ApprovalPolicy {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

fn pref<'a>(app: &'a App, key: &str) -> &'a Value {
    app.prefs.get(PREFS).map_or(&Value::Null, |prefs| &prefs[key])
}

fn say(app: &mut App, e: &Value, tx: &mut Tx) {
    app.act(Action::Notice(error_text(e)), tx);
}

fn iso_now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
