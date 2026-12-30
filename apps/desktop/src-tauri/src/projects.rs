use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::LazyLock,
};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::{fs, io::AsyncReadExt, process::Command, sync::Mutex};
use ts_rs::TS;

use crate::{
    binpath,
    events::now_rfc3339,
    git,
    github::{self, PrUnavailable},
    sink::Sink,
    store::{config_dir, read_json, write_atomic},
    Fail,
};

/// A directory the user attached, and the root a session runs in. Distinct from
/// [`crate::store::SessionIndexItem::project_path`], which records where a
/// session *did* run — a project can be detached without rewriting history.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// Canonicalized at attach time, so this is the only spelling of the path
    /// that ever reaches the index or the sidebar's grouping key.
    pub path: String,
    /// Folder name as of attaching. Cached so a project whose directory was
    /// since renamed or removed still has a label.
    pub name: String,
    /// Which space the project belongs to, or `None` for one nobody filed.
    /// The tag is the whole record of a space — there is no spaces file — so a
    /// space exists exactly while some project names it, and the last project
    /// leaving takes it with them.
    #[serde(default)]
    pub space: Option<String>,
    /// The repository this checkout is of, so one repo on several machines reads
    /// as one project. Read from git on every list and never saved, since a
    /// remote can change under us. Absent from a server older than this field
    /// and from a repo with no shared remote, both of which group on `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub remote: Option<String>,
    /// Where a bot's tasks in this project start by default (#1861): a
    /// machine's id from this server's list, or `boat` for a fresh sandbox on
    /// the reader's own Boat account. `None` is this machine. The composer and
    /// the phone keep their last pick instead; a bot names another machine
    /// where the reader asks or the work cannot run here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub runs_on: Option<String>,
    /// Which project launch reopens, and nothing else. It was the sort key too,
    /// which moved every picker's rows on each pick; order is now the file's
    /// own, set by the reader in Settings.
    pub last_selected: String,
    /// Fields a newer build wrote, carried back untouched: `SessionIndexItem`'s
    /// own `unknown` bargain, since this file is rewritten whole too.
    #[serde(flatten)]
    #[ts(skip)]
    pub unknown: serde_json::Map<String, serde_json::Value>,
}

static PROJECTS_LOCK: Mutex<()> = Mutex::const_new(());
const REMOTE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Resolves symlinks and drops any trailing slash, so `/x/proj` and `/x/proj/`
/// can't become two projects and split the sidebar's grouping. A leading `~/`
/// is the reader's home: typing a path on a server, they rarely know its
/// absolute spelling.
async fn canonical(path: &str) -> Result<String> {
    let expanded = match path.strip_prefix("~/") {
        Some(rest) => home()?.join(rest),
        None => PathBuf::from(path),
    };
    let resolved = crate::platform::canonicalize(&expanded)
        .await
        .with_context(|| format!("no such directory: {path}"))?;
    if !resolved.is_dir() {
        bail!("not a directory: {path}");
    }

    Ok(resolved.to_string_lossy().into_owned())
}

fn home() -> Result<PathBuf> {
    std::env::home_dir().context("could not resolve home directory")
}

/// Reads `projects.json` in the reader's own order. A missing or empty file
/// means no projects yet, not an error — same convention as the session index.
///
/// Unsorted on purpose: files written before order was manual were saved
/// most-recent-first, so that is simply where an existing list starts.
pub async fn read_projects() -> Result<Vec<Project>, Fail> {
    Ok(read_json(&projects_path().await?).await?)
}

/// Every attached project, each with its remote read off git.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_projects() -> Result<Vec<Project>, Fail> {
    refresh_remotes().await;
    Ok(with_remotes(read_projects().await?))
}

/// Each project's remote as last read. Shared rather than local to a command, so
/// a checkout another request attached while this one read still answers its own.
static REMOTES: LazyLock<std::sync::Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Default::default);

/// One checkout's remote. A stalled disk answers none rather than holding
/// everything back, and the checkout groups on its path until it recovers.
async fn refresh_remote(path: &str) {
    let found = tokio::time::timeout(REMOTE_WAIT, git::shared_remote(path)).await.ok().flatten();
    REMOTES.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_string(), found);
}

/// Every attached project's remote, one `git` at once per project. Every command
/// answering a list calls this first and takes the lock after: an answer is the
/// whole list and the client keeps the last to arrive, so git run after the write
/// let an older answer land last and put a removed project back.
async fn refresh_remotes() {
    let projects = read_projects().await.unwrap_or_default();
    futures_util::future::join_all(projects.iter().map(|p| refresh_remote(&p.path))).await;
}

fn with_remotes(projects: Vec<Project>) -> Vec<Project> {
    let remotes = REMOTES.lock().unwrap_or_else(|e| e.into_inner());
    projects
        .into_iter()
        .map(|project| Project { remote: remotes.get(&project.path).cloned().flatten(), ..project })
        .collect()
}

async fn projects_path() -> Result<std::path::PathBuf> {
    Ok(config_dir().await?.join("projects.json"))
}

/// Caller must hold `PROJECTS_LOCK`: this rewrites the whole file, so a
/// concurrent writer would drop the other's entry.
async fn write_projects(projects: &[Project]) -> Result<()> {
    write_atomic(&projects_path().await?, serde_json::to_string(projects)?).await
}

/// Attaches a directory at the end of the list and selects it. Re-attaching a known project is a
/// no-op apart from the selection, so the picker's "Attach" can double as
/// "switch to one I already have" without growing duplicates.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn add_project(path: &str) -> Result<Vec<Project>, Fail> {
    let path = canonical(path).await?;
    refresh_remotes().await;
    refresh_remote(&path).await;

    let _guard = PROJECTS_LOCK.lock().await;
    let _across = crate::store::lock_across_processes("projects.json").await;
    let mut projects = read_projects().await?;
    let now = now_rfc3339();

    match projects.iter_mut().find(|p| p.path == path) {
        Some(existing) => existing.last_selected = now,
        None => projects.push(Project {
            name: basename(&path),
            path,
            space: None,
            remote: None,
            runs_on: None,
            last_selected: now,
            unknown: Default::default(),
        }),
    }

    write_projects(&projects).await?;

    Ok(with_remotes(projects))
}

/// Detaches a project. Sessions that ran in it are untouched — they keep their
/// own recorded paths and stay in the sidebar.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn remove_project(path: &str) -> Result<Vec<Project>, Fail> {
    refresh_remotes().await;
    let _guard = PROJECTS_LOCK.lock().await;
    let _across = crate::store::lock_across_processes("projects.json").await;
    let mut projects = read_projects().await?;

    projects.retain(|p| p.path != path);
    write_projects(&projects).await?;

    Ok(with_remotes(projects))
}

/// Stamps a project as the most recently selected, which is what launch
/// reopens. Order is untouched. Unknown paths are ignored rather than inserted —
/// attaching is [`add_project`]'s job.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_last_selected_project(path: &str) -> Result<(), Fail> {
    let _guard = PROJECTS_LOCK.lock().await;
    let _across = crate::store::lock_across_processes("projects.json").await;
    let mut projects = read_projects().await?;

    let Some(project) = projects.iter_mut().find(|p| p.path == path) else {
        return Ok(());
    };

    project.last_selected = now_rfc3339();

    Ok(write_projects(&projects).await?)
}

/// Files a project under a space, or clears it with `None`. A blank name is
/// the same as clearing: an empty string would draw a nameless entry in the
/// switcher that nothing could ever be moved out of.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_project_space(path: &str, space: Option<String>) -> Result<Vec<Project>, Fail> {
    refresh_remotes().await;
    let _guard = PROJECTS_LOCK.lock().await;
    let _across = crate::store::lock_across_processes("projects.json").await;
    let mut projects = read_projects().await?;

    // By index, not `iter_mut().find()`: the borrow checker will not let the
    // not-found arm hand the list back while a mutable borrow of it is alive.
    let Some(i) = projects.iter().position(|p| p.path == path) else {
        return Ok(with_remotes(projects));
    };

    projects[i].space = normalize_space(space);
    write_projects(&projects).await?;

    Ok(with_remotes(projects))
}

/// The machine a bot's tasks in project `path` start on: a machine id, `boat`,
/// or `None` for this machine. An id this server does not list is refused,
/// since a task sent there would fail long after the pick was made.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_project_runs_on(path: &str, runs_on: Option<String>) -> Result<Vec<Project>, Fail> {
    let runs_on = runs_on.map(|m| m.trim().to_string()).filter(|m| !m.is_empty() && m != RUNS_HERE);
    #[cfg(any(feature = "serve", feature = "desktop"))]
    crate::byo_boat::plugin::ensure_loaded().await;
    #[cfg(any(feature = "serve", feature = "desktop"))]
    if let Some(machine) = runs_on.as_deref().filter(|m| crate::byo_boat::sandbox::Provider::parse(m).is_none()) {
        if !crate::machines::load().await.iter().any(|s| s.id == machine) {
            return Err(anyhow!("this server lists no machine {machine}").into());
        }
    }
    refresh_remotes().await;
    let _guard = PROJECTS_LOCK.lock().await;
    let _across = crate::store::lock_across_processes("projects.json").await;
    let mut projects = read_projects().await?;
    let Some(i) = projects.iter().position(|p| p.path == path) else {
        return Err(anyhow!("no project at {path}").into());
    };
    projects[i].runs_on = runs_on;
    write_projects(&projects).await?;
    Ok(with_remotes(projects))
}

/// [`Project::runs_on`] for the project at `path`, however the caller spelled it.
pub async fn runs_on_for(path: &str) -> Option<String> {
    let path = canonical(path).await.unwrap_or_else(|_| path.to_string());
    read_projects().await.ok()?.into_iter().find(|p| p.path == path)?.runs_on
}

/// [`Project::runs_on`]'s word for a fresh sandbox on the reader's own Boat account;
/// `instabox`, `agent37` and `e2b` name theirs the same way.
pub const RUNS_ON_BOAT: &str = "boat";
/// `--machine`'s word for this machine, past any project default.
pub const RUNS_HERE: &str = "here";

/// Steps a project `delta` places in the order every picker draws. Past either
/// end is a no-op rather than a wrap, matching the spaces list beside it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn move_project(path: &str, delta: isize) -> Result<Vec<Project>, Fail> {
    refresh_remotes().await;
    let _guard = PROJECTS_LOCK.lock().await;
    let _across = crate::store::lock_across_processes("projects.json").await;
    let mut projects = read_projects().await?;

    if move_by(&mut projects, path, delta) {
        write_projects(&projects).await?;
    }

    Ok(with_remotes(projects))
}

/// The edit [`move_project`] makes, split from the file so it can be tested.
/// Answers whether anything moved.
fn move_by(projects: &mut Vec<Project>, path: &str, delta: isize) -> bool {
    let Some(from) = projects.iter().position(|p| p.path == path) else {
        return false;
    };
    let to = from as isize + delta;
    if delta == 0 || to < 0 || to >= projects.len() as isize {
        return false;
    }
    let project = projects.remove(from);
    projects.insert(to as usize, project);
    true
}

/// A blank name is the same as no space: an empty string would draw a nameless
/// entry in the switcher that nothing could ever be moved out of.
pub(crate) fn normalize_space(space: Option<String>) -> Option<String> {
    space.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The edit [`retag_space`] makes, to projects and bots alike, split from the
/// files so it can be tested without a `~/.dray` to write into. Answers whether
/// anything moved.
pub(crate) fn retag<'a>(tags: impl Iterator<Item = &'a mut Option<String>>, from: &str, to: Option<String>) -> bool {
    let to = normalize_space(to);
    let mut moved = false;

    for tag in tags {
        if tag.as_deref() != Some(from) {
            continue;
        }
        tag.clone_from(&to);
        moved = true;
    }

    moved
}

/// Moves every project and bot filed under one space to another, or out of any
/// space with `None` — a rename and a removal being the same operation.
///
/// One call rather than one per project, and that is the whole point: the
/// caller's own record of which spaces exist is updated beside this, so a run
/// of writes half of which failed would leave tags and that record describing
/// different worlds. Here it is one read, one edit and one write under the
/// lock, so it either all lands or none of it does.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn retag_space(from: &str, to: Option<String>, sink: Sink) -> Result<Vec<Project>, Fail> {
    crate::bots::retag_bots(from, to.clone(), &sink).await?;
    refresh_remotes().await;
    let _guard = PROJECTS_LOCK.lock().await;
    let _across = crate::store::lock_across_processes("projects.json").await;
    let mut projects = read_projects().await?;

    // A space nobody had filled yet carries no tag, so changing nothing is the
    // ordinary path for renaming one — and a rewrite that moves no value is one
    // every other reader of this file has to survive for no reason.
    if retag(projects.iter_mut().map(|p| &mut p.space), from, to) {
        write_projects(&projects).await?;
    }

    Ok(with_remotes(projects))
}

// ── attaching from GitHub ─────────────────────────────────────────────────────

/// Where a picked repo is cloned, under the reader's real home — never
/// `DRAY_HOME`, which moves Dray's data, where a clone is the reader's work.
const CLONE_DIR: &str = "dray";
/// Under `CLONE_DIR`, where a clone runs until it is finished. Never a clone's
/// own root, so `local_copies` passes over it.
const STAGING_DIR: &str = ".cloning";

/// A repository the signed-in `gh` user can reach.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct GithubRepo {
    /// `owner/name`.
    pub slug: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Where it already lives on this machine: an attached project, or a
    /// directory in `~/dray` whose GitHub remote names it. Picking one of these
    /// attaches it rather than cloning again.
    #[serde(default)]
    pub path: Option<String>,
}

/// One line of git's progress while a repo clones.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
pub struct CloneProgress {
    pub slug: String,
    pub line: String,
}

/// Every repository the signed-in `gh` user can reach — own, collaborator,
/// organisation member — newest push first, with the ones already on this
/// machine moved to the front.
///
/// Fails the way the PR panel's read does, so a missing or logged-out `gh`
/// arrives typed and the dialog draws the same setup reading.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn github_repos() -> Result<Vec<GithubRepo>, PrUnavailable> {
    let home = home().map_err(|e| PrUnavailable::Other(e.to_string()))?;
    let out = github::gh(
        &home.to_string_lossy(),
        &[
            "api",
            "--paginate",
            "user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member",
            "--jq",
            ".[] | {slug: .full_name, description}",
        ],
    )
    .await
    .map_err(github::unavailable)?;

    let mut repos = out
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(serde_json::from_str::<GithubRepo>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| PrUnavailable::Other(format!("could not read gh's answer: {e}")))?;

    let here = local_copies(&home).await;
    for repo in &mut repos {
        repo.path = here.get(&repo.slug.to_lowercase()).cloned();
    }
    // Stable, so each half keeps gh's newest-first order.
    repos.sort_by_key(|repo| repo.path.is_none());

    Ok(repos)
}

/// Whether this machine's own `gh` can reach a repository, which is what
/// cloning it here needs. Never an error: the composer reads each answer as a
/// line under it, and `Unknown` sends anyway, leaving the clone to say why.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepoAccess {
    Ok,
    NoCli,
    NotAuthenticated,
    /// Signed in, and GitHub answers 404: a private repo this account can't see
    /// reads the same as one that does not exist.
    NoAccess,
    Unknown { detail: String },
}

/// Bounds the one `gh api` call, since the composer is waiting on it.
const ACCESS_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// One `gh api repos/<slug>` with this machine's sign-in, about 300ms.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn github_repo_access(slug: String) -> RepoAccess {
    if repo_name(&slug).is_none() {
        return RepoAccess::Unknown { detail: format!("not a GitHub repository: {slug}") };
    }
    let Ok(home) = home() else {
        return RepoAccess::Unknown { detail: "no home directory".into() };
    };
    let route = format!("repos/{slug}");
    let home = home.to_string_lossy();
    let args = ["api", route.as_str(), "--jq", ".full_name"];
    let asked = github::gh(&home, &args);
    let access = match tokio::time::timeout(ACCESS_WAIT, asked).await {
        Err(_) => RepoAccess::Unknown { detail: "GitHub took too long to answer".into() },
        Ok(Ok(_)) => RepoAccess::Ok,
        Ok(Err(message)) => access_of(message),
    };
    // With no usable `gh` the clone falls back to plain git over https
    // (`github_clone_command`), which reaches a public repo anyway.
    if matches!(access, RepoAccess::NoCli | RepoAccess::NotAuthenticated) && public(&slug).await {
        return RepoAccess::Ok;
    }
    access
}

/// Whether git reaches `slug` over https with no credential: a public repo.
/// Prompting is off, so a private one fails rather than asking.
async fn public(slug: &str) -> bool {
    let url = format!("https://github.com/{slug}.git");
    let probe = Command::new("git")
        .args(["ls-remote", "--exit-code", &url, "HEAD"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("GCM_INTERACTIVE", "never")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    matches!(tokio::time::timeout(ACCESS_WAIT, probe).await, Ok(Ok(status)) if status.success())
}

fn access_of(message: String) -> RepoAccess {
    match github::unavailable(message) {
        PrUnavailable::NoCli => RepoAccess::NoCli,
        PrUnavailable::NotAuthenticated => RepoAccess::NotAuthenticated,
        PrUnavailable::Other(m) if m.contains("HTTP 404") => RepoAccess::NoAccess,
        // A token revoked on github.com: gh still thinks it is signed in.
        PrUnavailable::Other(m) if m.contains("HTTP 401") => RepoAccess::NotAuthenticated,
        PrUnavailable::Other(detail) => RepoAccess::Unknown { detail },
        other => RepoAccess::Unknown { detail: format!("{other:?}") },
    }
}

/// Lowercased `owner/name` → where that repo already lives here. Attached
/// projects are read first and win, being the copy the reader chose.
async fn local_copies(home: &Path) -> HashMap<String, String> {
    let mut dirs: Vec<String> = read_projects()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.path)
        .collect();
    let attached = dirs.len();
    if let Ok(mut entries) = fs::read_dir(home.join(CLONE_DIR)).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            dirs.push(entry.path().to_string_lossy().into_owned());
        }
    }

    let slugs = futures_util::future::join_all(dirs.iter().enumerate().map(|(i, dir)| async move {
        if i < attached { git::github_slug(dir).await } else { clone_of(dir).await }
    }))
    .await;
    let mut found = HashMap::new();
    for (dir, slug) in dirs.into_iter().zip(slugs) {
        if let Some(slug) = slug {
            found.entry(slug.to_lowercase()).or_insert(dir);
        }
    }
    found
}

/// Clones `slug` into `~/dray/<name>` and attaches it, emitting git's progress
/// as `clone_progress` while it runs.
///
/// A folder already there is attached where it is a clone of `slug` — the
/// reader cloned it before, or picked it twice — and refused otherwise, since
/// cloning beside it is impossible and over it would destroy something.
#[cfg_attr(feature = "desktop", tauri::command)]
///
/// A `gitlab:host/group/project` key clones the GitLab project through glab,
/// the pull requests page's Start session on a merge request with no checkout.
pub async fn clone_github_repo(slug: String, sink: Sink) -> Result<Vec<Project>, Fail> {
    let gitlab = crate::gitlab::key_of(&slug);
    let name = match &gitlab {
        Some(project) => gitlab_repo_name(project),
        None => repo_name(&slug),
    }
    .ok_or_else(|| anyhow!("not a GitHub or GitLab repository: {slug}"))?;
    let parent = home()?.join(CLONE_DIR);
    let dir = parent.join(name);
    let path = dir.to_string_lossy().into_owned();
    let shown = format!("~/{CLONE_DIR}/{name}");

    if fs::try_exists(&dir).await.unwrap_or(false) {
        if let Some(project) = &gitlab {
            let key = format!("{}/{}", project.host, project.path);
            let keys = git::remote_keys(&path).await;
            return match keys.first() {
                _ if keys.iter().any(|k| crate::gitlab::names_project(k, project)) => add_project(&path).await,
                Some(found) => Err(anyhow!("{shown} already holds {found}. Move it aside, or attach it by path.").into()),
                None => Err(anyhow!("{shown} already exists and is not a clone of {key}. Move it aside, or attach it by path.").into()),
            };
        }
        return match clone_of(&path).await {
            Some(found) if found.eq_ignore_ascii_case(&slug) => add_project(&path).await,
            Some(found) => {
                Err(anyhow!("{shown} already holds {found}. Move it aside, or attach it by path.").into())
            }
            None => Err(anyhow!(
                "{shown} already exists and is not a clone of {slug}. Move it aside, or attach it by path."
            )
            .into()),
        };
    }

    // Cloned beside the destination and renamed in, so `~/dray/<name>` only
    // ever holds a finished clone: a half-downloaded or failed one is never
    // listed as Cloned or attached by a second pick. A leftover from a clone
    // that was killed is cleared first, or every retry fails on it; one clone
    // per name at a time is what makes that clearing safe.
    let Some(_running) = Running::claim(name) else {
        return Err(anyhow!("{shown} is already being cloned.").into());
    };
    let staging = parent.join(STAGING_DIR).join(name);
    let _ = fs::remove_dir_all(&staging).await;
    fs::create_dir_all(staging.parent().unwrap_or(&parent)).await.map_err(anyhow::Error::from)?;
    let command = match &gitlab {
        Some(project) => crate::gitlab::clone_command(project, &staging).await.map(|c| (c, true)),
        None => github_clone_command(&slug, &staging).await,
    };
    let (command, signed_in) = command.map_err(|e| anyhow!(e))?;
    clone(command, &slug, &sink).await.map_err(|said| match gitlab {
        None if github::dead_login(&said) => anyhow!("GitHub no longer accepts that machine's sign-in. Sign in to GitHub again."),
        None if github::unreadable(&said) => anyhow!(unreadable_repo(&slug, signed_in)),
        _ => anyhow!(said),
    })?;
    fs::rename(&staging, &dir).await.map_err(|e| anyhow!("could not move the clone into {shown}: {e}"))?;
    add_project(&path).await
}

/// The composer's pick of a machine without the project yet, `/:attach/<remote>`,
/// as `attachPick.ts` spells it. A draft saved on one names no folder.
pub const ATTACH_PICK: &str = "/:attach/";

/// Where a draft saved on an attach pick runs: the repo cloned here and
/// attached, as the app's send does. `None` for any other path.
pub async fn clone_attach_pick(path: &str, sink: Sink) -> Result<Option<String>, Fail> {
    let Some(remote) = path.strip_prefix(ATTACH_PICK) else { return Ok(None) };
    let slug = remote
        .strip_prefix("github.com/")
        .filter(|slug| repo_name(slug).is_some())
        .ok_or_else(|| anyhow!("only a GitHub project can be added to a machine: {remote}"))?;
    let list = clone_github_repo(slug.to_string(), sink).await?;
    list.into_iter()
        .find(|p| p.remote.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(remote)))
        .map(|p| Some(p.path))
        .ok_or_else(|| anyhow!("{slug} was cloned but is not listed").into())
}

/// A clone into `~/dray/<name>` in flight, released on drop so a failed or
/// cancelled clone frees the name too.
struct Running(String);

static RUNNING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

impl Running {
    fn claim(name: &str) -> Option<Running> {
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if running.iter().any(|n| n == name) {
            return None;
        }
        running.push(name.to_string());
        Some(Running(name.to_string()))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.lock().unwrap_or_else(|e| e.into_inner()).retain(|n| n != &self.0);
    }
}

/// The GitHub repo `dir` is a clone of, read only where `dir` is a repository's
/// own root. A plain folder inside some other checkout answers that checkout's
/// remote, and attaching it would put sessions in a subfolder.
async fn clone_of(dir: &str) -> Option<String> {
    if !fs::try_exists(Path::new(dir).join(".git")).await.unwrap_or(false) {
        return None;
    }
    git::github_slug(dir).await
}

/// The name half of `owner/name`, or `None` unless both halves are spelled the
/// way GitHub allows: the name becomes a directory and the slug an argument to
/// `gh`, so a `..` or a leading `-` must never reach either.
fn repo_name(slug: &str) -> Option<&str> {
    let (owner, name) = slug.split_once('/')?;
    (fits(owner) && fits(name)).then_some(name)
}

fn fits(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.starts_with('-')
        && segment != "."
        && segment != ".."
        && segment.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// A GitLab project's directory name, its last path segment, where the host
/// and every segment are spelled as [`repo_name`] requires. The host's port,
/// as glab names `localhost:8929`, is no part of that spelling.
fn gitlab_repo_name(project: &crate::gitlab::Project) -> Option<&str> {
    let all_fit = fits(git::without_port(&project.host)) && project.path.split('/').all(fits);
    all_fit.then(|| project.path.rsplit('/').next()).flatten()
}

/// `gh repo clone`, on gh's own protocol and login, or plain git over https
/// with no login.
/// And whether GitHub is signed in here, for a refusal to say.
async fn github_clone_command(slug: &str, dir: &Path) -> Result<(Command, bool), String> {
    let gh = binpath::gh().await;
    // A GitHub login reaches private repos; with none, `gh` refuses even a
    // public one, which plain git over https clones. A Cloud machine without
    // the GitHub App is exactly that (#1820).
    let signed_in = match &gh {
        Some(bin) => Command::new(bin)
            .args(["auth", "token"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .is_ok_and(|s| s.success()),
        None => false,
    };
    let mut command = match (&gh, signed_in) {
        (Some(bin), true) => {
            let mut c = Command::new(bin);
            // git writes progress to a terminal alone unless asked.
            c.args(["repo", "clone", slug]).arg(dir).args(["--", "--progress"]);
            c
        }
        (_, false) => {
            let mut c = Command::new("git");
            c.args(["clone", "--progress", &format!("https://github.com/{slug}.git")]).arg(dir);
            c
        }
        (None, true) => return Err(github::NO_CLI.into()),
    };
    command.env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1");
    Ok((command, signed_in))
}

/// Said in place of git's "could not read Username" and gh's GraphQL error.
fn unreadable_repo(slug: &str, signed_in: bool) -> String {
    match signed_in {
        true => format!("the GitHub account signed in on that machine can't read {slug}. Give it access on GitHub, or sign in to one that has it."),
        false => format!("{slug} is private or doesn't exist, and that machine isn't signed in to GitHub."),
    }
}

/// Runs a clone, streaming git's progress as `clone_progress`. `Err` is the
/// tail of what the CLI and git said, the sentence the reader would have seen
/// in a terminal.
async fn clone(mut command: Command, slug: &str, sink: &Sink) -> Result<(), String> {
    let mut child = command
        // A credential prompt nobody can answer is a clone that never returns.
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("could not run the clone: {e}"))?;

    let mut stderr = child.stderr.take().ok_or("the clone gave no stderr")?;
    let mut buf = [0u8; 4096];
    let mut pending = String::new();
    // Lines ended by `\n` are messages; `\r` ends a progress redraw, which is
    // shown live and never kept for the error.
    let mut said: Vec<String> = Vec::new();
    loop {
        let n = stderr.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        pending.push_str(&String::from_utf8_lossy(&buf[..n]));
        while let Some(end) = pending.find(['\r', '\n']) {
            let message = pending.as_bytes()[end] == b'\n';
            let line = pending[..end].trim().to_string();
            pending.drain(..=end);
            if line.is_empty() {
                continue;
            }
            let _ = sink.emit("clone_progress", CloneProgress { slug: slug.to_string(), line: line.clone() });
            if message && !line.starts_with("Cloning into") {
                said.push(line);
            }
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    let tail = said[said.len().saturating_sub(4)..].join("\n");
    Err(if tail.is_empty() { "the clone failed".to_string() } else { tail })
}

/// Trailing path segment. Mirrors the frontend's `basename` so a project's
/// cached label matches what the UI would derive from the path.
pub(crate) fn basename(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or(path.to_string(), |name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_an_attach_pick_clones_and_only_from_github() {
        let sink = || Sink::new(|_, _| {});
        assert!(clone_attach_pick("/home/me/code/app", sink()).await.unwrap().is_none());
        assert!(clone_attach_pick("/:attach/gitlab.com/a/b", sink()).await.is_err());
        assert!(clone_attach_pick("/:attach/github.com/../x", sink()).await.is_err());
    }

    /// Each sentence as `gh` 2.106 prints it, captured live.
    #[test]
    fn repo_access_reads_ghs_own_sentences() {
        assert_eq!(access_of("gh: Not Found (HTTP 404)".into()), RepoAccess::NoAccess);
        assert_eq!(access_of("gh: Bad credentials (HTTP 401)".into()), RepoAccess::NotAuthenticated);
        assert_eq!(
            access_of("To get started with GitHub CLI, please run:  gh auth login".into()),
            RepoAccess::NotAuthenticated
        );
        assert_eq!(access_of(github::NO_CLI.into()), RepoAccess::NoCli);
        assert!(matches!(access_of("dial tcp: i/o timeout".into()), RepoAccess::Unknown { .. }));
    }

    #[test]
    fn a_list_takes_each_projects_remote_and_none_for_a_path_not_read() {
        REMOTES.lock().unwrap().insert("/remotes-a".to_string(), Some("github.com/x/y".to_string()));
        let list = with_remotes(vec![filed("/remotes-a", None), filed("/remotes-b", None)]);
        assert_eq!(list[0].remote.as_deref(), Some("github.com/x/y"));
        assert_eq!(list[1].remote, None);
    }

    #[test]
    fn rewriting_the_list_keeps_what_a_newer_build_wrote() {
        let project: Project =
            serde_json::from_str(r#"{"path":"/a","name":"a","lastSelected":"","fromLater":true}"#).unwrap();
        assert_eq!(serde_json::to_value(&project).unwrap()["fromLater"], true);
    }

    #[test]
    fn a_project_written_before_spaces_existed_still_reads() {
        // The file is rewritten whole, so one entry failing to parse is the
        // whole index of projects gone.
        let project: Project = serde_json::from_str(
            r#"{"path":"/a","name":"a","lastSelected":"2026-08-01T00:00:00Z"}"#,
        )
        .unwrap();

        assert_eq!(project.space, None);
    }

    fn filed(path: &str, space: Option<&str>) -> Project {
        Project {
            path: path.into(),
            name: path.into(),
            space: space.map(Into::into),
            remote: None,
            runs_on: None,
            last_selected: "2026-08-01T00:00:00Z".into(),
            unknown: Default::default(),
        }
    }

    #[test]
    fn move_by_steps_one_place_and_stops_at_the_ends() {
        let paths = |ps: &[Project]| ps.iter().map(|p| p.path.clone()).collect::<Vec<_>>();
        let mut projects = vec![filed("/a", None), filed("/b", None), filed("/c", None)];

        assert!(move_by(&mut projects, "/c", -1));
        assert_eq!(paths(&projects), ["/a", "/c", "/b"]);
        assert!(!move_by(&mut projects, "/a", -1));
        assert!(!move_by(&mut projects, "/b", 1));
        assert!(!move_by(&mut projects, "/missing", 1));
        assert_eq!(paths(&projects), ["/a", "/c", "/b"]);
    }

    #[test]
    fn retag_moves_one_space_and_leaves_the_rest() {
        let mut projects = vec![
            filed("/a", Some("Work")),
            filed("/b", Some("Personal")),
            filed("/c", None),
            filed("/d", Some("Work")),
        ];

        assert!(retag(projects.iter_mut().map(|p| &mut p.space), "Work", Some("Client".into())));
        let spaces: Vec<_> = projects.iter().map(|p| p.space.as_deref()).collect();
        assert_eq!(spaces, [Some("Client"), Some("Personal"), None, Some("Client")]);
    }

    #[test]
    fn retag_to_nothing_is_how_a_space_is_removed() {
        let mut projects = vec![filed("/a", Some("Work")), filed("/b", Some("Personal"))];

        assert!(retag(projects.iter_mut().map(|p| &mut p.space), "Work", None));
        assert_eq!(projects[0].space, None);
        assert_eq!(projects[1].space.as_deref(), Some("Personal"));
    }

    #[test]
    fn retagging_a_space_no_project_carries_writes_nothing() {
        // A space made and not yet filled is renamed in the caller's own list
        // alone, so the file must not be rewritten to change nothing.
        let mut projects = vec![filed("/a", Some("Work"))];

        assert!(!retag(projects.iter_mut().map(|p| &mut p.space), "Empty", Some("Renamed".into())));
        assert_eq!(projects[0].space.as_deref(), Some("Work"));
    }

    #[test]
    fn a_blank_name_files_a_project_under_nothing() {
        // Otherwise the switcher draws a nameless entry nothing can leave.
        assert_eq!(normalize_space(Some("  ".into())), None);
        assert_eq!(normalize_space(Some(" Work ".into())), Some("Work".into()));
    }

    #[test]
    fn one_clone_per_name_until_it_ends() {
        let first = Running::claim("one-clone-test").unwrap();
        assert!(Running::claim("one-clone-test").is_none());
        drop(first);
        assert!(Running::claim("one-clone-test").is_some());
    }

    #[test]
    fn a_gitlab_project_clones_under_its_last_segment() {
        let name = |key: &str| crate::gitlab::key_of(key).and_then(|p| gitlab_repo_name(&p).map(str::to_string));
        assert_eq!(name("gitlab:gitlab.example.com/acme/platform/app").as_deref(), Some("app"));
        assert_eq!(name("gitlab:gitlab.example.com/acme/../app"), None);
        assert_eq!(name("gitlab:gitlab.example.com/acme/-rf"), None);
        assert_eq!(name("gitlab:-x/acme/app"), None);
        // glab names a self-hosted GitLab on a port by its port.
        assert_eq!(name("gitlab:localhost:8929/acme/app").as_deref(), Some("app"));
        assert_eq!(name("gitlab:localhost:x/acme/app"), None);
    }

    #[test]
    fn repo_name_takes_what_github_spells_and_nothing_else() {
        assert_eq!(repo_name("monorepo-labs/dray"), Some("dray"));
        assert_eq!(repo_name("acme/.github"), Some(".github"));
        assert_eq!(repo_name("a_b/c.d-e"), Some("c.d-e"));
        for bad in ["dray", "/dray", "acme/", "acme/..", "acme/.", "-x/y", "x/-y", "a/b/c", "a/b c", "a/b;rm"] {
            assert_eq!(repo_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn basename_handles_trailing_slash_and_root() {
        assert_eq!(basename("/Users/y/proj"), "proj");
        assert_eq!(basename("/Users/y/proj/"), "proj");
        assert_eq!(basename("/"), "/");
    }
}
