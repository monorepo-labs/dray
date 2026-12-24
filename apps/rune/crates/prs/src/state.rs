//! The readers joined up: what one learns goes to the other, what they ask for
//! goes to the server, and one thread wakes them when the next thing is due.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

use serde::de::DeserializeOwned;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::rune::{El, Tx};
use ui_base::servers::kept::SeenPr;
use ui_base::servers::{MACHINES_READ, SERVER_CONNECTED};
use ui_base::store::time;
use ui_base::{Action, App, Part, Place, Reply, Value, error_text, json};

use crate::detail::{DetailRead, Details, Picked};
use crate::marks::{Marks, Mentions, Watch};
use crate::merge_access::{Access, MergeVia};
use crate::panel::{PanelRead, Panels, PrAction};
use crate::paths::LOCAL;
use crate::pr::{pr_repo_slug, session_branch};
use crate::repo_access::{Asked, Repos};
use crate::types::*;

type Then<T> = Box<dyn FnOnce(&mut App, T, &mut Tx) + Send>;

#[derive(Default)]
pub(crate) struct Prs {
    marks: Marks,
    /// What each caller of [`watch_as`] wants read.
    watches: BTreeMap<&'static str, Watch>,
    /// Sessions mid-turn, to hear one end.
    busy: HashSet<String>,
    panels: Panels,
    details: Details,
    access: Access,
    /// What each caller of [`watch_merges_as`] has on screen.
    merges: BTreeMap<&'static str, BTreeSet<MergeVia>>,
    repos: Repos,
    /// Who waits on a repo access read already out.
    waiting: HashMap<(String, String), Vec<Then<RepoAccess>>>,
    pub controls: crate::merge::Controls,
    sleeper: Option<Sender<Option<i64>>>,
    /// What the sleeper was last told.
    due: Option<i64>,
}

/// Keeps pull request data up to date behind every screen that draws it. The app
/// lists it so the readers hear the window and the link. It draws the merge
/// buttons' menu and nothing else.
pub struct PrData;

impl Part for PrData {
    fn id(&self) -> &'static str {
        "prs"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        if let Place::Overlay = place {
            crate::merge::float_methods(app);
        }
        None
    }

    fn seen_pr(&self, item: &SessionIndexItem, app: &App) -> Option<Option<SeenPr>> {
        let mark = kept_mark(app, &item.project_path, session_branch(item, None).as_deref())?;
        Some(mark.map(|pr| SeenPr {
            open: pr.state == PrMarkState::Open,
            repo: pr_repo_slug(&pr.url),
        }))
    }

    fn login_of(&self, server: &str, app: &App) -> Option<Option<String>> {
        Some(login_of(app, server)?.map(str::to_string))
    }

    fn focus(&self, on: bool, app: &mut App, _: &mut Tx) {
        with(app, |prs, now| {
            prs.marks.focus(on, now);
            prs.panels.focus(on, now);
            prs.access.focus(on, now);
        });
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        match name {
            SERVER_CONNECTED => match app.machines.from().to_string() {
                here if here == LOCAL => read_login(app, LOCAL),
                there => server_back(app, &there),
            },
            MACHINES_READ => {
                for (server, login) in app.machines.kept.logins.clone() {
                    seed_login(app, &server, login.as_str().map(str::to_string));
                }
            }
            "agent_event" => {
                let said = &payload["payload"];
                if said["type"] == "repo_changed" && said["pullRequest"] == true {
                    match app.store.session(id).map(|i| i.project_path.clone()) {
                        Some(repo) => refresh_repo(app, &repo),
                        None => refresh_after_write(app),
                    }
                }
            }
            // A pull request appears because a turn did something, and on some
            // agents nothing else says so. Only the one on screen is asked after.
            "session_status" => {
                // `completed` ends a turn that began before the app was there to hear.
                let busy = &mut app.part_mut::<Prs>().busy;
                if payload["status"] == "in_progress" {
                    busy.insert(id.into());
                } else if (busy.remove(id) || payload["status"] == "completed")
                    && app.nav.session.as_deref() == Some(id)
                {
                    refresh(app);
                }
            }
            _ => {}
        }
    }
}

/// `app.now` moves only twice a minute, which is no clock for a 15s poll. A
/// snapshot's stands still, and so do its polls.
fn now(app: &App) -> i64 {
    match app.handle() {
        Some(_) => time::now_millis(),
        None => app.now,
    }
}

/// Changes the readers, then does what the change asks for.
fn with<R>(app: &mut App, change: impl FnOnce(&mut Prs, i64) -> R) -> R {
    let now = now(app);
    let out = change(app.part_mut::<Prs>(), now);
    pump(app, now);
    out
}

fn pump(app: &mut App, now: i64) {
    loop {
        let prs = app.part_mut::<Prs>();
        let (moved, reads) = (prs.marks.take_moved(), prs.panels.take_reads());
        if moved.is_empty() && reads.is_empty() {
            break;
        }
        for (repo, branch) in moved {
            prs.panels.branch_changed(&repo, &branch, now);
        }
        for read in reads {
            prs.marks.panel_read(&read.cwd, &read.branch, &read.prs, now);
        }
    }
    let prs = app.part_mut::<Prs>();
    let (marks, panels) = (prs.marks.take_asks(), prs.panels.take_asks());
    let (details, access) = (prs.details.take_asks(), prs.access.take_asks());
    for ask in marks {
        let args = json!({ "cwd": ask.cwd, "listing": ask.listing });
        app.call("pr_marks", args, move |app, reply, tx| {
            with(app, |prs, now| prs.marks.land(ask.id, read_list(reply), now));
            app.pulls_read(tx);
        });
    }
    for ask in panels {
        let args = json!({ "cwd": ask.cwd, "branch": ask.branch });
        app.call("prs_for_branch", args, move |app, reply, tx| {
            with(app, |prs, now| prs.panels.land(&ask, read_list(reply), now));
            app.pulls_read(tx);
        });
    }
    for ask in details {
        let args = json!({ "cwd": ask.picked.cwd, "number": ask.picked.number });
        app.call("pr_detail", args, move |app, reply, _| {
            with(app, |prs, _| prs.details.land(ask, read(reply)));
        });
    }
    for merge in access {
        read_access(app, merge, |_, _, _| ());
    }
    sleep(app);
}

fn read<T: DeserializeOwned>(reply: Reply) -> Result<T, PrUnavailable> {
    let answer = reply.map_err(|e| PrUnavailable::of(&e))?;
    serde_json::from_value(answer).map_err(|e| PrUnavailable::Other(e.to_string()))
}

/// The same for a list, where one row this build cannot read costs that row alone.
fn read_list<T: DeserializeOwned>(reply: Reply) -> Result<Vec<T>, PrUnavailable> {
    let rows = read::<Vec<Value>>(reply)?;
    let row = |row| match serde_json::from_value(row) {
        Ok(row) => Some(row),
        Err(e) => {
            log::warn!("skipped a pull request: {e}");
            None
        }
    };
    Ok(rows.into_iter().filter_map(row).collect())
}

/// Tells the sleeper when to wake us next.
fn sleep(app: &mut App) {
    let Some(handle) = app.handle() else { return };
    let prs = app.part_mut::<Prs>();
    let due = [prs.marks.due(), prs.panels.due(), prs.access.due()];
    let due = due.into_iter().flatten().min();
    if prs.due == due {
        return;
    }
    prs.due = due;
    let sleeper = prs.sleeper.get_or_insert_with(|| {
        let (tell, told) = channel::<Option<i64>>();
        std::thread::spawn(move || {
            let mut due = None;
            loop {
                let next = match due {
                    None => told.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Some(at) => {
                        let left = u64::try_from(at - time::now_millis()).unwrap_or(0);
                        told.recv_timeout(Duration::from_millis(left))
                    }
                };
                match next {
                    Ok(next) => due = next,
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {
                        due = None;
                        handle.update(|app, _| {
                            app.part_mut::<Prs>().due = None;
                            with(app, |prs, now| {
                                prs.marks.tick(now);
                                prs.panels.tick(now);
                                prs.access.tick(now);
                            });
                        });
                    }
                }
            }
        });
        tell
    });
    if sleeper.send(due).is_err() {
        log::error!("the pull request polls stopped");
    }
}

fn state(app: &App) -> Option<&Prs> {
    app.part()
}

// Marks: what a row in a list draws.

/// Says which repos to keep read, and how. Call it whenever that set changes.
pub fn watch(app: &mut App, watch: Watch) {
    watch_as(app, "", watch);
}

/// The same for one of several screens, each by a name of its own: what is read
/// is every one's together, so none has to know the others.
pub fn watch_as(app: &mut App, who: &'static str, watch: Watch) {
    with(app, |prs, now| {
        prs.watches.insert(who, watch);
        let mut all = Watch::default();
        for one in prs.watches.values() {
            all.paths.extend_from_slice(&one.paths);
            all.background.extend_from_slice(&one.background);
            all.listed.extend_from_slice(&one.listed);
        }
        prs.marks.watch(all, now);
    });
}

/// Lists `key`'s pull requests for the `#` menu as it opens.
pub fn mention(app: &mut App, key: &str) {
    with(app, |prs, now| prs.marks.mention(key, now));
}

/// Stops as the menu shuts, unless another composer's has opened on a repo since.
pub fn unmention(app: &mut App, key: &str) {
    with(app, |prs, now| prs.marks.unmention(key, now));
}

/// Reads every repo on screen again, as the end of a turn does.
pub fn refresh(app: &mut App) {
    with(app, |prs, now| prs.marks.refresh(now));
}

/// Reads these repos alone, answering a ticket for [`refreshing`].
pub fn refresh_repos(app: &mut App, paths: Vec<String>) -> u64 {
    with(app, |prs, now| prs.marks.refresh_repos(paths, now))
}

/// Whether a [`refresh_repos`] is still out.
pub fn refreshing(app: &App, ticket: u64) -> bool {
    state(app).is_some_and(|prs| prs.marks.refreshing(ticket))
}

/// Reads one repo an agent says it changed a pull request in.
pub fn refresh_repo(app: &mut App, repo: &str) {
    with(app, |prs, now| prs.marks.refresh_repo(repo, now));
}

/// Reads what is on screen after a write, and marks every other repo due.
pub fn refresh_after_write(app: &mut App) {
    with(app, |prs, now| prs.marks.refresh_after_write(now));
}

/// Draws a pull request merged before the next read says so.
pub fn mark_merged(app: &mut App, repo: &str, number: u64) {
    with(app, |prs, now| prs.marks.mark_merged(repo, number, now));
}

/// Reads a machine's repos and `gh` login at once, as it comes back.
/// Whoever holds the other machines says it. This Mac's own failed reads come
/// back through their retry, as in React.
pub fn server_back(app: &mut App, server: &str) {
    with(app, |prs, now| prs.marks.server_back(server, now));
    read_login(app, server);
}

/// The pull request a branch is marked with, already narrowed to one.
pub fn pr_for<'a>(app: &'a App, repo: &str, branch: Option<&str>) -> Option<&'a PrMark> {
    state(app)?.marks.pr_for(repo, branch)
}

/// The same, where `None` is a repo not read yet and `Some(None)` one that
/// holds none for the branch.
pub fn kept_mark<'a>(app: &'a App, repo: &str, branch: Option<&str>) -> Option<Option<&'a PrMark>> {
    state(app)?.marks.kept(repo, branch)
}

/// One by number. `Some(None)` where the repo was read and holds no such one:
/// closed, or merged long ago.
pub fn pr_numbered<'a>(app: &'a App, repo: &str, number: u64) -> Option<Option<&'a PrMark>> {
    state(app)?.marks.numbered(repo, number)
}

/// Every pull request a repo's last read held, open and merged.
pub fn marks_in<'a>(app: &'a App, repo: &str) -> Option<&'a [PrMark]> {
    state(app)?.marks.all(repo)
}

/// The repo a key was last read as, `host/owner/name`.
pub fn repo_of<'a>(app: &'a App, key: &str) -> Option<&'a str> {
    state(app)?.marks.repo_of(key)
}

/// The slug a key's pull requests can be read through while its machine is down.
pub fn known_slug<'a>(app: &'a App, key: &str) -> Option<&'a str> {
    state(app)?.marks.slug(key)
}

/// Why a repo's last read failed, while none since has landed.
pub fn marks_error<'a>(app: &'a App, key: &str) -> Option<&'a PrUnavailable> {
    state(app)?.marks.error(key)
}

/// When a repo's marks were asked for, in milliseconds. It moves on every read,
/// where [`marks_version`] does not.
pub fn marks_read_at(app: &App, key: &str) -> Option<i64> {
    state(app)?.marks.read_at(key)
}

/// Moves whenever a mark does, for a `memo` over rows that draw them.
pub fn marks_version(app: &App) -> u64 {
    state(app).map_or(0, |prs| prs.marks.version())
}

/// Open pull requests in the [`mention`]ed repo, newest activity first.
pub fn mentions<'a>(app: &'a App, key: &str) -> Mentions<'a> {
    match state(app) {
        Some(prs) => prs.marks.mentions(key),
        None => Mentions {
            loading: true,
            ..Mentions::default()
        },
    }
}

// Panels: one branch's pull requests, whole.

/// Points a view, by a name of the caller's, at a branch. Only an `active` one polls.
pub fn show_prs(app: &mut App, view: &'static str, cwd: &str, branch: Option<&str>, active: bool) {
    with(app, |prs, now| prs.panels.show(view, cwd, branch, active, now));
}

/// Reads a view's branch again.
pub fn refresh_prs(app: &mut App, view: &'static str) {
    with(app, |prs, now| prs.panels.refresh(view, now));
}

/// [`refresh_prs`] with nobody asking: a turn ended, or something was pushed.
pub fn reread_prs(app: &mut App, view: &'static str) {
    with(app, |prs, now| prs.panels.reread(view, now));
}

/// What a view draws.
pub fn prs<'a>(app: &'a App, view: &str) -> PanelRead<'a> {
    state(app).map_or(PanelRead::default(), |prs| prs.panels.read(view))
}

/// Runs a write against pull request `number`, from the row that was pressed,
/// then reads the view and the marks again. Ignored while another is out.
/// `changed` runs once it went through.
pub fn act(
    app: &mut App,
    view: &'static str,
    number: u64,
    action: PrAction,
    changed: impl FnOnce(&mut App, &mut Tx) + Send + 'static,
) {
    let Some(write) = with(app, |prs, _| prs.panels.act(view, number, action)) else {
        return;
    };
    let mut args = json!({ "cwd": write.key.0, "number": number });
    if let PrAction::Merge(method) = action {
        args["method"] = json!(method);
    }
    app.call(action.command(), args, move |app, reply, tx| {
        let error = reply.err().map(|e| PrUnavailable::of(&e));
        if error.is_none() {
            if matches!(action, PrAction::Merge(_)) {
                app.act(Action::Merged, tx);
            }
            // Whatever the reader has moved on to: the marks are the whole repo's.
            refresh_after_write(app);
            app.act(Action::PullWritten, tx);
            changed(app, tx);
        }
        with(app, |prs, now| prs.panels.acted(view, write, error, now));
    });
}

/// Merges a task's pull request from a row or a card, and draws it merged at
/// once. `cwd` is its repo's root or [`crate::slug_key`]: the task's own
/// worktree may be gone. `then` hears how it went, and settles the task.
pub fn merge(
    app: &mut App,
    cwd: &str,
    number: u64,
    method: MergeMethod,
    then: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    let args = json!({ "cwd": cwd, "number": number, "method": method });
    let cwd = cwd.to_string();
    app.call("merge_pr", args, move |app, reply, tx| {
        if let Err(e) = reply {
            return then(app, Err(error_text(&e)), tx);
        }
        app.act(Action::Merged, tx);
        mark_merged(app, &cwd, number);
        app.pulls_read(tx);
        refresh_after_write(app);
        then(app, Ok(()), tx);
    });
}

/// The pull request whose words, labels and reviewers the pane draws.
pub fn pick_detail(app: &mut App, picked: Option<Picked>) {
    with(app, |prs, _| prs.details.pick(picked));
}

/// Reads the picked one's words again.
pub fn refresh_detail(app: &mut App) {
    with(app, |prs, _| prs.details.refresh());
}

/// The picked one's words, as last read.
pub fn picked_detail(app: &App) -> DetailRead<'_> {
    state(app).map_or(DetailRead::default(), |prs| prs.details.read())
}

// Who may merge, and clone.

/// The merges on screen that another machine would run, for [`merge_block`].
pub fn watch_merges(app: &mut App, merges: BTreeSet<MergeVia>) {
    watch_merges_as(app, "", merges);
}

/// The same for one of several screens, each by a name of its own, as
/// [`watch_as`] is for marks.
pub fn watch_merges_as(app: &mut App, who: &'static str, merges: BTreeSet<MergeVia>) {
    with(app, |prs, now| {
        prs.merges.insert(who, merges);
        let all = prs.merges.values().flatten().cloned().collect();
        prs.access.watch(all, now);
    });
}

/// Why Merge is not offered for a task whose machine is down, or `None` where it is.
pub fn merge_block(app: &App, merge: &MergeVia) -> Option<String> {
    match state(app) {
        Some(prs) => prs.access.block(merge),
        None => Access::default().block(merge),
    }
}

/// Asks the merging machine once more right before a merge it would run, who it
/// is signed in as included. `Err` is the reason not to.
pub fn confirm_merge(
    app: &mut App,
    merge: MergeVia,
    then: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    read_access(app, merge, move |app, merge, tx| {
        // React throws it, and draws the error with its `Error: ` in front.
        let answer = merge_block(app, merge).map_or(Ok(()), |why| Err(format!("Error: {why}")));
        then(app, answer, tx);
    });
}

fn read_access(app: &mut App, merge: MergeVia, then: impl FnOnce(&mut App, &MergeVia, &mut Tx) + Send + 'static) {
    let args = json!({ "cwd": merge.cwd() });
    app.call("merge_access", args, move |app, reply, tx| {
        let answer = reply.ok().and_then(|v| serde_json::from_value(v).ok());
        with(app, |prs, now| prs.access.land(&merge, answer, now));
        app.save_kept();
        then(app, &merge, tx);
    });
}

/// Hears a machine's `gh` login, so one that goes down is still known by the account it used.
pub fn read_login(app: &mut App, server: &str) {
    let name = server.to_string();
    app.call_to(Some(server), "get_integrations", json!({}), move |app, reply, _| {
        if let Ok(view) = reply {
            let login = view["github"]["userId"].as_str().map(str::to_string);
            app.part_mut::<Prs>().access.heard(&name, login);
            app.save_kept();
        }
    });
}

/// A machine's login as its cache kept it. One heard this run wins.
pub fn seed_login(app: &mut App, server: &str, login: Option<String>) {
    app.part_mut::<Prs>().access.seed(server, login);
}

/// A machine's login for its cache: `None` never heard, `Some(None)` signed out.
pub fn login_of<'a>(app: &'a App, server: &str) -> Option<Option<&'a str>> {
    state(app)?.access.login(server)
}

/// What a machine's `gh` last said about reaching a repo.
pub fn repo_access<'a>(app: &'a App, server: &str, slug: &str) -> Option<&'a RepoAccess> {
    state(app)?.repos.peek(server, slug)
}

/// Asks whether a machine's `gh` reaches a repo, unless it just said or is being
/// asked. A machine too old to say answers unknown, which lets the clone report.
pub fn ask_repo_access(
    app: &mut App,
    server: &str,
    slug: &str,
    force: bool,
    tx: &mut Tx,
    then: impl FnOnce(&mut App, RepoAccess, &mut Tx) + Send + 'static,
) {
    let key = (server.to_string(), slug.to_lowercase());
    match with(app, |prs, now| prs.repos.ask(server, slug, force, now)) {
        Asked::Fresh(value) => return then(app, value, tx),
        Asked::Coming => {
            let waiting = &mut app.part_mut::<Prs>().waiting;
            return waiting.entry(key).or_default().push(Box::new(then));
        }
        Asked::Call => {}
    }
    let args = json!({ "slug": slug });
    app.call_to(Some(server), "github_repo_access", args, move |app, reply, tx| {
        let unknown = |detail| RepoAccess::Unknown { detail };
        let value = match reply {
            Ok(value) => serde_json::from_value(value).unwrap_or_else(|e| unknown(e.to_string())),
            Err(e) => unknown(error_text(&e)),
        };
        with(app, |prs, now| prs.repos.land(&key.0, &key.1, value.clone(), now));
        let waiting = app.part_mut::<Prs>().waiting.remove(&key);
        then(app, value.clone(), tx);
        for then in waiting.into_iter().flatten() {
            then(app, value.clone(), tx);
        }
    });
}

/// The clone a new task's send is waiting on, drawn under the composer.
pub fn set_cloning(app: &mut App, pick: Option<String>) {
    app.part_mut::<Prs>().repos.cloning = pick;
}

/// The pick being cloned, if one is.
pub fn cloning(app: &App) -> Option<&str> {
    state(app)?.repos.cloning.as_deref()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::*;

    const REPO: &str = "/a/app";

    fn mark(state: &str) -> Value {
        json!({
            "number": 7, "url": "https://github.com/acme/app/pull/7", "headRefName": "x",
            "isDraft": false, "state": state, "checksState": "CLEAR", "mergeable": "MERGEABLE",
            "mergeStateStatus": "CLEAN", "reviewDecision": null,
        })
    }

    fn whole(state: &str) -> Value {
        json!({
            "number": 7, "title": "t", "url": "https://github.com/acme/app/pull/7", "state": state,
            "isDraft": false, "author": "ada", "baseRefName": "main", "headRefName": "x",
            "headRefExists": true, "isCrossRepository": false, "mergeable": "MERGEABLE",
            "mergeStateStatus": "CLEAN", "reviewDecision": null, "checks": [], "comments": [],
            "additions": 0, "deletions": 0, "changedFiles": 0, "updatedAt": "2026-01-01T00:00:00Z",
        })
    }

    fn state_of(app: &App) -> PrMarkState {
        pr_for(app, REPO, Some("x")).unwrap().state
    }

    fn app(marks: &str, panel: &str) -> App {
        let mut app = App::bare();
        app.answers(&[
            ("pr_marks", json!([mark(marks)])),
            ("prs_for_branch", json!([whole(panel)])),
            ("merge_pr", json!(true)),
            ("merge_access", json!({ "login": "yo", "canMerge": false })),
            ("get_integrations", json!({ "github": { "userId": "yo" } })),
            ("github_repo_access", json!({ "kind": "ok" })),
        ]);
        let paths = vec![REPO.to_string()];
        watch(
            &mut app,
            Watch {
                paths,
                ..Watch::default()
            },
        );
        app
    }

    #[test]
    fn a_disagreement_settles_even_where_the_two_never_agree() {
        let mut app = app("OPEN", "MERGED");
        show_prs(&mut app, "session", REPO, Some("x"), true);
        assert_eq!(state_of(&app), PrMarkState::Open);
        assert_eq!(prs(&app, "session").prs[0].state, "MERGED");
        assert!(!prs(&app, "session").loading);
    }

    #[test]
    fn a_merge_from_the_panel_reads_everything_again() {
        let mut app = app("OPEN", "OPEN");
        show_prs(&mut app, "session", REPO, Some("x"), true);
        let heard = Arc::new(Mutex::new(0));
        let count = heard.clone();
        act(
            &mut app,
            "session",
            7,
            PrAction::Merge(MergeMethod::Squash),
            move |_, _| *count.lock().unwrap() += 1,
        );
        assert_eq!(*heard.lock().unwrap(), 1);
        assert!(prs(&app, "session").acting.is_none() && prs(&app, "session").error.is_none());
        act(&mut app, "session", 7, PrAction::Ready, |_, _| panic!("it failed"));
        // The read after a failed write clears its error, as React's does.
        assert!(prs(&app, "session").error.is_none());
    }

    #[test]
    fn a_failed_merge_says_why_in_words() {
        let mut app = app("OPEN", "OPEN");
        app.answers(&[]);
        merge(&mut app, REPO, 7, MergeMethod::Squash, |app, result, _| {
            crate::merge_done(app, "row", result.clone());
            assert_eq!(result, Err("no fixture for `merge_pr`".into()));
        });
        assert_eq!(state_of(&app), PrMarkState::Open);
    }

    #[test]
    fn a_merge_is_confirmed_with_the_machine_that_runs_it() {
        let mut app = app("OPEN", "OPEN");
        let down = MergeVia::here("box", "box", "acme/app");
        assert!(merge_block(&app, &down).unwrap().starts_with("Checking"));
        confirm_merge(&mut app, down.clone(), |_, answer, _| {
            assert!({
                let why = answer.unwrap_err();
                why.starts_with("Error: ") && why.contains("(yo) can't merge into acme/app")
            });
        });
        assert_eq!(login_of(&app, LOCAL), Some(Some("yo")));
        watch_merges(&mut app, [down.clone()].into());
        assert!(merge_block(&app, &down).unwrap().contains("can't merge"));
    }

    #[test]
    fn a_row_this_build_cannot_read_costs_itself_alone() {
        let mut odd = mark("OPEN");
        odd["state"] = json!("QUEUED");
        let rows = read_list::<PrMark>(Ok(json!([odd, mark("OPEN")])));
        assert_eq!(rows.unwrap().len(), 1);
        let mut pr = whole("OPEN");
        pr["checks"] = json!([{ "name": "ci", "state": "stale" }]);
        let prs = read_list::<PullRequest>(Ok(json!([pr]))).unwrap();
        assert_eq!(prs[0].checks[0].state, CheckState::Other);
    }

    #[test]
    fn every_part_hears_a_read_land() {
        static HEARD: AtomicUsize = AtomicUsize::new(0);
        struct Ears;
        impl Part for Ears {
            fn id(&self) -> &'static str {
                "ears"
            }
            fn pulls_read(&self, app: &mut App, _: &mut Tx) {
                assert!(pr_for(app, REPO, Some("x")).is_some());
                HEARD.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut app = App::with_parts(&[&Ears]);
        app.answers(&[("pr_marks", json!([mark("OPEN")]))]);
        let paths = vec![REPO.to_string()];
        watch(
            &mut app,
            Watch {
                paths,
                ..Watch::default()
            },
        );
        assert_eq!(HEARD.load(Ordering::Relaxed), 1);
    }

    fn reads() -> (App, Arc<Mutex<Vec<String>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let mut app = App::with_parts(&[&PrData]);
        app.answer_with(&["pr_marks"], move |_, args| {
            log.lock().unwrap().push(args["cwd"].as_str().unwrap().into());
            Ok(json!([mark("OPEN")]))
        });
        (app, asked)
    }

    #[test]
    fn every_screens_repos_are_read_until_it_drops_them() {
        let (mut app, asked) = reads();
        let of = |path: &str| Watch {
            paths: vec![path.into()],
            ..Watch::default()
        };
        watch_as(&mut app, "cards", of("/a"));
        watch_as(&mut app, "rows", of("/b"));
        assert_eq!(asked.lock().unwrap().as_slice(), ["/a", "/b"]);
        watch_as(&mut app, "rows", Watch::default());
        refresh(&mut app);
        assert_eq!(asked.lock().unwrap().as_slice(), ["/a", "/b", "/a"]);
    }

    #[test]
    fn every_screens_merges_are_asked_after_until_it_drops_them() {
        let mut app = App::with_parts(&[&PrData]);
        let of = |slug: &str| BTreeSet::from([MergeVia::here("box", "Studio", slug)]);
        let watched = |app: &App| state(app).expect("held").access.watched().len();
        watch_merges_as(&mut app, "tasks", of("a/b"));
        watch_merges_as(&mut app, "waiting", of("a/c"));
        assert_eq!(watched(&app), 2);
        watch_merges_as(&mut app, "waiting", of("a/b"));
        assert_eq!(watched(&app), 1);
        watch_merges_as(&mut app, "tasks", BTreeSet::new());
        watch_merges_as(&mut app, "waiting", BTreeSet::new());
        assert_eq!(watched(&app), 0);
    }

    #[test]
    fn a_turn_ending_on_screen_and_an_agents_word_read_again() {
        let (mut app, asked) = reads();
        app.store.land_sessions(json!([ui_base::store::fixture::session_json(
            "s",
            "Fix",
            "2026-01-01T00:00:00Z",
            json!({ "projectPath": REPO }),
        )]));
        let paths = vec![REPO.to_string()];
        watch(
            &mut app,
            Watch {
                paths,
                ..Watch::default()
            },
        );
        let heard = |app: &mut App, name: &str, payload: Value| {
            PrData.event(name, &payload, app, &mut Tx::default());
            asked.lock().unwrap().drain(..).count()
        };
        let turn = |status: &str| json!({ "sessionId": "s", "status": status });
        heard(&mut app, "session_status", turn("in_progress"));
        assert_eq!(heard(&mut app, "session_status", turn("completed")), 0);
        app.nav.session = Some("s".into());
        assert_eq!(heard(&mut app, "session_status", turn("completed")), 1);
        heard(&mut app, "session_status", turn("in_progress"));
        assert_eq!(heard(&mut app, "session_status", turn("completed")), 1);
        assert_eq!(heard(&mut app, "session_status", turn("idle")), 0);
        let said = |of: bool| json!({ "sessionId": "s", "payload": { "type": "repo_changed", "pullRequest": of } });
        assert_eq!(heard(&mut app, "agent_event", said(false)), 0);
        assert_eq!(heard(&mut app, "agent_event", said(true)), 1);
    }

    #[test]
    fn another_machine_is_never_answered_for_by_this_one() {
        let mut app = app("OPEN", "OPEN");
        read_login(&mut app, "box");
        assert_eq!(login_of(&app, "box"), None);
        ask_repo_access(
            &mut app,
            "box",
            "acme/app",
            false,
            &mut Tx::default(),
            |_, access, _| {
                assert!(matches!(access, RepoAccess::Unknown { .. }));
            },
        );
        ask_repo_access(
            &mut app,
            LOCAL,
            "acme/app",
            false,
            &mut Tx::default(),
            |_, access, _| {
                assert_eq!(access, RepoAccess::Ok);
            },
        );
        assert_eq!(repo_access(&app, LOCAL, "acme/app"), Some(&RepoAccess::Ok));
    }

    #[test]
    fn a_machines_login_is_heard_as_it_connects_and_kept_for_while_it_is_down() {
        let mut app = App::with_parts(&[&PrData]);
        app.machines.kept.logins.insert("box".into(), json!("before"));
        app.machines.kept.logins.insert("down".into(), Value::Null);
        app.heard_from(LOCAL, MACHINES_READ, Value::Null, &mut Tx::default());
        assert_eq!(login_of(&app, "box"), Some(Some("before")));
        assert_eq!(login_of(&app, "down"), Some(None));
        app.answer_elsewhere(|server, cmd, _| match (server, cmd) {
            ("box", "get_integrations") => Ok(json!({ "github": { "userId": "bot" } })),
            _ => Err("unasked".into()),
        });
        let list = json!([ui_base::servers::fixture::server_json("box", json!({}))]);
        app.heard_from(LOCAL, "servers_changed", list, &mut Tx::default());
        assert_eq!(login_of(&app, "box"), Some(Some("bot")));
    }

    #[test]
    fn a_kept_task_knows_its_pull_request_only_once_that_was_read() {
        let app = app("OPEN", "OPEN");
        let row = |repo: &str, branch: &str| -> SessionIndexItem {
            let at = "2026-01-01T00:00:00Z";
            let more = json!({ "cwd": repo, "projectPath": repo, "branch": branch });
            serde_json::from_value(ui_base::store::fixture::session_json("t", "t", at, more)).unwrap()
        };
        assert_eq!(PrData.seen_pr(&row("/b/unread", "x"), &app), None);
        let seen = PrData
            .seen_pr(&row(REPO, "x"), &app)
            .flatten()
            .expect("one on that branch");
        assert!(seen.open && seen.repo.as_deref() == Some("acme/app"));
        assert_eq!(PrData.seen_pr(&row(REPO, "y"), &app), Some(None));
    }
}
