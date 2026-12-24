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
use ui_base::{App, Value, json};

use crate::data::{self, repo_of};
use crate::inbox::{InboxRow, People, PrSearch, searched_owner};
use crate::prs::{PullRequest, Unavailable, is_settling, marks_repo, marks_retry_delay};
use crate::{Pane, State, start};

/// How old a search may be drawn from, and how often it is read again. Each is
/// one point of the budget, whatever it covers.
const SEARCH_MS: i64 = 60_000;
/// How long a project's marks count as fresh, and how often one with an open
/// pull request is read again.
const MARKS_FRESH_MS: i64 = 120_000;
const MARKS_POLL_MS: i64 = 29_000;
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
    at: i64,
    failures: u32,
    failed_at: i64,
    /// The read out now, by number, so one given up on can't land late.
    reading: Option<u64>,
    /// Asked for again while one was out.
    again: bool,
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
    held(app).open = true;
    settled(app);
    sync(app);
}

pub fn closed(app: &mut App) {
    let state = held(app);
    state.open = false;
    state.turn += 1;
}

/// Reads whatever the page now shows and does not hold fresh, then waits for
/// the next thing due. Called whenever a filter, the projects or the link moves.
pub fn sync(app: &mut App) {
    if !held(app).open {
        return;
    }
    if data::people(app) == People::All {
        marks(app, false);
    } else {
        search(app, false);
    }
    pull(app, false);
    arm(app);
}

/// What the page's own refresh reads: the list, whatever its age.
pub fn refresh(app: &mut App) {
    if data::people(app) == People::All {
        marks(app, true);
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
        read_marks(app, &keys);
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

fn mark_due(app: &App, key: &str) -> Option<i64> {
    let read = crate::state(app).marks.get(key)?;
    if read.reading.is_some() {
        return None;
    }
    if read.failures > 0 {
        return Some(read.failed_at + marks_retry_delay(read.failures));
    }
    let open = |m: &PrMark| matches!(m.state, PrMarkState::Open);
    let any = read.prs.as_ref()?.iter().any(open);
    any.then_some(read.at + MARKS_POLL_MS)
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
        let here = paths.into_iter().filter(|p| data::server_of(p).is_none());
        here.map(str::to_string).collect()
    };
    let all = local(app.store.projects.iter().map(|p| p.path.as_str()).collect());
    let space = local(data::space_projects(app).into_iter().map(|p| p.path.as_str()).collect());
    if repos.is_empty() {
        return;
    }
    if space.is_empty() {
        held(app).space_repos.clear();
    }
    let mut ask = |paths: Vec<String>, land: fn(&mut State, HashMap<String, String>)| {
        let args = json!({ "paths": paths, "repos": repos });
        let state = held(app);
        if paths.is_empty() || state.asked.contains(&args) {
            return;
        }
        // One for all the projects and one for the space's: older ones can't recur unseen.
        if state.asked.len() > 7 {
            state.asked.clear();
        }
        state.asked.push(args.clone());
        let mine = args.clone();
        app.call("repo_checkouts", args, move |app, reply, _| {
            let found = reply.ok().and_then(|v| serde_json::from_value(v).ok());
            match found {
                Some(found) => land(held(app), found),
                None => held(app).asked.retain(|a| *a != mine),
            }
        });
    };
    ask(all, |state, found| state.checkouts = found);
    ask(space, |state, found| state.space_repos = found.into_keys().collect());
}

fn marks(app: &mut App, force: bool) {
    let now = now(app);
    let keys = data::plan(app).keys;
    let stale = |app: &App, key: &String| {
        let read = crate::state(app).marks.get(key);
        force || read.is_none_or(|m| m.prs.is_none() || m.error.is_some() || now - m.at >= MARKS_FRESH_MS)
    };
    let due: Vec<_> = keys.into_iter().filter(|k| stale(app, k)).collect();
    if force {
        let state = held(app);
        for key in &due {
            state.refreshing.insert(key.clone());
            if let Some(read) = state.marks.get_mut(key) {
                read.again |= read.reading.is_some();
            }
        }
    }
    read_marks(app, &due);
}

/// Reads each key once, and each repo once however many keys hold it: the
/// answer is GitHub's, so it is the same for them all.
fn read_marks(app: &mut App, keys: &[String]) {
    let mut asked: Vec<String> = Vec::new();
    for key in keys {
        let repo = repo_of(app, key).unwrap_or_else(|| key.clone());
        let reading = held(app).marks.get(key).is_some_and(|m| m.reading.is_some());
        if !reading && !asked.contains(&repo) {
            asked.push(repo);
            read_mark(app, key.clone());
        }
    }
}

fn read_mark(app: &mut App, key: String) {
    let state = held(app);
    state.reads += 1;
    let turn = state.reads;
    let read = state.marks.entry(key.clone()).or_default();
    read.reading = Some(turn);
    read.again = false;
    let late = key.clone();
    later(app, MARKS_CALL_MS, move |app, _| {
        land_marks(app, &late, turn, Err(json!("gh took too long to answer")));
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
    let mut keys: Vec<_> = data::plan(app).keys.into_iter().filter(|k| shares(app, k)).collect();
    if !keys.iter().any(|k| k == key) {
        keys.push(key.into());
    }
    let state = held(app);
    let mut again = false;
    for other in keys {
        let read = state.marks.entry(other.clone()).or_default();
        if read.reading.is_some_and(|r| r != turn) {
            continue;
        }
        again |= std::mem::take(&mut read.again);
        read.reading = None;
        match &answer {
            Ok(prs) => {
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
                read.error = Some(e.clone());
            }
        }
        state.refreshing.remove(&other);
    }
    if again {
        state.refreshing.insert(key.into());
        read_mark(app, key.into());
    }
    arm(app);
}

/// Both sides of the index are what a pull request is matched to its tasks by.
fn settled(app: &mut App) {
    let args = json!({ "archived": true });
    app.call("list_session_index_items", args, |app, reply, _| {
        if let Ok(list) = reply {
            app.store.land_settled(list);
            start::models(app);
        }
    });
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
        state.pane = Pane {
            url: url.clone().unwrap_or_default(),
            ..Pane::default()
        };
    }
    if url.is_some() {
        settled(app);
        pull(app, false);
        arm(app);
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
        let read = held(app).pulls.entry(key).or_default();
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
            }
            // The body says why: it makes this read of its own.
            Err(e) => log::warn!("prs_for_branch: {e:?}"),
        }
        arm(app);
    });
}
