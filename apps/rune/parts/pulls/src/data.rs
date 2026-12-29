//! What the page shows, worked out from the store, the reader's picks and the
//! answers held in [`State`]. Pure: the reads themselves are in `reads`.

use std::collections::{BTreeSet, HashMap};

use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::github::PrMark;
use ui_base::dray_core::projects::Project;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::new_task::{Machines, repo_machines};
use ui_base::servers::kept::kept_repo;
use ui_base::store::{LOCAL, server_of_path};
use ui_base::{Action, App, Value};

use crate::inbox::{
    self, Checkout, InboxRow, People, PrSearch, PullsError, Reads, failed_read_repo, inbox_rows, pulls_reads,
    search_errors, sessions_for_pr, slug_repo,
};
use crate::prs::{Unavailable, marks_repo, pr_repo_slug, session_branch, slug_key, slug_of};
use crate::{State, state};

pub const PEOPLE: &str = "ade.pullsPeople";
pub const SCOPE: &str = "ade.pullsScope";
pub const OWNER: &str = "ade.pullsOwner";
pub const REPO: &str = "ade.pullsRepo";

pub fn people(app: &App) -> People {
    People::from_id(app.prefs.str(PEOPLE))
}

/// Every space's repos, rather than the one on screen's.
pub fn all_spaces(app: &App) -> bool {
    app.prefs.str(SCOPE) == Some("all")
}

pub fn owner(app: &App) -> Option<&str> {
    app.prefs.str(OWNER).filter(|o| !o.is_empty())
}

/// The space in force: the stored one while some project or the reader's own list names it.
fn space(app: &App) -> Option<&str> {
    let stored = app.prefs.str("ade.space")?;
    let declared = app.prefs.get("ade.spaces").and_then(Value::as_array);
    let held = declared.is_some_and(|d| d.iter().any(|s| s.as_str() == Some(stored)))
        || app.store.projects.iter().any(|p| p.space.as_deref() == Some(stored));
    held.then_some(stored)
}

pub fn space_projects(app: &App) -> Vec<&Project> {
    let space = space(app);
    let held = |p: &&Project| space.is_none() || p.space.as_deref() == space;
    app.store.projects.iter().filter(held).collect()
}

/// Whether the machine a key is on can't be asked. A `github:` one is this app's.
fn down(app: &App, key: &str) -> bool {
    !app.machines.servers.connected(server_of_path(key))
}

/// The repo a key's pull requests were last read from, `gh`'s spelling.
fn read_slug(app: &App, key: &str) -> Option<String> {
    pr_repo_slug(&marks_in(state(app), key)?.first()?.url)
}

/// The repos of tasks another session started, which every space shows.
fn task_repos(app: &App) -> Vec<&str> {
    let mut seen = BTreeSet::new();
    let child = |i: &&SessionIndexItem| {
        !i.archived
            && i.parent_session_id
                .as_ref()
                .is_some_and(|parent| *parent != i.session_id)
    };
    let tasks = app.store.sessions.iter().filter(child);
    tasks
        .map(|i| i.project_path.as_str())
        .filter(|p| seen.insert(*p))
        .collect()
}

fn project<'a>(app: &'a App, path: &str) -> Option<&'a Project> {
    app.store.projects.iter().find(|p| p.path == path)
}

/// The keys All reads, and the ones it can't.
pub fn plan(app: &App) -> Reads {
    if people(app) != People::All {
        return Reads::default();
    }
    let scope: Vec<&str> = if all_spaces(app) {
        app.store.projects.iter().map(|p| p.path.as_str()).collect()
    } else {
        space_projects(app).into_iter().map(|p| p.path.as_str()).collect()
    };
    let github = |remote: &str| remote.starts_with("github.com/");
    let remote = |key: &str| project(app, key).and_then(|p| p.remote.as_deref());
    // A task kept while its machine is down says which repo it was in.
    let kept = |key: &str| {
        let tasks = app.store.sessions.iter().filter(|i| i.project_path == key);
        tasks.filter_map(kept_repo).next().map(str::to_string)
    };
    let tasks = task_repos(app);
    let mut keys: Vec<String> = Vec::new();
    for key in scope.into_iter().chain(tasks.iter().copied()) {
        // A stopped checkout of a repo on another host has nothing to miss.
        let known = remote(key).is_none_or(github)
            || !down(app, key)
            || read_slug(app, key).is_some()
            || (tasks.contains(&key) && kept(key).is_some());
        if known && !keys.iter().any(|k| k == key) {
            keys.push(key.into());
        }
    }
    pulls_reads(
        &keys,
        |key| down(app, key),
        |key| {
            let remote = || remote(key).filter(|r| github(r)).map(str::to_string);
            read_slug(app, key).or_else(remote).or_else(|| kept(key))
        },
    )
}

/// The repo a key's marks were read as, by this page or the sidebar.
fn read_repo(app: &App, key: &str) -> Option<String> {
    let own = state(app).marks.get(key).and_then(|m| marks_repo(m.prs.as_deref()?));
    own.or_else(|| ui_prs::repo_of(app, key).map(str::to_string))
}

/// The repo a key is of, off its marks, its slug, or the project's own remote.
pub fn repo_of(app: &App, key: &str) -> Option<String> {
    let remote = || {
        project(app, key)
            .and_then(|p| p.remote.as_ref())
            .map(|r| r.to_lowercase())
    };
    read_repo(app, key).or_else(|| slug_repo(key)).or_else(remote)
}

pub fn marks_in<'a>(state: &'a State, key: &str) -> Option<&'a [PrMark]> {
    state.marks.get(key)?.prs.as_deref()
}

/// The search on screen: its filter and owner, which name its answer.
pub fn search_key(app: &App) -> Option<String> {
    let filter = people(app).filter()?;
    Some(format!("{filter}:{}", owner(app).unwrap_or_default()))
}

pub fn answer(app: &App) -> Option<&PrSearch> {
    state(app).searches.get(&search_key(app)?).map(|(answer, _)| answer)
}

/// The repos "This space" holds, as the search spells them.
fn space_repos(app: &App) -> BTreeSet<String> {
    let own = space_projects(app).into_iter().filter_map(|p| p.remote.clone());
    let tasks = task_repos(app).into_iter().filter_map(|key| repo_of(app, key));
    let found = state(app).space_repos.iter().cloned();
    found.chain(own).chain(tasks).map(|r| r.to_lowercase()).collect()
}

/// Everything one frame of the page draws from.
pub struct Listing {
    pub rows: Vec<InboxRow>,
    pub picked: Option<InboxRow>,
    pub loaded: bool,
    /// At least one repo has answered. Without it, an error says all there is.
    pub answered: bool,
    pub has_repos: bool,
    /// With the checkout that says so, or nothing for a search's.
    pub missing: Option<(Unavailable, String)>,
    pub errors: Vec<PullsError>,
    pub offline: Vec<String>,
    pub loading: bool,
}

pub fn listing(app: &App) -> Listing {
    let state = state(app);
    let search = people(app) != People::All;
    let plan = plan(app);
    let space = if search && !all_spaces(app) {
        Some(space_repos(app))
    } else {
        None
    };
    let rows = if search {
        searched_rows(app, space.as_ref())
    } else {
        inbox_rows(&plan.keys, |key| marks_in(state, key))
    };
    let picked = state.picked.as_ref().and_then(|picked| {
        let again = rows.iter().find(|r| r.mark.url == picked.mark.url);
        // One that left the list stays while its repo is still one the page reads.
        let held = match (&space, search) {
            (Some(space), _) => space.contains(&picked.repo),
            (None, true) => true,
            (None, false) => plan.keys.contains(&picked.key),
        };
        again.cloned().or_else(|| held.then(|| picked.clone()))
    });
    let error_for = |key: &String| state.marks.get(key).and_then(|m| m.failed());
    let missing = if !rows.is_empty() {
        None
    } else if search {
        let error = state.search_error.clone().filter(Unavailable::cli_missing);
        error.map(|e| (e, String::new()))
    } else {
        plan.keys
            .iter()
            .filter_map(|key| Some((error_for(key)?, key)))
            .find(|(e, _)| e.cli_missing())
            .map(|(e, key)| (e.clone(), key.clone()))
    };
    let errors = if search {
        search_errors(state.search_error.as_ref(), answer(app))
    } else {
        plan.keys
            .iter()
            .filter_map(|key| Some((key, error_for(key)?)))
            .filter(|(_, e)| matches!(e, Unavailable::Other(_)))
            .map(|(key, e)| read_error(app, key, e))
            .collect()
    };
    let (answered, failed) = if search {
        (answer(app).is_some(), state.search_error.is_some())
    } else {
        let any = |is: &dyn Fn(&String) -> bool| plan.keys.iter().any(is);
        (any(&|k| marks_in(state, k).is_some()), any(&|k| error_for(k).is_some()))
    };
    let mut offline: Vec<String> = Vec::new();
    // A stopped task machine is expected, so it goes unsaid.
    let away = plan.unnamed.iter().map(|key| server_of_path(key));
    for server in away.filter(|s| app.machines.servers.shown_offline(s)) {
        let name = app.cloud.server_name(server);
        if !offline.contains(&name) {
            offline.push(name);
        }
    }
    Listing {
        rows,
        picked,
        loaded: answered || failed,
        answered,
        has_repos: search || !plan.keys.is_empty(),
        missing,
        errors,
        offline,
        loading: if search {
            state.searching
        } else {
            !state.refreshing.is_empty()
        },
    }
}

fn searched_rows(app: &App, space: Option<&BTreeSet<String>>) -> Vec<InboxRow> {
    let checkouts = &state(app).checkouts;
    let row = |found: &inbox::SearchedPr| {
        let repo = marks_repo(std::slice::from_ref(&found.mark))?;
        if space.is_some_and(|s| !s.contains(&repo)) {
            return None;
        }
        Some(InboxRow {
            key: checkouts.get(&repo).cloned().unwrap_or_else(|| slug_key(&found.repo)),
            repo,
            listing: found.mark.listing.clone()?,
            mark: found.mark.clone(),
        })
    };
    answer(app).map_or_else(Vec::new, |a| a.prs.iter().filter_map(row).collect())
}

fn read_error(app: &App, key: &str, error: &Unavailable) -> PullsError {
    let project = project(app, key);
    let slug = slug_of(key);
    let folder = || key.rsplit('/').next().unwrap_or(key);
    // What its marks were last read as, which names a repo off github.com too.
    let read = read_slug(app, key);
    let remote = project
        .and_then(|p| p.remote.as_deref())
        .filter(|r| r.starts_with("github.com/"));
    PullsError {
        name: project.map_or_else(|| slug.unwrap_or_else(folder).to_string(), |p| p.name.clone()),
        repo: failed_read_repo(slug.or(read.as_deref()).or(remote)),
        error: error.clone(),
    }
}

/// Every task on a pull request, settled ones too, newest first.
pub fn sessions_for<'a>(app: &'a App, row: &InboxRow) -> Vec<&'a SessionIndexItem> {
    let items = app.store.sessions.iter().chain(app.store.settled.iter().flatten());
    sessions_for_pr(row, items, |key| repo_of(app, key))
}

/// Every session by its branch, worked out once a frame for the whole list.
pub fn by_branch(app: &App) -> HashMap<String, Vec<&SessionIndexItem>> {
    let mut by: HashMap<_, Vec<_>> = HashMap::new();
    let items = app.store.sessions.iter().chain(app.store.settled.iter().flatten());
    for item in items {
        if let Some(branch) = session_branch(item) {
            by.entry(branch).or_default().push(item);
        }
    }
    by
}

/// [`sessions_for`] out of [`by_branch`].
pub fn sessions_in<'a>(
    app: &App,
    row: &InboxRow,
    by: &HashMap<String, Vec<&'a SessionIndexItem>>,
) -> Vec<&'a SessionIndexItem> {
    let own = by.get(&row.mark.head_ref_name).into_iter().flatten().copied();
    sessions_for_pr(row, own, |key| repo_of(app, key))
}

/// Opens a task: a bot's as a tab in that bot's row, any other on its own.
pub fn opening(app: &App, item: &SessionIndexItem) -> Action {
    let id = item.session_id.clone();
    match bot_of(app, item) {
        Some(_) => Action::OpenTask { id, alone: false },
        None => Action::Open(id),
    }
}

/// The bot a session is a task of, however many tasks deep.
pub fn bot_of<'a>(app: &'a App, item: &SessionIndexItem) -> Option<&'a Bot> {
    item.parent_session_id.as_ref()?;
    let mut at = Some(item);
    for _ in 0..8 {
        let here = at?;
        if let Some(bot) = app.store.bot_at(&here.cwd) {
            return Some(bot);
        }
        let up = |id: &Option<String>| app.store.session(id.as_deref()?);
        at = up(&here.parent_session_id).or_else(|| up(&here.adopted_by));
    }
    None
}

/// What Start does about a checkout first: uses the one it was read through or
/// any other read as its repo, attaches one on disk nobody added, or clones. A
/// checkout known by its remote alone is not taken: its machine may be down.
pub fn checkout(app: &App, row: &InboxRow) -> Checkout {
    let projects = || app.store.projects.iter();
    let here = projects()
        .find(|p| p.path == row.key)
        .or_else(|| projects().find(|p| read_repo(app, &p.path).as_deref() == Some(&row.repo)));
    match (here, slug_of(&row.key)) {
        (Some(project), _) => Checkout::Here(project.path.clone()),
        (None, Some(slug)) => Checkout::Clone(slug.into()),
        (None, None) => Checkout::Attach(row.key.clone()),
    }
}

/// Where a pull request's task runs: its checkout's server, this one for a clone.
pub fn plan_server(plan: &Checkout) -> &str {
    match plan {
        Checkout::Here(path) | Checkout::Attach(path) => server_of_path(path),
        Checkout::Clone(_) => LOCAL,
    }
}

/// The machines a plain task on a pull request can run on, from the checkout it
/// would use anyway (`prMachines`).
pub fn machines(app: &App, row: &InboxRow) -> Machines {
    let plan = match checkout(app, row) {
        Checkout::Here(path) | Checkout::Attach(path) => Some(path),
        Checkout::Clone(_) => None,
    };
    let also = |p: &Project| p.path == row.key || Some(&p.path) == plan.as_ref();
    let initial = |_: &[Project], clones: &[Project]| plan.clone().or(clones.first().map(|p| p.path.clone()));
    repo_machines(app, &row.repo, also, initial)
}
