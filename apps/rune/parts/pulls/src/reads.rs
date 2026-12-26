//! What the page asks the server for, and when: the search (`usePrSearch.ts`),
//! the marks of the projects All lists, and the picked pull request.
//!
//! Everything GitHub answers here comes out of one hourly budget every agent
//! shares, so nothing is read on hover, and nothing is polled while the window
//! is away or the page is shut.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use rune::Tx;
use ui_base::dray_core::github::{PrMark, PrMarkState};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::time::now_millis;
use ui_base::store::{LOCAL, Read, server_of_path};
use ui_base::{App, Value, json};

use crate::data::{self, repo_of};
use crate::inbox::{InboxRow, People, PrSearch, searched_owner};
use crate::prs::{
    PullRequest, Unavailable, branch_mark, in_repo, is_settling, mark_disagrees, marks_repo, marks_retry_delay,
    same_mark,
};
use crate::{Pane, State, start};

/// How old a search may be drawn from, and how often it is read again. Each is
/// one point of the budget, whatever it covers.
const SEARCH_MS: i64 = 60_000;
/// How long a project's marks count as fresh, and how often one with an open
/// pull request is read again.
const MARKS_FRESH_MS: i64 = 120_000;
const MARKS_POLL_MS: i64 = 29_000;
/// How long one key is waited on before the repo's next is asked as well.
const MARKS_ATTEMPT_MS: i64 = 20_000;
/// `gh` can hang on a dead network for minutes.
const MARKS_CALL_MS: i64 = 60_000;
const PULL_FRESH_MS: i64 = 30_000;
/// The picked one is asked about sooner while a check runs or GitHub is still
/// working out whether it merges.
const PULL_SETTLING_MS: i64 = 15_000;
const PULL_OPEN_MS: i64 = 60_000;

/// One key's marks, as last read.
#[derive(Default)]
pub struct Marks {
    pub prs: Option<Vec<PrMark>>,
    pub error: Option<Unavailable>,
    /// The error is new, and another checkout of the repo is still being asked.
    hushed: bool,
    at: i64,
    failures: u32,
    failed_at: i64,
    /// The read out now, by number, so one given up on can't land late.
    reading: Option<u64>,
    /// Asked for again while one was out.
    again: bool,
    /// The repo's other keys, asked in turn where this one can't answer.
    rest: Vec<String>,
    /// The branch whose own read asked for this one, and so needs no telling.
    except: Option<String>,
}

/// The pull requests of one branch, as last read.
#[derive(Default)]
pub struct PullRead {
    pub prs: Vec<PullRequest>,
    pub loading: bool,
    read: bool,
    at: i64,
    asked: i64,
    turn: u64,
}

/// Runs `f` after `ms`. Never, in a snapshot, whose clock stands still.
pub fn later(app: &App, ms: i64, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms.max(0) as u64));
        handle.update(f);
    });
}

fn now(app: &App) -> i64 {
    if app.handle().is_some() { now_millis() } else { app.now }
}

fn held(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

/// The page came on screen.
pub fn opened(app: &mut App) {
    let state = held(app);
    state.open = true;
    state.planned = None;
    // Both sides of the index are what a pull request is matched to its tasks by.
    app.read(Read::Settled);
    sync(app);
}

pub fn closed(app: &mut App) {
    let state = held(app);
    state.open = false;
    state.turn += 1;
}

/// Reads whatever the page now shows and does not hold fresh, then waits for
/// the next thing due. Called whenever a filter or the projects move.
pub fn sync(app: &mut App) {
    if !held(app).open {
        return;
    }
    if data::people(app) == People::All {
        let keys = data::plan(app).keys;
        // The same repos as before are the polls' business, failed ones too.
        if held(app).planned.as_ref() != Some(&keys) {
            held(app).planned = Some(keys);
            marks(app);
        }
    } else {
        held(app).planned = None;
        search(app, false);
    }
    pull(app, false);
    arm(app);
}

/// A machine came or went, and with it which keys All reads and where a task
/// would run. A search is GitHub's alone, so it is not asked again.
pub fn machines_moved(app: &mut App) {
    if data::people(app) == People::All {
        sync(app);
    } else if held(app).open {
        pull(app, false);
        arm(app);
    }
    start::models_moved(app);
}

/// The window is back in front: what the pause let go stale is read now.
pub fn returned(app: &mut App) {
    let now = now(app);
    let stale = |app: &App, key: &String| {
        let read = crate::state(app).marks.get(key);
        read.is_some_and(|m| m.open() && now - m.at >= MARKS_POLL_MS)
    };
    let due: Vec<_> = data::plan(app).keys.into_iter().filter(|k| stale(app, k)).collect();
    if held(app).open {
        force_marks(app, &due, None);
    }
    sync(app);
}

/// The server is back. Reads failed all the while it was gone, so their
/// back-off is forgotten.
pub fn reconnected(app: &mut App) {
    held(app).marks.values_mut().for_each(|m| m.failures = 0);
    if held(app).open {
        let keys = data::plan(app).keys;
        force_marks(app, &keys, None);
    }
    sync(app);
}

/// A pull request changed in `project`'s repo, or in one unknown. An answer
/// already on its way was asked before that, so it is not waited for. Off
/// screen it only stops counting as fresh.
pub fn changed(app: &mut App, project: Option<&str>) {
    let repo = project.and_then(|p| repo_of(app, p));
    let is = |key: &String| match project {
        Some(project) => key == project || (repo.is_some() && repo_of(app, key) == repo),
        None => true,
    };
    let plan = data::plan(app).keys;
    let held_keys = crate::state(app).marks.keys();
    let keys: BTreeSet<String> = held_keys.chain(&plan).filter(|k| is(k)).cloned().collect();
    let shown: Vec<_> = plan.into_iter().filter(|k| keys.contains(k)).collect();
    let state = held(app);
    for key in &keys {
        if let Some(read) = state.marks.get_mut(key) {
            read.at = 0;
            read.reading = None;
        }
        if !shown.contains(key) {
            state.refreshing.remove(key);
        }
    }
    if held(app).open {
        read_marks(app, &shown, None);
        arm(app);
    }
}

/// The picked pull request was written to: whichever list is up is read again.
pub fn written(app: &mut App) {
    if !held(app).open {
        return;
    }
    if data::people(app) == People::All {
        let key = held(app).picked.as_ref().map(|p| p.key.clone());
        return changed(app, key.as_deref());
    }
    search(app, true);
    arm(app);
}

/// What the page's own refresh reads: the list, whatever its age.
pub fn refresh(app: &mut App) {
    if data::people(app) == People::All {
        let keys = data::plan(app).keys;
        let state = held(app);
        for key in &keys {
            // Held from here on, so whichever read answers for its repo clears it.
            state.marks.entry(key.clone()).or_default();
            state.refreshing.insert(key.clone());
        }
        force_marks(app, &keys, None);
    } else {
        search(app, true);
    }
    arm(app);
}

fn arm(app: &mut App) {
    let now = now(app);
    let Some(due) = next_due(app) else { return };
    let state = held(app);
    state.turn += 1;
    let turn = state.turn;
    later(app, (due - now).max(250), move |app, _| {
        if held(app).turn == turn {
            tick(app);
        }
    });
}

/// The window being back is what starts the polls again, through [`sync`].
fn tick(app: &mut App) {
    if !held(app).open || !app.window.get().focused {
        return;
    }
    let now = now(app);
    if data::people(app) == People::All {
        let due = |app: &App, key: &str| mark_due(app, key).is_some_and(|at| at <= now);
        let keys: Vec<_> = data::plan(app).keys.into_iter().filter(|k| due(app, k)).collect();
        read_marks(app, &keys, None);
    } else if held(app).searched_at + SEARCH_MS <= now {
        search(app, true);
    }
    if pull_due(app).is_some_and(|at| at <= now) {
        pull(app, true);
    }
    arm(app);
}

fn next_due(app: &App) -> Option<i64> {
    let list = if data::people(app) == People::All {
        let keys = data::plan(app).keys;
        keys.iter().filter_map(|k| mark_due(app, k)).min()
    } else {
        Some(crate::state(app).searched_at + SEARCH_MS)
    };
    list.into_iter().chain(pull_due(app)).min()
}

pub fn mark_due(app: &App, key: &str) -> Option<i64> {
    let read = crate::state(app).marks.get(key)?;
    if reader(app, key).is_some() {
        return None;
    }
    let retry = (read.failures > 0).then(|| read.failed_at + marks_retry_delay(read.failures));
    // From the last try, or one that keeps failing would be due the moment it did.
    let poll = read.open().then(|| read.at.max(read.failed_at) + MARKS_POLL_MS);
    retry.into_iter().chain(poll).min()
}

/// The key now being read for `key`'s repo, itself or another holding it: its
/// answer is for them all.
fn reader(app: &App, key: &str) -> Option<String> {
    let marks = &crate::state(app).marks;
    if marks.get(key).is_some_and(|m| m.reading.is_some()) {
        return Some(key.into());
    }
    let reading = marks.iter().filter(|(_, m)| m.reading.is_some());
    let mut reading: Vec<_> = reading.collect();
    if reading.is_empty() {
        return None;
    }
    let repo = repo_of(app, key)?;
    reading.retain(|(k, _)| repo_of(app, k).as_ref() == Some(&repo));
    let last = reading.into_iter().max_by_key(|(_, m)| m.reading);
    last.map(|(k, _)| k.clone())
}

impl Marks {
    /// What the page says went wrong, once no other checkout can still answer.
    pub fn failed(&self) -> Option<&Unavailable> {
        self.error.as_ref().filter(|_| !self.hushed)
    }

    /// Only a repo with an open pull request can change without a word.
    fn open(&self) -> bool {
        let open = |m: &PrMark| m.state == PrMarkState::Open;
        self.prs.as_ref().is_some_and(|all| all.iter().any(open))
    }
}

/// Whether `who` is an organization, as any answer so far named it, which is
/// whether a pick searches `org:` or `user:`.
fn org_of(state: &State, who: Option<&str>) -> bool {
    let Some(who) = who else { return false };
    let same = |name: &str| name.eq_ignore_ascii_case(who);
    state.searches.values().any(|(a, _)| {
        a.orgs.iter().any(|o| same(o))
            || a.prs
                .iter()
                .any(|p| p.owner_is_org && same(p.repo.split('/').next().unwrap_or_default()))
    })
}

fn search(app: &mut App, force: bool) {
    let (Some(filter), Some(key)) = (data::people(app).filter(), data::search_key(app)) else {
        return;
    };
    let now = now(app);
    let owner = data::owner(app).map(str::to_string);
    let state = held(app);
    let fresh = state.searches.get(&key).is_some_and(|(_, at)| now - at < SEARCH_MS);
    if !force && fresh {
        state.searching = false;
        state.search_error = None;
        return answered(app);
    }
    state.searching = true;
    state.searched_at = now;
    let args = json!({ "owner": owner, "org": org_of(state, owner.as_deref()), "filter": filter });
    app.call("pr_search", args, move |app, reply, _| {
        let at = self::now(app);
        let found = reply
            .map_err(|e| Unavailable::of(&e))
            .and_then(|v| serde_json::from_value::<PrSearch>(v).map_err(|e| Unavailable::Other(e.to_string())));
        // One for a filter switched away from is kept, and never drawn here.
        let current = data::search_key(app).as_ref() == Some(&key);
        let state = held(app);
        let landed = found.is_ok();
        let error = match found {
            Ok(answer) => {
                state.searches.insert(key, (answer, at));
                None
            }
            Err(e) => Some(e),
        };
        if current {
            state.search_error = error;
            state.searching = false;
            if landed {
                answered(app);
            }
        }
    });
}

/// An answer is on screen: its owners join the menu, never to leave it, and its
/// repos are matched to checkouts here.
fn answered(app: &mut App) {
    let Some(answer) = data::answer(app) else { return };
    let owners: Vec<String> = std::iter::once(answer.viewer.clone())
        .chain(answer.prs.iter().map(searched_owner))
        .chain(answer.orgs.iter().cloned())
        .filter(|o| !o.is_empty())
        .collect();
    let state = held(app);
    for owner in owners {
        if !state.owners.contains(&owner) {
            state.owners.push(owner);
        }
    }
    checkouts(app);
}

/// Which checkouts hold the searched repos, and which of those are this space's.
/// git's remotes answer, any of them, so an SSH alias or a fork's upstream counts.
fn checkouts(app: &mut App) {
    let Some(answer) = data::answer(app) else { return };
    let repos: BTreeSet<_> = answer
        .prs
        .iter()
        .filter_map(|p| marks_repo(std::slice::from_ref(&p.mark)))
        .collect();
    let local = |paths: Vec<&str>| -> Vec<String> {
        let here = paths.into_iter().filter(|p| server_of_path(p) == LOCAL);
        here.map(str::to_string).collect()
    };
    let all = local(app.store.projects.iter().map(|p| p.path.as_str()).collect());
    let space = local(data::space_projects(app).into_iter().map(|p| p.path.as_str()).collect());
    if repos.is_empty() || space.is_empty() {
        held(app).space_repos.clear();
    }
    let mut ask = |at: usize, paths: Vec<String>, land: fn(&mut State, HashMap<String, String>)| {
        let args = (!repos.is_empty() && !paths.is_empty()).then(|| json!({ "paths": paths, "repos": repos }));
        // Only the last question counts: an answer to an older one is of other repos.
        if held(app).asked[at] == args {
            return;
        }
        held(app).asked[at] = args.clone();
        let Some(args) = args else { return };
        let mine = Some(args.clone());
        app.call("repo_checkouts", args, move |app, reply, _| {
            let state = held(app);
            if state.asked[at] != mine {
                return;
            }
            match reply.ok().and_then(|v| serde_json::from_value(v).ok()) {
                Some(found) => land(state, found),
                None => state.asked[at] = None,
            }
        });
    };
    ask(0, all, |state, found| state.checkouts = found);
    ask(1, space, |state, found| state.space_repos = found.into_keys().collect());
}

/// Reads the planned repos not held fresh.
fn marks(app: &mut App) {
    let now = now(app);
    let keys = data::plan(app).keys;
    let stale = |app: &App, key: &String| {
        let read = crate::state(app).marks.get(key);
        read.is_none_or(|m| m.prs.is_none() || m.error.is_some() || now - m.at >= MARKS_FRESH_MS)
    };
    let due: Vec<_> = keys.into_iter().filter(|k| stale(app, k)).collect();
    read_marks(app, &due, None);
}

/// Reads `keys` whatever their age, and one being read again once it lands,
/// since that was asked before whatever wants it now.
fn force_marks(app: &mut App, keys: &[String], except: Option<&str>) {
    for key in keys {
        if let Some(reader) = reader(app, key) {
            held(app).marks.get_mut(&reader).expect("being read").again = true;
        }
    }
    read_marks(app, keys, except);
}

/// Reads each repo once however many keys hold it: the answer is GitHub's, so
/// it is the same for them all. The key failing least is asked first, and the
/// others only where it can't answer, as is one whose repo is being read.
fn read_marks(app: &mut App, keys: &[String], except: Option<&str>) {
    let mut repos: Vec<(String, Vec<String>)> = Vec::new();
    for key in keys {
        if let Some(reader) = reader(app, key) {
            let read = held(app).marks.get_mut(&reader).expect("being read");
            if reader != *key && !read.rest.contains(key) {
                read.rest.push(key.clone());
            }
            continue;
        }
        let repo = repo_of(app, key).unwrap_or_else(|| key.clone());
        match repos.iter_mut().find(|(r, _)| *r == repo) {
            Some((_, keys)) => keys.push(key.clone()),
            None => repos.push((repo, vec![key.clone()])),
        }
    }
    for (_, mut keys) in repos {
        keys.sort_by_key(|k| crate::state(app).marks.get(k).map_or(0, |m| m.failures));
        read_mark(app, keys, except.map(str::to_string));
    }
}

/// Asks the first of `keys`, one repo's, and leaves it the rest to fall back on.
fn read_mark(app: &mut App, mut keys: Vec<String>, except: Option<String>) {
    if keys.is_empty() {
        return;
    }
    let key = keys.remove(0);
    let state = held(app);
    state.reads += 1;
    let turn = state.reads;
    let read = state.marks.entry(key.clone()).or_default();
    read.reading = Some(turn);
    read.again = false;
    read.except = except;
    read.rest = keys;
    let slow = key.clone();
    later(app, MARKS_ATTEMPT_MS, move |app, _| {
        let read = held(app).marks.get_mut(&slow).filter(|m| m.reading == Some(turn));
        let next = read.map(|m| (std::mem::take(&mut m.rest), m.except.clone()));
        if let Some((rest, except)) = next {
            read_mark(app, rest, except);
        }
    });
    let late = key.clone();
    later(app, MARKS_CALL_MS, move |app, _| {
        land_marks(app, &late, turn, Err(json!("Error: gh took too long to answer")));
    });
    let args = json!({ "cwd": key, "listing": true });
    app.call("pr_marks", args, move |app, reply, _| {
        land_marks(app, &key, turn, reply)
    });
}

fn land_marks(app: &mut App, key: &str, turn: u64, reply: Result<Value, Value>) {
    let now = now(app);
    let own = |m: &Marks| m.reading == Some(turn);
    if !held(app).marks.get(key).is_some_and(own) {
        return;
    }
    let answer = reply
        .map_err(|e| Unavailable::of(&e))
        .and_then(|v| serde_json::from_value::<Vec<PrMark>>(v).map_err(|e| Unavailable::Other(e.to_string())));
    let repo = repo_of(app, key);
    let shares = |app: &App, other: &String| repo.is_some() && repo_of(app, other) == repo;
    // Keys the page no longer lists too: one a refresh is waiting on would hold
    // the spinner for good.
    let known = crate::state(app).marks.keys().cloned();
    let mut keys: BTreeSet<_> = known.chain(data::plan(app).keys).filter(|k| shares(app, k)).collect();
    keys.insert(key.into());
    let sharing = keys.clone();
    let state = held(app);
    let own = state.marks.get_mut(key).expect("being read");
    let (except, rest) = (own.except.take(), std::mem::take(&mut own.rest));
    if answer.is_err() {
        // Only the key that failed: another of its repo may still answer.
        keys.retain(|k| k == key);
    }
    let (mut again, mut spins) = (false, false);
    let mut moved: Vec<(String, String)> = Vec::new();
    for other in keys {
        let read = state.marks.entry(other.clone()).or_default();
        if read.reading.is_some_and(|r| r != turn) {
            continue;
        }
        again |= std::mem::take(&mut read.again);
        read.reading = None;
        match &answer {
            Ok(prs) => {
                if let Some(before) = &read.prs {
                    let branches: BTreeSet<_> = before.iter().chain(prs).map(|m| m.head_ref_name.as_str()).collect();
                    let differs = |b: &&str| !same_mark(branch_mark(before, b), branch_mark(prs, b));
                    let told = branches.into_iter().filter(|b| except.as_deref() != Some(*b));
                    moved.extend(told.filter(differs).map(|b| (other.clone(), b.to_string())));
                }
                *read = Marks {
                    prs: Some(prs.clone()),
                    at: now,
                    ..Marks::default()
                };
            }
            // What was read before stays: a failed refresh is no pull request gone.
            Err(e) => {
                read.failures = if e.gave_up() { 0 } else { read.failures + 1 };
                read.failed_at = now;
                // One already said stays said while it is tried again.
                read.hushed |= read.error.is_none();
                read.error = Some(e.clone());
            }
        }
        spins |= state.refreshing.remove(&other);
    }
    let next = match (again, answer) {
        (true, _) => Some((std::iter::once(key.to_string()).chain(rest).collect(), None)),
        (false, Err(_)) if !rest.is_empty() => Some((rest, except)),
        _ => None,
    };
    if let Some((keys, except)) = next {
        let keys: Vec<String> = keys;
        if spins {
            state.refreshing.insert(keys[0].clone());
        }
        read_mark(app, keys, except);
    }
    if reader(app, key).is_none() {
        for (_, read) in held(app).marks.iter_mut().filter(|(k, _)| sharing.contains(*k)) {
            read.hushed = false;
        }
    }
    outdate_pulls(app, &moved);
    arm(app);
}

/// The list saw these branches change, so what the pane holds of them is old,
/// and the one on screen is read at once.
fn outdate_pulls(app: &mut App, moved: &[(String, String)]) {
    let hit = |(cwd, branch): &(String, String)| moved.iter().any(|(repo, b)| b == branch && in_repo(cwd, repo));
    for (key, read) in &mut held(app).pulls {
        if hit(key) {
            read.at = 0;
            // Asked before the change, so its answer is of before it.
            read.turn += std::mem::take(&mut read.loading) as u64;
        }
    }
    if held(app).open && pull_key(app).is_some_and(|key| hit(&key)) {
        pull(app, true);
    }
}

/// The pane's answer is the newer one: where the list's mark says otherwise,
/// that repo is read now rather than at its next poll.
fn check_mark(app: &mut App, cwd: &str, branch: &str) {
    let state = held(app);
    let Some(prs) = state.pulls.get(&(cwd.into(), branch.into())).map(|r| &r.prs) else {
        return;
    };
    let held_keys = state
        .marks
        .iter()
        .filter(|(key, m)| m.prs.is_some() && in_repo(cwd, key));
    let Some((key, read)) = held_keys.max_by_key(|(key, _)| key.len()) else {
        return;
    };
    let mark = branch_mark(read.prs.as_deref().unwrap_or_default(), branch);
    if !mark_disagrees(mark, prs) {
        return;
    }
    let key = key.clone();
    state.marks.get_mut(&key).expect("just found").at = 0;
    if data::plan(app).keys.contains(&key) {
        force_marks(app, &[key], Some(branch));
    }
}

/// A task the page started, ahead of the event that says so.
pub fn add_session(app: &mut App, item: SessionIndexItem) {
    if app.store.session(&item.session_id).is_none() {
        app.store.sessions.push(item);
        app.store.list_version += 1;
    }
}

/// Opens the pane on `row`, or shuts it.
pub fn pick(app: &mut App, row: Option<InboxRow>) {
    let state = held(app);
    let url = row.as_ref().map(|r| r.mark.url.clone());
    if let Some(row) = &row {
        state.cursor = Some(row.clone());
    }
    state.picked = row;
    if state.pane.url != url.clone().unwrap_or_default() {
        state.panes += 1;
        state.pane = Pane {
            id: state.panes,
            url: url.clone().unwrap_or_default(),
            ..Pane::default()
        };
    }
    if url.is_some() {
        app.read(Read::Settled);
        // Held from here on, wherever its repo is checked out meanwhile.
        let row = data::listing(app).picked;
        let machine = row.map(|row| data::machines(app, &row).initial);
        held(app).pane.machine.get_or_insert(machine.unwrap_or_default());
        pull(app, false);
        arm(app);
        start::seed(app);
        start::models(app);
    }
}

/// Where the picked pull request is read, and the branch it is read by.
fn pull_key(app: &App) -> Option<(String, String)> {
    let row = data::listing(app).picked?;
    Some((row.key, row.mark.head_ref_name))
}

/// The picked pull request's own read.
pub fn pull_read<'a>(app: &'a App, row: &InboxRow) -> Option<&'a PullRead> {
    crate::state(app)
        .pulls
        .get(&(row.key.clone(), row.mark.head_ref_name.clone()))
}

/// The picked pull request itself, once read.
pub fn picked_pull<'a>(app: &'a App, row: &InboxRow) -> Option<&'a PullRequest> {
    pull_read(app, row)?.prs.iter().find(|p| p.number == row.mark.number)
}

fn pull_due(app: &App) -> Option<i64> {
    let read = crate::state(app).pulls.get(&pull_key(app)?)?;
    if !read.prs.iter().any(|p| p.state == "OPEN") {
        return None;
    }
    let settling = read.prs.iter().any(is_settling);
    Some(read.asked + if settling { PULL_SETTLING_MS } else { PULL_OPEN_MS })
}

/// Reads the picked pull request, unless it is held fresh or is being read.
pub fn pull(app: &mut App, force: bool) {
    let Some(key) = pull_key(app) else { return };
    let now = now(app);
    let state = held(app);
    let read = state.pulls.entry(key.clone()).or_default();
    if !force && (read.loading || (read.read && now - read.at < PULL_FRESH_MS)) {
        return;
    }
    read.loading = true;
    read.asked = now;
    read.turn += 1;
    let turn = read.turn;
    let args = json!({ "cwd": key.0, "branch": key.1 });
    app.call("prs_for_branch", args, move |app, reply, _| {
        let at = self::now(app);
        let read = held(app).pulls.entry(key.clone()).or_default();
        if read.turn != turn {
            return;
        }
        read.loading = false;
        match reply
            .map_err(|e| Unavailable::of(&e))
            .and_then(|v| serde_json::from_value(v).map_err(|e| Unavailable::Other(e.to_string())))
        {
            Ok(prs) => {
                read.prs = prs;
                read.at = at;
                read.read = true;
                check_mark(app, &key.0, &key.1);
            }
            // The body says why: it makes this read of its own.
            Err(e) => log::warn!("prs_for_branch: {e:?}"),
        }
        arm(app);
    });
}
