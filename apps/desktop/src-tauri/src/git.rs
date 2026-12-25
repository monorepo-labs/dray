use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};
use ts_rs::TS;
use uuid::Uuid;

use crate::{
    untracked::{self, Lesson, Seeded},
    Fail,
};

/// What the composer's branch picker needs to render and guard itself.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BranchList {
    /// `None` on a detached HEAD, and for a directory that isn't a repo.
    pub current: Option<String>,
    pub branches: Vec<String>,
    /// Branches a remote has and this checkout holds no local copy of, by
    /// their own name (`feature/x`, not `origin/feature/x`). Only the worktree
    /// picker offers them: a tree can start on one, a checkout cannot.
    pub remote_branches: Vec<String>,
    /// What a `-w` worktree forks from, resolved the way the CLI resolves it.
    /// Shown in place of the branch picker in worktree mode, where the picked
    /// branch has no effect. `None` when the repo has no remote.
    pub default_base: Option<String>,
    /// Uncommitted changes, counted for the switch dialog's "you have N
    /// changes". Zero switches without asking.
    pub dirty: u32,
}

/// Runs git in `cwd` and returns stdout, or `None` on any non-zero exit.
/// A missing binary or a non-repo directory is a normal outcome here, not an
/// error worth propagating — see [`list_branches`].
async fn git(cwd: &str, args: &[&str]) -> Option<String> {
    // A branch poll shouldn't contend with a background index refresh.
    exec(cwd, &[("GIT_OPTIONAL_LOCKS", "0")], args).await.ok()
}

/// [`git`]'s stdout trimmed, and `None` where that leaves nothing.
async fn git_line(cwd: &str, args: &[&str]) -> Option<String> {
    let out = git(cwd, args).await?;
    let out = out.trim();
    (!out.is_empty()).then(|| out.to_string())
}

/// The repo's `origin` as host and path, so an SSH remote on one machine and
/// an HTTPS one on another name the same repository.
pub async fn origin(cwd: &str) -> Option<String> {
    git_line(cwd, &["remote", "get-url", "origin"]).await.map(|url| repo_key(&url))
}

/// The repository a checkout names, where another machine could also have it:
/// `origin` on GitHub, else any other remote on GitHub, else `origin` on any
/// network host. A remote that is a path here says nothing about a path there,
/// and two machines merged on `/srv/x.git` would hide a checkout. An SSH host
/// alias is read through `ssh -G`, so `git@github-work:o/r` keys as GitHub.
pub async fn shared_remote(cwd: &str) -> Option<String> {
    // Killed when a caller's timeout drops it, or a stalled checkout gathers one
    // git per list. Only here: other reads and writes must not die half way.
    let out = Command::new("git")
        .args(["remote", "-v"])
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let listed = String::from_utf8_lossy(&out.stdout);
    let (mut origin, mut github) = (None, None);
    for (name, url) in fetch_urls(&listed) {
        if !is_network_url(url) || (name != "origin" && github.is_some()) {
            continue;
        }
        let key = resolved_key(url).await;
        match (name == "origin", on_github(&key)) {
            (true, true) => return Some(key),
            (true, false) => origin = Some(key),
            (false, true) => github = Some(key),
            (false, false) => {}
        }
    }
    github.or(origin)
}

/// Every network remote's [`repo_key`], `origin` first, an SSH host alias
/// taken through `ssh -G` to the host it names. What GitLab is recognised by:
/// its hosts are the reader's own, so no fixed name can stand in for one. A
/// github.com remote is taken as it is, since it settles the question.
pub(crate) async fn remote_keys(cwd: &str) -> Vec<String> {
    let Some(listed) = git(cwd, &["remote", "-v"]).await else { return Vec::new() };
    let mut remotes: Vec<(&str, &str)> = fetch_urls(&listed).filter(|(_, url)| is_network_url(url)).collect();
    remotes.sort_by_key(|(name, _)| *name != "origin");
    let mut keys = Vec::with_capacity(remotes.len());
    for (_, url) in remotes {
        let key = repo_key(url);
        let real = match ssh_host(url).filter(|_| !on_github(&key)) {
            Some(alias) => ssh_hostname(alias).await,
            None => None,
        };
        let path = key.split_once('/').map_or("", |(_, path)| path);
        keys.push(match real {
            Some(real) if !path.is_empty() => format!("{}/{path}", real.to_lowercase()),
            _ => key,
        });
    }
    keys
}

/// `git remote -v`'s fetch URLs by remote name.
fn fetch_urls(listed: &str) -> impl Iterator<Item = (&str, &str)> {
    listed.lines().filter(|line| line.ends_with("(fetch)")).filter_map(|line| {
        let mut fields = line.split_whitespace();
        Some((fields.next()?, fields.next()?))
    })
}

/// Whether a [`repo_key`] is on github.com, which settles a checkout's forge.
pub(crate) fn on_github(key: &str) -> bool {
    key.starts_with("github.com/")
}

/// [`repo_key`], with an SSH remote's host taken through the reader's SSH
/// config, which is where `github-work` becomes `github.com`.
async fn resolved_key(url: &str) -> String {
    let key = repo_key(url);
    let Some(alias) = ssh_host(url).filter(|_| !on_github(&key)) else { return key };
    let path = key.split_once('/').map_or("", |(_, path)| path);
    // Only GitHub is taken through: another alias keys as it always has.
    match ssh_hostname(alias).await.map(|real| repo_key(&format!("{real}:{path}"))) {
        Some(real) if on_github(&real) => real,
        _ => key,
    }
}

/// The host of an SSH remote, scp form or `ssh://`; `None` for any other scheme.
fn ssh_host(url: &str) -> Option<&str> {
    let rest = match url.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("ssh") || scheme.eq_ignore_ascii_case("git+ssh") => rest,
        Some(_) => return None,
        None => url,
    };
    let rest = rest.split_once('@').map_or(rest, |(_, rest)| rest);
    let host = rest.split([':', '/']).next()?;
    (!host.is_empty()).then_some(host)
}

/// What `ssh -G` resolves `alias` to, held a few minutes: every project list
/// reads every checkout's remote, and an SSH config rarely moves.
async fn ssh_hostname(alias: &str) -> Option<String> {
    use std::sync::{LazyLock, Mutex};
    use std::time::{Duration, Instant};
    static SEEN: LazyLock<Mutex<std::collections::HashMap<String, (Instant, Option<String>)>>> = LazyLock::new(Default::default);
    const HELD: Duration = Duration::from_secs(300);
    if let Some((at, real)) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).get(alias) {
        if at.elapsed() < HELD {
            return real.clone();
        }
    }
    // `-G` prints the config that applies and connects to nothing.
    let out = Command::new("ssh").args(["-G", "--", alias]).kill_on_drop(true).output().await.ok();
    let real = out.filter(|o| o.status.success()).and_then(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .find_map(|line| line.strip_prefix("hostname ").map(|h| h.trim().to_string()))
            .filter(|h| !h.is_empty() && !h.eq_ignore_ascii_case(alias))
    });
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert(alias.to_string(), (Instant::now(), real.clone()));
    real
}

/// Git's own rule: a scheme, or scp form's colon ahead of any slash. A lone
/// letter before that colon is a Windows drive.
fn is_network_url(url: &str) -> bool {
    if let Some((scheme, _)) = url.split_once("://") {
        return !scheme.eq_ignore_ascii_case("file");
    }
    match url.split_once(':') {
        Some((host, _)) => !host.contains(['/', '\\']) && host.len() > 1,
        None => false,
    }
}

pub(crate) fn repo_key(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").map_or((None, url), |(scheme, rest)| (Some(scheme), rest));
    let rest = rest.split_once('@').map_or(rest, |(_, rest)| rest);
    let rest = match scheme {
        // `host:port/path`: the port names no repository.
        Some(_) => match rest.split_once('/') {
            Some((host, path)) => format!("{}/{path}", without_port(host)),
            None => rest.to_string(),
        },
        // scp form, `host:owner/repo`.
        None => rest.replacen(':', "/", 1),
    };
    let key = rest.trim_end_matches('/').trim_end_matches(".git").to_lowercase();
    // GitHub's SSH-over-443 host and its `www` both reach github.com itself.
    match key.split_once('/') {
        Some(("ssh.github.com" | "www.github.com", path)) => format!("github.com/{path}"),
        _ => key,
    }
}

/// A GitHub repository named outright rather than by a checkout: `owner/repo`,
/// `github.com/owner/repo` or its URL, keyed as [`origin`] keys a remote. A
/// path (`/x/y`, `./y`, `~/y`) or anything with more segments is `None`.
pub(crate) fn github_repo_named(spec: &str) -> Option<String> {
    let spec = spec.trim();
    let key = match spec.contains("://") || spec.contains('@') || spec.starts_with("github.com/") {
        true => repo_key(spec),
        false => format!("github.com/{}", spec.trim_end_matches('/').trim_end_matches(".git").to_lowercase()),
    };
    let (owner, repo) = key.strip_prefix("github.com/")?.split_once('/')?;
    let owner_ok = !owner.is_empty() && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let repo_ok = !repo.is_empty()
        && !repo.starts_with('.')
        && repo.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    (owner_ok && repo_ok).then_some(key)
}

/// `host` with any `:port` taken off, a bracketed IPv6 address left whole:
/// `[::1]:8929` is `[::1]`, where splitting on the first colon left `[`.
pub(crate) fn without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && (!name.contains(':') || name.ends_with(']')) => name,
        _ => host,
    }
}

/// A `rev-list --count` answer, or `None` where git gave none.
async fn git_count(cwd: &str, args: &[&str]) -> Option<u32> {
    git(cwd, args).await?.trim().parse().ok()
}

/// Uncommitted paths, and zero where git cannot say. Our own worktrees are no
/// change, as in [`is_clean`]: neither `claude -w` nor Dray writes an ignore
/// rule for them, so a repo without one read one file dirty for good.
async fn dirty_count(cwd: &str) -> u32 {
    count_dirty(cwd, &[]).await.unwrap_or(0)
}

async fn count_dirty(cwd: &str, flags: &[&str]) -> Option<u32> {
    status(cwd, flags).await.map(|s| count_changes(&s))
}

/// `git status --porcelain` with `flags`, over everything but our own worktrees.
async fn status(cwd: &str, flags: &[&str]) -> Option<String> {
    let args = [&["status", "--porcelain"], flags, &["--", ":/", ":(exclude,top).claude/worktrees"]].concat();
    git(cwd, &args).await
}

/// Local branches, the current one, and whether the tree is dirty.
///
/// A directory that isn't a repo reads as an empty list rather than an error:
/// the user is allowed to attach any folder, and the picker hides itself when
/// there are no branches.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_branches(cwd: &str) -> Result<BranchList, Fail> {
    // `for-each-ref` is plumbing; `git branch` decorates the current entry with
    // `* ` and can paginate or colorize depending on the user's config.
    let Some(raw) = git(
        cwd,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    )
    .await
    else {
        return Ok(BranchList::default());
    };

    let branches = parse_branches(&raw);
    let remote_branches = remote_only_branches(cwd, &branches).await;
    Ok(BranchList {
        current: head_branch(cwd).await,
        branches,
        remote_branches,
        default_base: default_base(cwd).await,
        dirty: dirty_count(cwd).await,
    })
}

/// Remote-tracking branches with no local branch of the same name, stripped
/// of their remote and deduplicated. As fresh as the last fetch: listing asks
/// no remote, and starting a tree on one fetches it first.
async fn remote_only_branches(cwd: &str, local: &[String]) -> Vec<String> {
    let Some(raw) = git(cwd, &["for-each-ref", "--format=%(refname)", "refs/remotes/"]).await else {
        return Vec::new();
    };
    let remotes = git(cwd, &["remote"]).await.unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for line in raw.lines() {
        let Some(rest) = line.trim().strip_prefix("refs/remotes/") else { continue };
        // A remote's name may hold a slash, so match it whole rather than split.
        let Some(name) = remotes.lines().find_map(|r| rest.strip_prefix(r.trim()).and_then(|n| n.strip_prefix('/')))
        else {
            continue;
        };
        if name != "HEAD" && !local.iter().any(|b| b == name) && !out.iter().any(|b| b == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// Every `worktree-<name>` branch this repo knows of, local and remote-tracking,
/// with the prefix stripped. A settled worktree frees its name in the index and
/// on disk, but the branch it minted stays on `origin` and often locally too —
/// and both the PR tab and the sidebar marks look a session's PR up by branch
/// name, so a redrawn name inherits the old branch's pull request. No fetch is
/// needed: pushing from a linked worktree writes the remote-tracking ref in this
/// same repo. A stale one after a remote delete over-claims, the safe direction.
pub async fn worktree_branch_names(cwd: &str) -> Vec<String> {
    match git(
        cwd,
        &["for-each-ref", "--format=%(refname)", "refs/heads/", "refs/remotes/"],
    )
    .await
    {
        Some(raw) => parse_worktree_branch_names(&raw),
        None => Vec::new(),
    }
}

/// Only a branch named exactly `worktree-<name>` claims — `fix/worktree-x` is
/// no PR key for `x` and must not drain the pool. The remote is stripped by
/// its first segment, so any remote counts, not only `origin`. A remote whose
/// own name holds a slash (`git remote add a/b …` is legal) is read as a nested
/// branch and claims nothing; being exact there costs a `git remote` read on
/// every session creation, for a shape Dray never pushes to.
fn parse_worktree_branch_names(raw: &str) -> Vec<String> {
    raw.lines()
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix("refs/heads/").or_else(|| {
                line.strip_prefix("refs/remotes/")
                    .and_then(|rest| rest.split_once('/'))
                    .map(|(_, branch)| branch)
            })
        })
        .filter_map(|branch| branch.strip_prefix("worktree-"))
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether any remote here points at GitHub.
///
/// Asked in one place only: where `gh` is missing, which is the one state in
/// which nothing else can answer a GitHub question at all. Any remote counts,
/// not just `origin`, since a fork workflow leaves `origin` on the fork and the
/// answer is the same either way.
///
/// Compared on the URL's **host**, never as a substring of the output: a
/// remote *named* `github.com-mirror` pointing at somewhere else would pass a
/// contains-check, and so would the host `github.com.example.net` — the trap
/// `is_upload` documents on the tracker's own uploads. An enterprise host is
/// not `github.com` and reads here as no GitHub remote, costing a missing
/// install prompt to a reader already on a GitHub this app cannot name.
pub async fn has_github_remote(cwd: &str) -> bool {
    // `remote -v` is `<name>\t<url> (fetch)`, so the URL is the second field
    // and the name is deliberately never looked at.
    git(cwd, &["remote", "-v"]).await.is_some_and(|out| {
        out.lines()
            .filter_map(|line| line.split_whitespace().nth(1))
            .any(|url| remote_host(url) == Some("github.com"))
    })
}

/// `owner/repo` for the GitHub remote here, or `None` where there is none.
///
/// The same scan [`has_github_remote`] makes, kept beside it rather than folded
/// into it: that one answers a yes/no about the *checkout* and must stay true
/// for a GitHub remote whose path this cannot read, where this names a repo an
/// issue list can be asked for. First remote wins, since a fork workflow leaves
/// `origin` on the fork and either answer is the same repository's issues.
///
/// Here rather than in `issues::github`, because the runner that asks git is
/// this module's own.
pub async fn github_slug(cwd: &str) -> Option<String> {
    let out = git(cwd, &["remote", "-v"]).await?;

    out.lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .filter(|url| remote_host(url) == Some("github.com"))
        .find_map(|url| remote_path(url).map(str::to_string))
}

/// The GitHub repository `cwd` can only mean: [`github_slug`] where every
/// remote is that one address and nobody picked another with `gh repo
/// set-default`. `None` sends the question to `gh`, which decides between
/// remotes and knows its own hosts and SSH's aliases.
pub async fn sole_github_slug(cwd: &str) -> Option<String> {
    let (remotes, picked) = tokio::join!(
        git(cwd, &["remote", "-v"]),
        git(cwd, &["config", "--get-regexp", r"^remote\..*\.gh-resolved$"]),
    );
    let remotes = remotes.filter(|_| picked.is_none())?;
    let mut urls = remotes.lines().filter(|l| l.ends_with("(fetch)")).filter_map(|l| l.split_whitespace().nth(1));
    let url = urls.next().filter(|url| remote_host(url) == Some("github.com"))?;
    urls.all(|other| other == url).then(|| remote_path(url).map(str::to_string))?
}

/// `owner/repo` out of a remote URL: the path, without its leading slash and
/// without the `.git` git itself hands back on a clone URL.
///
/// Answers `None` for anything that is not two segments — a remote pointing at
/// the host's root names no repository, and half a slug reaches the wrong one.
fn remote_path(url: &str) -> Option<&str> {
    let path = match url.split_once("://") {
        // A URL's authority ends at the first slash, and a colon inside it is
        // a password's or a port's: split there, a clone made with a token —
        // `https://x-access-token:…@github.com/owner/repo`, what a sandbox or
        // CI leaves behind — read as no repository at all.
        Some((_, rest)) => rest.split_once('/'),
        // scp syntax's own separator, and it is a `:` rather than a `/`.
        None => url.split_once(['/', ':']),
    }
    .map(|(_, rest)| rest)?
    .trim_start_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    // A trailing slash is legal and names the same repo; without this it makes
    // a third segment out of nothing.
    let path = path.trim_end_matches('/');

    let (owner, repo) = path.split_once('/')?;
    (!owner.is_empty() && !repo.is_empty() && !repo.contains('/')).then_some(path)
}

/// The host out of a git remote URL, or `None` for a local path.
///
/// Hand-rolled rather than a URL parser because half of these are not URLs:
/// `git@github.com:owner/repo.git` is scp syntax, which `url::Url` refuses
/// outright. Everything else — `https://`, `ssh://`, `git://` — differs from it
/// only in having a scheme to drop first.
fn remote_host(url: &str) -> Option<&str> {
    let after_scheme = match url.split_once("://") {
        Some((_, rest)) => rest,
        // No scheme leaves scp syntax as the only other form carrying a host,
        // and its colon is what says so. Required rather than assumed, or a
        // local path — `github.com/mirrors/repo` is a legal relative remote —
        // hands its first segment back as a hostname. A colon *after* a slash
        // is a path that merely holds one.
        None => match url.split_once(':') {
            Some((head, _)) if !head.contains('/') => url,
            _ => return None,
        },
    };
    // Any userinfo goes with it, `@` being what separates the two.
    let authority = after_scheme.rsplit_once('@').map_or(after_scheme, |(_, host)| host);
    // Whichever comes first ends the host: `/` on a URL path, `:` on a port or
    // on scp syntax's own separator.
    authority.split(['/', ':']).next().filter(|host| !host.is_empty())
}

/// The ref a `-w` worktree forks from. Mirrors the CLI's own resolution, which
/// reads `origin/HEAD` and falls back through `origin/main` then `origin/master`
/// — so the composer names the same commit the CLI will actually use.
///
/// A repo with no remote returns `None`: the CLI's last resort is the literal
/// string `main`, which it then fails to `rev-parse`, and claiming a base that
/// can't resolve would be worse than saying nothing.
pub async fn default_base(cwd: &str) -> Option<String> {
    if let Some(head) = git_line(cwd, &["symbolic-ref", "--short", "-q", "refs/remotes/origin/HEAD"]).await {
        return Some(head);
    }

    for candidate in ["origin/main", "origin/master"] {
        if git(cwd, &["rev-parse", "--verify", "-q", candidate])
            .await
            .is_some()
        {
            return Some(candidate.to_string());
        }
    }

    None
}

/// Checks out an existing branch. No `-b`, no `-f`: this only moves between
/// branches that already exist, and never discards work to do it.
///
/// `stash` shelves uncommitted changes first and does **not** pop them on the
/// far side — the entry stays in `git stash list` for the user to apply when
/// they choose. Popping automatically would surprise whoever switches back.
///
/// Called from the composer's branch picker, never with a child running: only
/// a new session can pick a branch, so nothing is reading the tree as it moves.
///
/// Returns the branch list as it stands after the switch, so the picker
/// re-renders from one round trip rather than following up with its own.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn checkout_branch(cwd: &str, branch: &str, stash: bool) -> Result<BranchList, Fail> {
    let list = list_branches(cwd).await?;

    // Membership is also the injection guard: no shell is involved, but a name
    // beginning with `-` would be read as a flag. Checking against the branches
    // git just reported is simpler than escaping rules and closes the same hole.
    if !list.branches.iter().any(|b| b == branch) {
        fail!("no such branch: {branch}");
    }

    if list.current.as_deref() == Some(branch) {
        return Ok(list);
    }

    if stash {
        // Named so the entry is recognizable in `git stash list` weeks later,
        // next to whatever the user stashed by hand.
        let msg = format!("dray: switching to {branch}");
        run(cwd, &["stash", "push", "--include-untracked", "-m", &msg]).await?;
    }

    // Bare `checkout` carries uncommitted changes across when the file is
    // identical on both branches, and refuses when it isn't. That refusal is
    // the whole safety story here, so it must not be forced away.
    run(cwd, &["checkout", branch]).await?;

    list_branches(cwd).await
}

/// Runs git and turns a non-zero exit into an error carrying git's own stderr,
/// which names the conflicting files — the part the user needs to act on.
async fn run(cwd: &str, args: &[&str]) -> Result<()> {
    exec(cwd, &[], args).await.map(drop)
}

/// One git invocation: stdout on success, git's own stderr as the error.
/// Every spawn goes through here but `cat-file`'s streamed one and
/// [`shared_remote`]'s, which has to die with its caller's timeout.
async fn exec(cwd: &str, envs: &[(&str, &str)], args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    // A caller giving up on the future (a timeout) takes the child with it.
    cmd.args(args).current_dir(cwd).kill_on_drop(true);
    for (key, value) in envs {
        cmd.env(key, value);
    }

    let out = cmd.output().await?;

    if !out.status.success() {
        bail!(stderr_or(&out, || format!("git {} failed", args[0])));
    }

    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Fetches `refspec` from `remote`, never stopping to ask for a login.
async fn fetch(cwd: &str, remote: &str, refspec: &str) -> Result<()> {
    let args = ["fetch", "-q", "--no-tags", remote, refspec];
    beside_new_trees(cwd, || exec(cwd, &[("GIT_TERMINAL_PROMPT", "0")], &args)).await.map(drop)
}

/// Runs `fetch`, again where a worktree being made in `cwd`'s repo failed it.
/// `worktree add` writes the tree's `HEAD` as zeros first, and a fetch ends by
/// checking its objects against every tree's `HEAD` (#2706). `fetch.hideRefs`
/// keeps it off them only from git 2.41, and Apple's is 2.39.
pub(crate) async fn beside_new_trees<T, F: std::future::Future<Output = Result<T>>>(cwd: &str, mut fetch: impl FnMut() -> F) -> Result<T> {
    let mut left = 5;
    loop {
        let err = match fetch().await {
            Ok(done) => return Ok(done),
            Err(err) => err,
        };
        left -= 1;
        let said = format!("{err:#}");
        match half_made_tree(&said) {
            Some(tree) if left > 0 && tree_made(cwd, tree).await => {}
            _ => return Err(err),
        }
    }
}

/// The worktree whose `HEAD` a fetch couldn't read, by git's name for it.
fn half_made_tree(said: &str) -> Option<&str> {
    said.split_once("bad object worktrees/")?.1.split_once("/HEAD").map(|(tree, _)| tree)
}

/// Waits for worktree `tree`'s `HEAD` to be written, or to go with a tree given
/// up on. False where neither comes: one a crash left half made stays so.
async fn tree_made(cwd: &str, tree: &str) -> bool {
    let Some(common) = git_line(cwd, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).await else { return false };
    let head = Path::new(&common).join("worktrees").join(tree).join("HEAD");
    for _ in 0..40 {
        match fs::read_to_string(&head).await {
            Ok(text) if text.trim().bytes().all(|b| b == b'0') => tokio::time::sleep(Duration::from_millis(50)).await,
            _ => return true,
        }
    }
    false
}

/// A failed child's own stderr, trimmed, or `fallback` where it said nothing.
pub(crate) fn stderr_or(out: &std::process::Output, fallback: impl FnOnce() -> String) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    let err = err.trim();
    if err.is_empty() {
        fallback()
    } else {
        err.to_string()
    }
}

/// Porcelain prints one line per changed path, so the count is the line count.
fn count_changes(raw: &str) -> u32 {
    raw.lines().filter(|l| !l.trim().is_empty()).count() as u32
}

fn parse_branches(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Snapshots the working tree — tracked edits and untracked files alike — as a
/// git tree object, and returns its id.
///
/// This is the "before" side of the changes panel, taken when a prompt is sent
/// and diffed against a second snapshot later. Whatever was already dirty at
/// send time sits *inside* the baseline and so drops out of that diff, which is
/// the entire point: the panel answers "what did this turn do", not "what does
/// the tree look like".
///
/// Nothing the user can see moves. The `add` runs against a **copy** of the
/// index under `GIT_INDEX_FILE`, so the real index, the working tree, and the
/// stash are all untouched. Copying rather than starting from an empty index is
/// also what makes it cheap — the copy carries git's stat cache, so unchanged
/// files are not re-hashed (~18ms on this repo).
///
/// Untracked files have no stat cache to carry, so what git hashed of them is
/// remembered instead — see [`crate::untracked`].
///
/// `None` for a directory that isn't a repo, which is how the panel stays
/// hidden there rather than reporting an error the user can't act on.
///
/// The blobs `add` writes are unreachable and a routine `git gc` collects them;
/// a session's worth is a few dozen small loose objects.
pub async fn snapshot_tree(cwd: &str) -> Option<String> {
    let begun = Instant::now();
    let (tree, lesson) = snapshot(cwd).await?;

    let slow = begun.elapsed() >= WORTH_LEARNING;
    if let Some(lesson) = lesson.filter(|lesson| lesson.seeded.as_ref().map_or(slow, |s| s.learn)) {
        // After the answer: a prompt waits on this snapshot and not on the next.
        tokio::spawn(async move {
            if let Err(err) = lesson.learn().await {
                eprintln!("[snapshot err] remembering untracked files: {err:#}");
            }
        });
    }
    Some(tree)
}

/// A snapshot quicker than this has nothing worth remembering in it.
const WORTH_LEARNING: Duration = Duration::from_millis(80);

/// The tree, and what the next snapshot can take from this one.
pub(crate) async fn snapshot(cwd: &str) -> Option<(String, Option<Lesson>)> {
    let started = SystemTime::now();
    let (repo, config) = tokio::join!(index_and_root(cwd), untracked::config(cwd));
    // A repo that has never been staged has no index file yet; `add` builds one
    // from nothing, so a failed read is not fatal.
    let before = match &repo {
        Some((index, _)) => IndexCopy::read(index).await.ok(),
        None => None,
    };
    let repo = repo.map(|(_, root)| root).zip(config);

    if let Some((root, config)) = &repo {
        if let Some(checkout) = untracked::known(root, config) {
            if let Some((tree, after, seeded)) = seeded_snapshot(cwd, root, before.as_ref(), checkout).await {
                let (root, config) = (root.clone(), config.clone());
                return Some((tree, Some(Lesson { root, config, before, after, started, seeded: Some(seeded) })));
            }
            untracked::forget(root);
        }
    }

    let after = TempIndex::holding(before.as_ref()).await.ok()?;
    let tree = write_snapshot(cwd, after.path()).await?;
    let lesson = repo.map(|(root, config)| Lesson { root, config, before, after, started, seeded: None });
    Some((tree, lesson))
}

/// A snapshot over the untracked files already known. `None` says take a plain
/// one: too few still hold, or git refused, which it does where a remembered
/// blob was pruned.
async fn seeded_snapshot(
    cwd: &str,
    root: &Path,
    before: Option<&IndexCopy>,
    checkout: Arc<untracked::Checkout>,
) -> Option<(String, TempIndex, Seeded)> {
    let index = TempIndex::holding(before).await.ok()?;
    let seeded = untracked::seed(root, index.path(), checkout)
        .await
        .map_err(|err| eprintln!("[snapshot err] reusing untracked files: {err:#}"))
        .ok()??;
    let tree = write_snapshot(cwd, index.path()).await?;
    Some((tree, index, seeded))
}

/// An index as it was read, with the time it was written. Git compares a file's
/// times in whole seconds and makes up for it by reading any file as new as the
/// index: under a later time it takes an edit made in the second the file was
/// staged, its size unmoved, for the staged version (#2700).
pub(crate) struct IndexCopy {
    bytes: Vec<u8>,
    modified: SystemTime,
}

impl IndexCopy {
    /// Both off one handle: git replaces the file whole, so the path could
    /// answer with the next one's time.
    pub(crate) async fn read(path: &Path) -> std::io::Result<Self> {
        let mut file = fs::File::open(path).await?;
        let modified = file.metadata().await?.modified()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).await?;
        Ok(Self { bytes, modified })
    }
}

/// An index file of one snapshot's own, so any number can run at once. Gone
/// with its lock on drop, which a snapshot given up on half way reaches too.
pub(crate) struct TempIndex(PathBuf);

impl TempIndex {
    /// `None` writes no file, which is how git spells an index with nothing in it.
    pub(crate) async fn holding(index: Option<&IndexCopy>) -> std::io::Result<Self> {
        let at = Self(std::env::temp_dir().join(format!("dray-index-{}", Uuid::now_v7())));
        if let Some(index) = index {
            let mut file = fs::File::create(at.path()).await?;
            file.write_all(&index.bytes).await?;
            // Every write lands before the time is set, or it would move it.
            file.flush().await?;
            file.into_std().await.set_modified(index.modified)?;
        }
        Ok(at)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("lock"));
    }
}

pub(crate) async fn write_snapshot(cwd: &str, index: &Path) -> Option<String> {
    let index = index.to_str()?;
    git_with_index(cwd, index, &["add", "-A"]).await?;
    let tree = git_with_index(cwd, index, &["write-tree"]).await?;

    let tree = tree.trim().to_string();
    (!tree.is_empty()).then_some(tree)
}

/// Where this repo keeps its index, and the checkout's root. Not hardcoded to
/// `.git/index`: a `-w` worktree has its own under `.git/worktrees/<name>/`,
/// and that is the one holding the stat cache for the files the session is
/// actually editing.
async fn index_and_root(cwd: &str) -> Option<(PathBuf, PathBuf)> {
    let raw = git(cwd, &["rev-parse", "--git-path", "index", "--show-toplevel"]).await?;
    let (index, root) = raw.split_once('\n')?;

    // `--git-path` answers relative to where git ran, which is `cwd` — not the
    // process's own working directory, which is somewhere else entirely.
    let root = root.strip_suffix('\n').unwrap_or(root);
    Some((Path::new(cwd).join(index), PathBuf::from(root)))
}

/// Runs git against an index other than the repo's own. `GIT_OPTIONAL_LOCKS` is
/// deliberately not set here the way [`git`] sets it: this path *writes* an
/// index, so the lock it takes is not the optional kind.
///
/// Logs git's stderr on failure, unlike [`git`], which treats a non-zero exit as
/// an ordinary answer. Here it is not: a snapshot that fails on a real repo —
/// an LFS `filter` attribute with `git-lfs` absent is the realistic case, since
/// the clean filter runs during `add` — persists as a `None` baseline and shows
/// up only as a permanently empty panel, with nothing anywhere saying why.
async fn git_with_index(cwd: &str, index: &str, args: &[&str]) -> Option<String> {
    exec(cwd, &[("GIT_INDEX_FILE", index)], args)
        .await
        .map_err(|err| eprintln!("[snapshot err] git {}: {err}", args.join(" ")))
        .ok()
}

/// The tree a fresh `-w` worktree starts out holding, resolved through the same
/// base ref [`default_base`] reports.
///
/// Stands in for a snapshot on a worktree session's first prompt, where there
/// is no directory to snapshot yet. Correct because a worktree git has just
/// created is clean — its working tree *is* the base ref's tree. Falls back to
/// local `HEAD`, which is also what the CLI falls back to when its fetch fails.
pub async fn base_ref_tree(cwd: &str) -> Option<String> {
    let base = default_base(cwd).await;
    let base = base.as_deref().unwrap_or("HEAD");

    git_line(cwd, &["rev-parse", "--verify", "-q", &format!("{base}^{{tree}}")]).await
}

/// Git's empty tree, which every repository can resolve whether or not
/// anything was ever written into it. Hardcoded rather than looked up: git
/// knows this id built in, so it needs no object in the database to answer for.
pub const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// The tree HEAD points at — the committed side of "what have I changed but
/// not committed".
///
/// Paired with a `None` head in [`changes_since`], which snapshots the working
/// tree at read time, so the two together are the repo view's uncommitted list.
///
/// A repository whose branch is **unborn** — `git init` with nothing committed
/// yet — answers with the empty tree rather than `None`. It is the honest
/// baseline there: with no commit behind it, every file in the tree is an
/// addition, which is exactly what a diff against the empty tree says. Folding
/// it into `None` instead would have made a real repository indistinguishable
/// from a plain directory, and hidden its files until the first commit.
///
/// So `None` means one thing only: this is not a repository.
pub async fn head_tree(cwd: &str) -> Option<String> {
    if let Some(tree) = git_line(cwd, &["rev-parse", "--verify", "-q", "HEAD^{tree}"]).await {
        return Some(tree);
    }

    is_repo(cwd).await.then(|| EMPTY_TREE.to_string())
}

/// Whether git recognises this directory at all, which is the question `HEAD`
/// cannot answer on its own — a fresh `git init` has no HEAD to resolve.
pub async fn is_repo(cwd: &str) -> bool {
    git(cwd, &["rev-parse", "--git-dir"]).await.is_some()
}

/// How one path differs between two snapshots. `added`/`removed` are git's own
/// numstat figures, so the row and the diff it opens cannot disagree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    /// The path as of the *new* side — where a renamed file ended up.
    pub path: String,
    /// Only a rename sets this: the name the file had in the baseline, which is
    /// also the name its old side has to be read under.
    pub old_path: Option<String>,
    pub status: ChangeStatus,
    pub added: u32,
    pub removed: u32,
    /// Git reports `-` for both counts here rather than a number. Listed like
    /// any other change, but with no diff to open.
    pub binary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

impl ChangeStatus {
    /// Git's letter, which on a rename or copy carries a similarity score after
    /// it (`R100`) — so only the first byte is the status.
    fn from_code(code: &str) -> Self {
        match code.as_bytes().first() {
            Some(b'A') => Self::Added,
            Some(b'D') => Self::Deleted,
            Some(b'R' | b'C') => Self::Renamed,
            _ => Self::Modified,
        }
    }
}

/// Everything that changed between two snapshots.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct ChangeSet {
    pub base: String,
    /// The snapshot taken to answer *this* request. Handed back so a follow-up
    /// read of one file's contents resolves against the same tree the list was
    /// built from — the working tree moves under a running agent, and a file
    /// list and a diff taken a second apart would otherwise disagree.
    pub head: String,
    pub files: Vec<ChangedFile>,
    pub added: u32,
    pub removed: u32,
}

/// Tree ids reach here from the session log and go straight into git's argv. No
/// shell is involved, so injection isn't the risk — but a value starting with
/// `-` parses as a flag, and one naming a branch rather than a tree would
/// quietly diff something the panel never promised. Hex-only closes both.
fn is_tree_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The files that changed between `base` and `head` — or, when `head` is
/// `None`, the working tree as it stands now.
///
/// A caller passes a frozen `head` for a finished turn: the diff of two fixed
/// trees is immutable, so the answer can be cached forever and — the real point
/// — stops moving when the turn does, instead of absorbing whatever later
/// touches the same checkout.
///
/// Renames are detected (`-M`) rather than reported as a delete plus an add,
/// since the panel names a file per row and two rows for one move reads as
/// twice the work.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn changes_since(cwd: &str, baseline: &str, head: Option<&str>) -> Result<ChangeSet, Fail> {
    if !is_tree_id(baseline) {
        fail!("invalid baseline id");
    }

    // Whether the far side is the working tree as it stands, which is the only
    // case where the listed paths name files still on disk — and so the only
    // one that can be ordered by when they were touched.
    let live = head.is_none();

    let head = match head {
        Some(h) => {
            if !is_tree_id(h) {
                fail!("invalid head id");
            }
            h.to_string()
        }
        None => snapshot_tree(cwd)
            .await
            .context("could not snapshot the working tree")?,
    };

    let mut files = match diff_trees(cwd, baseline, &head).await {
        Ok(files) => files,
        Err(e) => {
            // A snapshot is persisted forever but its tree object is not: the
            // blobs and trees it writes are unreachable, so a `git gc` past the
            // prune window collects them. Either side can be the casualty — a
            // frozen head is as collectable as the baseline. Checked only on
            // the failure path, so the ordinary read pays nothing for it.
            if !object_exists(cwd, baseline).await || !object_exists(cwd, &head).await {
                fail!("this turn's snapshot is no longer in the repository — git has since collected it");
            }
            return Err(e.into());
        }
    };

    if live {
        sort_by_recency(cwd, &mut files).await;
    }

    let added = files.iter().map(|f| f.added).sum();
    let removed = files.iter().map(|f| f.removed).sum();

    Ok(ChangeSet {
        base: baseline.to_string(),
        head,
        files,
        added,
        removed,
    })
}

/// Newest edit first, which is the order the working tree is actually read in:
/// git lists paths alphabetically, so the file just written sits wherever its
/// name happens to fall and the reader has to hunt for it.
///
/// Only ever applied to a live diff — a frozen range names trees, and what a
/// path's file says on disk today has nothing to do with what it said then.
/// A deletion has no file left to stamp and sorts to the bottom; ties break on
/// path so the order is stable between reads rather than shuffling on refresh.
async fn sort_by_recency(cwd: &str, files: &mut [ChangedFile]) {
    let mut stamps: HashMap<String, SystemTime> = HashMap::new();
    for file in files.iter() {
        let at = fs::metadata(Path::new(cwd).join(&file.path))
            .await
            .ok()
            .and_then(|meta| meta.modified().ok())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        stamps.insert(file.path.clone(), at);
    }

    let at = |file: &ChangedFile| {
        stamps
            .get(&file.path)
            .copied()
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };

    files.sort_by(|a, b| at(b).cmp(&at(a)).then_with(|| a.path.cmp(&b.path)));
}

/// Whether the object database still holds this id.
async fn object_exists(cwd: &str, id: &str) -> bool {
    git(cwd, &["cat-file", "-e", id]).await.is_some()
}

/// Status and counts come from two invocations because git prints them from
/// two different formats and will not combine them. Both run against the same
/// pair of trees, so the two file sets are identical and the merge is total.
async fn diff_trees(cwd: &str, base: &str, head: &str) -> Result<Vec<ChangedFile>> {
    // The trailing `--` is load-bearing, not decoration. Both ids are validated
    // hex, but git resolves a bare argument as *either* a rev or a path — so a
    // working-tree file whose name happens to be a hex sha (build caches do
    // this) makes the whole command die with "ambiguous argument". Verified
    // reproducible; one token closes it.
    let status = git(cwd, &["diff", "-M", "-z", "--name-status", base, head, "--"])
        .await
        .context("git diff --name-status failed")?;
    let numstat = git(cwd, &["diff", "-M", "-z", "--numstat", base, head, "--"])
        .await
        .context("git diff --numstat failed")?;

    Ok(merge_changes(
        parse_name_status(&status),
        &parse_numstat(&numstat),
    ))
}

/// One `--name-status -z` record: the status code, the new path, and the old
/// path when the change was a rename.
type StatusRecord = (String, String, Option<String>);

/// `<code>\0<path>\0`, except a rename which is `R100\0<old>\0<new>\0`.
fn parse_name_status(raw: &str) -> Vec<StatusRecord> {
    let mut out = Vec::new();
    let mut fields = raw.split('\0').filter(|f| !f.is_empty());

    while let Some(code) = fields.next() {
        let Some(first) = fields.next() else { break };
        if matches!(code.as_bytes().first(), Some(b'R' | b'C')) {
            let Some(new) = fields.next() else { break };
            out.push((code.to_string(), new.to_string(), Some(first.to_string())));
        } else {
            out.push((code.to_string(), first.to_string(), None));
        }
    }

    out
}

struct Counts {
    added: u32,
    removed: u32,
    binary: bool,
}

/// `<added>\t<removed>\t<path>\0`, except a rename which leaves the path slot
/// empty and follows with `<old>\0<new>\0`. A binary file reports `-` for both
/// counts instead of a number.
fn parse_numstat(raw: &str) -> HashMap<String, Counts> {
    let mut out = HashMap::new();
    let mut fields = raw.split('\0').filter(|f| !f.is_empty());

    while let Some(record) = fields.next() {
        let mut parts = record.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };

        let path = if path.is_empty() {
            let _old = fields.next();
            match fields.next() {
                Some(new) => new,
                None => break,
            }
        } else {
            path
        };

        out.insert(
            path.to_string(),
            Counts {
                added: added.parse().unwrap_or(0),
                removed: removed.parse().unwrap_or(0),
                binary: added == "-",
            },
        );
    }

    out
}

fn merge_changes(status: Vec<StatusRecord>, counts: &HashMap<String, Counts>) -> Vec<ChangedFile> {
    status
        .into_iter()
        .map(|(code, path, old_path)| {
            let counts = counts.get(&path);
            ChangedFile {
                status: ChangeStatus::from_code(&code),
                added: counts.map_or(0, |c| c.added),
                removed: counts.map_or(0, |c| c.removed),
                binary: counts.is_some_and(|c| c.binary),
                path,
                old_path,
            }
        })
        .collect()
}

/// Both sides of one file's change, as the text a diff viewer compares.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct FileVersions {
    /// `None` for a file the baseline didn't have — the viewer draws an
    /// addition rather than a diff against the empty string.
    pub old_text: Option<String>,
    /// `None` for a file the turn deleted.
    pub new_text: Option<String>,
    /// Set when a side exists but is being withheld, so the panel can name the
    /// reason instead of drawing an empty diff and looking broken.
    pub unreadable: Option<Unreadable>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum Unreadable {
    Binary,
    TooLarge,
}

/// Past this, a side is reported as `TooLarge` rather than sent. Both sides
/// cross the IPC boundary as one JSON string, and a diff of a file this big is
/// not something anyone reads.
const MAX_BLOB: u64 = 1 << 20;

/// Reads both sides of one file out of the two snapshots.
///
/// `head` must be the id [`changes_since`] returned, not a fresh snapshot: the
/// agent may have written the file again since, and re-snapshotting here would
/// show a diff the file list never counted.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn file_change(
    cwd: &str,
    base: &str,
    head: &str,
    path: &str,
    old_path: Option<&str>,
) -> Result<FileVersions, Fail> {
    if !is_tree_id(base) || !is_tree_id(head) {
        fail!("invalid tree id");
    }

    // A rename's old side lives under the old name; every other status has the
    // same path in both trees.
    let revs = [
        format!("{base}:{}", old_path.unwrap_or(path)),
        format!("{head}:{path}"),
    ];

    let mut sides = read_batch(cwd, &revs).await.into_iter();
    let old = sides.next().unwrap_or(Side::Missing);
    let new = sides.next().unwrap_or(Side::Missing);

    let unreadable = [&old, &new].into_iter().find_map(|side| match side {
        Side::Binary => Some(Unreadable::Binary),
        Side::TooLarge => Some(Unreadable::TooLarge),
        _ => None,
    });

    Ok(FileVersions {
        old_text: old.into_text(),
        new_text: new.into_text(),
        unreadable,
    })
}

enum Side {
    /// The tree has no such path — the normal state of an addition's old side
    /// and a deletion's new side.
    Missing,
    Binary,
    TooLarge,
    Text(String),
}

impl Side {
    fn into_text(self) -> Option<String> {
        match self {
            Side::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// Reads several revs out of the object database, in two bounded passes.
///
/// **Sizes first, then only the content worth showing.** A single `--batch`
/// would be one spawn instead of two, but its stdout is drained whole — so a
/// 2GB file the agent happened to drop in the tree would be read entirely into
/// memory before `MAX_BLOB` could reject it. `--batch-check` returns headers
/// only, so the first pass is bounded however large the blobs are and the
/// second never asks for anything over the cap.
///
/// Still well ahead of where this started: two spawns for a whole file, against
/// the four (a size probe and a read, per side) that measured ~15ms each in
/// process overhead alone.
///
/// Input is NUL-delimited (`-z`) because a rev embeds a path, and a path is
/// allowed to contain a newline — which would otherwise be read as the start of
/// the next request.
async fn read_batch(cwd: &str, revs: &[String]) -> Vec<Side> {
    let missing = || revs.iter().map(|_| Side::Missing).collect::<Vec<_>>();

    let Some(raw) = batch(cwd, "--batch-check", revs).await else {
        return missing();
    };
    let sizes = parse_batch_check(&raw, revs.len());

    // Only the sides that exist and are small enough to render.
    let wanted: Vec<String> = revs
        .iter()
        .zip(&sizes)
        .filter(|(_, size)| matches!(size, Some(size) if *size <= MAX_BLOB))
        .map(|(rev, _)| rev.clone())
        .collect();

    let mut contents = if wanted.is_empty() {
        Vec::new()
    } else {
        match batch(cwd, "--batch", &wanted).await {
            Some(raw) => parse_batch(&raw, wanted.len()),
            None => return missing(),
        }
    }
    .into_iter();

    // Re-aligned against the *original* request: `wanted` dropped the misses and
    // the oversized, so the two lists are different lengths and only the sizes
    // know which slot each content belongs to.
    sizes
        .into_iter()
        .map(|size| match size {
            None => Side::Missing,
            Some(size) if size > MAX_BLOB => Side::TooLarge,
            Some(_) => contents.next().unwrap_or(Side::Missing),
        })
        .collect()
}

/// Feeds NUL-delimited revs to one `git cat-file` and returns its raw stdout.
async fn batch(cwd: &str, mode: &str, revs: &[String]) -> Option<Vec<u8>> {
    let mut child = Command::new("git")
        .args(["cat-file", mode, "-z"])
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let mut stdin = child.stdin.take()?;

    let mut request = Vec::new();
    for rev in revs {
        request.extend_from_slice(rev.as_bytes());
        request.push(0);
    }

    // Dropped before the read: `cat-file` keeps serving until stdin closes, so
    // holding it open here would deadlock against `wait_with_output`.
    let written = stdin.write_all(&request).await;
    drop(stdin);
    written.ok()?;

    // A miss is reported in-band and still exits 0, so a non-zero status here
    // means the whole invocation failed rather than one rev being absent.
    let out = child.wait_with_output().await.ok()?;
    out.status.success().then_some(out.stdout)
}

/// `<oid> <type> <size>` per hit and `<rev> missing` per miss, one per line —
/// the same framing as [`parse_batch`] minus the bodies.
///
/// Answers exactly `count` entries for the same reason: a short reply must not
/// shift a later side onto an earlier one's slot.
fn parse_batch_check(bytes: &[u8], count: usize) -> Vec<Option<u64>> {
    let mut out = Vec::with_capacity(count);

    for line in bytes.split(|b| *b == b'\n') {
        if out.len() == count {
            break;
        }
        if line.is_empty() {
            continue;
        }
        if line.ends_with(b" missing") {
            out.push(None);
            continue;
        }

        out.push(
            line.rsplit(|b| *b == b' ')
                .next()
                .and_then(|field| std::str::from_utf8(field).ok())
                .and_then(|field| field.trim().parse::<u64>().ok()),
        );
    }

    while out.len() < count {
        out.push(None);
    }
    out
}

/// `<oid> <type> <size>\n<contents>\n` per hit, `<rev> missing\n` per miss.
///
/// Answers exactly `count` sides whatever the reply looked like: a short or
/// unparseable stream must not shift a later side onto an earlier one's slot,
/// which would show one file's contents under another's name.
fn parse_batch(mut bytes: &[u8], count: usize) -> Vec<Side> {
    let mut out = Vec::with_capacity(count);

    while out.len() < count {
        let Some(end) = bytes.iter().position(|b| *b == b'\n') else {
            break;
        };
        let header = &bytes[..end];
        bytes = &bytes[end + 1..];

        // The ordinary reply for an addition's old side and a deletion's new one.
        if header.ends_with(b" missing") {
            out.push(Side::Missing);
            continue;
        }

        let Some(size) = header
            .rsplit(|b| *b == b' ')
            .next()
            .and_then(|field| std::str::from_utf8(field).ok())
            .and_then(|field| field.trim().parse::<usize>().ok())
        else {
            break;
        };
        if bytes.len() < size {
            break;
        }

        let body = &bytes[..size];
        // The trailing LF is git's, not the file's, and is absent if the stream
        // was truncated — hence the clamp rather than a bare `size + 1`.
        bytes = &bytes[(size + 1).min(bytes.len())..];

        out.push(if size as u64 > MAX_BLOB {
            Side::TooLarge
        } else {
            // Withheld rather than mangled: `from_utf8_lossy` would swap every
            // invalid byte for U+FFFD and render a confident diff of a file
            // that never existed.
            match std::str::from_utf8(body) {
                Ok(text) => Side::Text(text.to_string()),
                Err(_) => Side::Binary,
            }
        });
    }

    while out.len() < count {
        out.push(Side::Missing);
    }
    out
}

/// One commit, as the history list draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub sha: String,
    /// First parent — the side this commit's own diff is taken against. `None`
    /// on the root commit, where the caller substitutes git's empty tree. A
    /// merge keeps only its first parent, so it reads as what the merge brought
    /// onto this branch rather than as everything both sides ever did.
    pub parent: Option<String>,
    pub subject: String,
    pub body: String,
    pub author: String,
    /// What the history list draws a face from. Git has no account behind a
    /// commit — only whatever the author configured — so this is the only
    /// identity here, and the frontend resolves it to a picture or to a letter.
    pub author_email: String,
    /// RFC 3339, matching every other timestamp that reaches the frontend.
    pub authored_at: String,
}

/// Fields separated by unit separators rather than by anything a human types,
/// with the body **last**: a commit message can contain any character at all,
/// so only the final field is allowed to be ambiguous, and taking the rest of
/// the record is exactly what a limited split does with it.
const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%s%x1f%b";

/// Far above what the list pages at. A ceiling rather than a page size: this is
/// argv, and an unbounded `-n` from the frontend is one typo from reading the
/// whole history into memory.
const MAX_LOG_PAGE: u32 = 200;

/// A page of the current branch's history, newest first.
///
/// Empty for a directory that isn't a repo and for a branch with no commits
/// yet — the same "not an error, just nothing to draw" the branch list takes.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn log_commits(cwd: &str, limit: u32, skip: u32) -> Result<Vec<Commit>, Fail> {
    let limit = limit.clamp(1, MAX_LOG_PAGE).to_string();
    let skip = format!("--skip={skip}");

    // `-z` separates whole commits with NUL, which is the one byte a message
    // cannot carry — so record framing survives any message, and the `--`
    // closes the same rev-or-path ambiguity every diff here closes.
    let Some(raw) = git(
        cwd,
        &["log", "--no-show-signature", "-z", LOG_FORMAT, "-n", &limit, &skip, "HEAD", "--"],
    )
    .await
    else {
        return Ok(Vec::new());
    };

    Ok(parse_log(&raw))
}

/// The commit this branch forked from, read out of the branch's own reflog.
///
/// `claude -w` and `dray new --from` both create the branch with
/// `git worktree add --no-track -B`, which writes `branch: Created from <base>`
/// on first creation and `branch: Reset to <base>` when the branch already
/// existed. The entry's own `%H` **is** the base commit, because the branch
/// starts life pointing at it. An ordinary `git checkout -b feature
/// origin/main` writes the same entry, so this covers plain sessions too.
///
/// `None` on a detached HEAD, and where nothing on record names a base — an
/// expired reflog, or `core.logAllRefUpdates` turned off.
async fn fork_point(cwd: &str) -> Option<String> {
    let branch = current_branch(cwd).await?;
    let refname = format!("refs/heads/{branch}");
    let reflog = git(cwd, &["reflog", "show", "--format=%H%x09%gs", &refname]).await?;

    // The newest matching entry, which is the one git prints first: `-B` on a
    // pre-existing branch resets it, so an older entry names a base this
    // session never had.
    reflog.lines().find_map(|line| {
        let (sha, message) = line.split_once('\t')?;
        let names_base = message.starts_with("branch: Created from ")
            || message.starts_with("branch: Reset to ");
        names_base.then(|| sha.trim().to_string())
    })
}

/// A page of the commits this branch made on its own, newest first.
///
/// [`log_commits`] logs HEAD whole, which buries a session's work under
/// however long the branch it forked from is. This excludes the fork point, so
/// what is left is what this session did.
///
/// **One exclusion, and it has to be an immutable one.** Excluding
/// `origin/<default>` as well looks like it would cover a session that merges
/// upstream in, and it does — right up until that session's own work lands on
/// that branch and someone fetches, at which point the ref *contains* the
/// commits and the list empties itself exactly when the work shipped. A moving
/// ref cannot be an exclusion here. `--first-parent` covers the merge case
/// instead: a merge of `origin/main` reaches this branch's own spine through
/// the first parent and the upstream commits through the second, so walking the
/// spine alone drops them without any ref being named.
///
/// Empty when no fork point resolves and no default base stands in, rather than
/// logging HEAD whole: a branch with no nameable base has no honest answer here,
/// and the history beside it already shows everything.
///
/// Two ways it can still be wrong, both toward over-reporting. A branch whose
/// reflog no longer holds its creation entry — expired, or
/// `core.logAllRefUpdates` off — falls back to the default base, which is a
/// moving ref again and which reports a `--from` session's inherited commits as
/// its own. And after a rebase that replays another branch's commits onto a new
/// base, git no longer knows whose were whose. Over-reporting is the safe
/// direction, the same reading the unpushed-commit count takes.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn log_branch_commits(cwd: &str, limit: u32, skip: u32) -> Result<Vec<Commit>, Fail> {
    let limit = limit.clamp(1, MAX_LOG_PAGE).to_string();
    let skip = format!("--skip={skip}");

    // Hex-checked for [`is_tree_id`]'s reason: this one comes off a reflog
    // line, and a value opening with `-` would parse as a flag.
    let fork = fork_point(cwd).await.filter(|sha| is_tree_id(sha));

    // The default base only stands in where the reflog named nothing. It is a
    // moving ref, so it carries the failure described above and is the worse
    // answer wherever the fork point exists.
    let wanted = match fork {
        Some(base) => Some(base),
        None => default_base(cwd).await,
    };

    // An exclusion that doesn't resolve makes the whole command fatal, and
    // `git` swallows that into `None` — so the list would read empty with
    // nothing saying why. `default_base` is the live case: it resolves
    // `refs/remotes/origin/HEAD` without checking the target was ever fetched.
    let Some(base) = wanted else {
        return Ok(Vec::new());
    };
    if resolve_commit(cwd, &base).await.is_none() {
        return Ok(Vec::new());
    }

    let Some(raw) = git(
        cwd,
        &[
            "log",
            "--no-show-signature",
            "-z",
            LOG_FORMAT,
            "--first-parent",
            "-n",
            &limit,
            &skip,
            "HEAD",
            "--not",
            &base,
            "--",
        ],
    )
    .await
    else {
        return Ok(Vec::new());
    };

    Ok(parse_log(&raw))
}

fn parse_log(raw: &str) -> Vec<Commit> {
    raw.split('\0')
        .filter(|record| !record.trim().is_empty())
        .filter_map(|record| {
            // The previous record's body ends in a newline, which lands at the
            // front of this one.
            let mut fields = record.trim_start().splitn(7, '\x1f');
            let sha = fields.next()?.trim().to_string();
            let parents = fields.next()?;
            let author = fields.next()?.to_string();
            let author_email = fields.next()?.trim().to_string();
            let authored_at = fields.next()?.trim().to_string();
            let subject = fields.next()?.to_string();
            let body = fields.next().unwrap_or_default().trim().to_string();

            (!sha.is_empty()).then(|| Commit {
                sha,
                parent: parents.split_whitespace().next().map(str::to_string),
                subject,
                body,
                author,
                author_email,
                authored_at,
            })
        })
        .collect()
}

/// What the composer's action row needs to decide which buttons it has, in one
/// read.
///
/// One read rather than several stitched together in the frontend: every
/// field here answers the same question — "what is there left to do with this
/// work" — and reading them separately would let the row
/// draw a Commit button from one snapshot beside a Push count from another.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct WorkStatus {
    /// Uncommitted paths. A count and not a list — the row only asks whether
    /// there is anything, and the changes view is where the files are read.
    pub dirty: u32,
    /// `None` on a detached HEAD and outside a repo, which is how the row hides
    /// itself entirely.
    pub branch: Option<String>,
    /// `None` for a branch never pushed — the "publish" case.
    pub upstream: Option<String>,
    /// Commits the upstream doesn't have, zero where there is none. Counted
    /// against the *last known* upstream: nothing here fetches.
    pub ahead: u32,
    /// The branch this work would land on, short of its remote (`main`, not
    /// `origin/main`). Stripped here rather than in the row, so "am I on the
    /// default branch" is one comparison and not a parsing rule that can drift.
    /// `None` where there is no remote to ask.
    pub default_branch: Option<String>,
    /// Commits this branch holds that the default branch doesn't — what a pull
    /// request would actually contain.
    ///
    /// A different question from [`ahead`], which counts against the *upstream*:
    /// a branch pushed in full is `ahead: 0` and still the one case where a pull
    /// request is most wanted. Reading `ahead` for this hides the button exactly
    /// when it is needed.
    ///
    /// `None` is "couldn't tell", not zero — `origin/HEAD` can be a symref onto
    /// a ref that was never fetched, and `symbolic-ref` resolves it without
    /// checking. The row treats unknown as "there may be something", since
    /// over-offering costs a wasted click and under-offering hides the action.
    pub ahead_of_base: Option<u32>,
}

/// Infallible like [`list_branches`]: a directory that isn't a repo answers
/// with the default, and the row reads that as nothing to offer rather than as
/// an error.
pub async fn work_status(cwd: &str) -> WorkStatus {
    // Three independent chains, run side by side: in series this was up to
    // eight `git` round trips end to end on every turn's close.
    let upstream_side = async {
        let branch = head_branch(cwd).await;
        let upstream = match branch {
            Some(_) => upstream_branch(cwd).await,
            None => None,
        };
        let ahead = match upstream {
            Some(_) => git_count(cwd, &["rev-list", "--count", "@{u}..HEAD"]).await.unwrap_or(0),
            None => 0,
        };
        (branch, upstream, ahead)
    };

    // Counted against the remote-tracking ref, not the local branch of the same
    // name: a local `main` can be stale or absent entirely in a worktree, and
    // either way it is not what the pull request would be opened against.
    let base_side = async {
        let base = default_base(cwd).await;
        let ahead_of_base = match &base {
            Some(base_ref) => git_count(cwd, &["rev-list", "--count", &format!("{base_ref}..HEAD")]).await,
            None => None,
        };
        (base, ahead_of_base)
    };

    let ((branch, upstream, ahead), (base, ahead_of_base), dirty) =
        tokio::join!(upstream_side, base_side, dirty_count(cwd));

    // `default_base` answers `origin/<branch>` — the remote is hardcoded there —
    // so the prefix comes off rather than everything up to the last slash. A
    // branch name may hold slashes of its own, and `release/current` cut down to
    // `current` matches nothing, which reads to the handoff row as "you are on a
    // feature branch" and offers a pull request against the branch itself.
    let default_branch = base.map(|b| b.strip_prefix("origin/").unwrap_or(&b).to_string());

    WorkStatus {
        dirty,
        branch,
        upstream,
        ahead,
        default_branch,
        ahead_of_base,
    }
}

/// What removing this worktree would cost, read once so the dialog and the
/// removal agree about what is in the way.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDisposition {
    /// `false` once the directory is gone — removed by hand, or by a `claude`
    /// run that did have an exit prompt. The caller skips the dialog and goes
    /// straight to relocating the session, so a half-dead tree tidies itself
    /// up rather than asking a question about a directory nobody can see.
    pub exists: bool,
    /// Files the removal takes that no commit holds: `git status --porcelain`
    /// lines, plus `ignored_files`. Never 0 while `unchecked`: the phones and
    /// older apps read these two counts alone, and delete on a pair of zeros.
    pub changed_files: u32,
    /// How many of `changed_files` git ignores. Counted by [`ignored_files`].
    #[serde(default)]
    pub ignored_files: u32,
    /// Commits **only this branch holds** — reachable from its HEAD and from
    /// no other branch, remote or tag. That is the question the reader is
    /// actually asking, since a commit some other ref also holds survives the
    /// branch being deleted.
    ///
    /// Counting against remotes alone was the first version and was wrong in
    /// the plainest case: a repo with no remote at all reported every commit
    /// in its history as at risk, so a spotless worktree warned about the
    /// initial commit.
    ///
    /// A squash-merged PR still counts, since its commits are genuinely on no
    /// other ref whatever landed on `main`. The CLI's own exit prompt has the
    /// same blind spot; it over-warns, which is the safe direction.
    ///
    /// `submodule_commits` are in here too.
    pub unpushed_commits: u32,
    /// How many of `unpushed_commits` sit in a submodule, whose repository is
    /// the worktree's own and goes with it.
    #[serde(default)]
    pub submodule_commits: u32,
    /// Git could not say what the tree holds, so the counts mean nothing. A
    /// server from before this field missed ignored files and answered 0 where
    /// git failed, so its answer reads as unchecked too.
    #[serde(default = "unsaid")]
    pub unchecked: bool,
    /// The reason string on git's own lock, when one is held by a **live**
    /// process. `None` covers both the unlocked tree and the far commoner
    /// case of a lock left behind by a session that has since exited.
    pub locked_by: Option<String>,
}

/// The lock a `-p` session leaves behind.
///
/// Claude Code locks a worktree at creation and — verified against v2.1.239 —
/// a `-p` run does not release it on exit, so nearly every worktree Dray
/// creates is still locked by a dead process. `git worktree remove --force`
/// refuses a locked tree outright (exit 128, "use 'remove -f -f' to override
/// or unlock first"), which makes unlocking a required step here rather than a
/// defensive one.
///
/// The reason it writes is `claude session <name> (pid <N> start <date>)`, and
/// the pid is the whole point: a live one means some other session is working
/// in that directory right now, and unlocking would pull the tree out from
/// under it.
fn lock_owner_pid(reason: &str) -> Option<u32> {
    let (_, rest) = reason.split_once("(pid ")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Whether the process holding a worktree lock still lives. A process owned
/// by another user is still a process holding that lock.
fn pid_is_alive(pid: u32) -> bool {
    crate::platform::pid_alive(pid)
}

/// The `locked` reason git records for `worktree_path`, if any.
///
/// `git worktree list --porcelain` prints a blank-line-separated record per
/// tree; `locked` appears bare when the lock carries no reason.
///
/// Both sides are resolved before being compared, and that is not tidiness:
/// git prints the real path, so on macOS a tree under `/var/…` comes back as
/// `/private/var/…` and a plain `==` finds no record at all — which reads as
/// "not locked" and is the one wrong answer this function can give.
fn parse_lock_reason(porcelain: &str, worktree_path: &Path) -> Option<String> {
    let target = resolved(worktree_path);
    let mut matched = false;

    for line in porcelain.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            matched = resolved(Path::new(path.trim())) == target;
        } else if matched && (line == "locked" || line.starts_with("locked ")) {
            return Some(line["locked".len()..].trim().to_string());
        }
    }

    None
}

/// Symlinks resolved where the path exists, left alone where it doesn't — so
/// this is usable on a tree that has already been deleted, and in tests over
/// paths that were never on disk.
pub(crate) fn resolved(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether this path is a worktree **Dray created**, which is the only kind it
/// is allowed to delete.
///
/// The guard is the path shape, not the index: an index entry is a record of
/// what we did, while this answers what we are about to delete. It has to be
/// a direct child of `<project>/.claude/worktrees/`, so a `..` segment, an
/// absolute detour, or the project root itself can never resolve into a
/// removal target.
fn is_managed_worktree(project_path: &Path, worktree_path: &Path) -> bool {
    if worktree_path.components().any(|c| c.as_os_str() == "..") {
        return false;
    }

    worktree_path.parent() == Some(&worktrees_dir(project_path))
        && worktree_path.file_name().is_some()
}

fn unsaid() -> bool {
    true
}

impl WorktreeDisposition {
    /// Whether deleting the tree takes anything, or might.
    pub fn holds_work(&self) -> bool {
        self.exists && (self.unchecked || self.changed_files > 0 || self.unpushed_commits > 0)
    }

    /// Adds another tree that goes with this one.
    pub fn add(&mut self, tree: WorktreeDisposition) {
        self.exists |= tree.exists;
        self.changed_files += tree.changed_files;
        self.ignored_files += tree.ignored_files;
        self.unpushed_commits += tree.unpushed_commits;
        self.submodule_commits += tree.submodule_commits;
        self.unchecked |= tree.unchecked;
        self.locked_by = self.locked_by.take().or(tree.locked_by);
    }
}

/// How many commits `rev` holds that no remote, tag or branch but `branch` does,
/// or `None` where git cannot say. A detached HEAD has no branch to leave out.
async fn commits_only_on(cwd: &str, rev: &str, branch: Option<&str>) -> Option<u32> {
    // `--exclude` applies to the *next* ref-enumerating option only, so this
    // drops the one branch from `--branches` while `--remotes` and `--tags`
    // stay whole — which is what lets a pushed branch read as safe. The glob is
    // relative to `refs/heads`, and spelling it in full silently matches
    // nothing, leaving every count at zero.
    let exclude = branch.map(|b| format!("--exclude={b}"));
    let mut args = vec!["rev-list", "--count", rev, "--not"];
    args.extend(exclude.as_deref());
    // `--` or a file named `HEAD` in the tree makes the rev ambiguous and git
    // dies.
    args.extend(["--branches", "--remotes", "--tags", "--"]);
    match (git_count(cwd, &args).await, branch) {
        (None, Some(branch)) if never_was(cwd, branch).await => Some(0),
        (counted, _) => counted,
    }
}

/// Whether `branch` is simply not there: renamed, deleted, or without a commit
/// yet. Git skips a damaged one the same way, but that one still has its reflog.
async fn never_was(cwd: &str, branch: &str) -> bool {
    let name = format!("refs/heads/{branch}");
    git(cwd, &["for-each-ref", "--format=%(refname)", &name]).await.is_some_and(|found| found.trim().is_empty())
        && git(cwd, &["reflog", "exists", &name]).await.is_none()
}

/// Reads a worktree's state without changing anything.
///
/// Infallible: a directory that is missing has an honest answer, and one git
/// cannot read answers `unchecked`, never a count.
pub async fn worktree_disposition(worktree_path: &str, project_path: &str) -> WorktreeDisposition {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let gone = match fs::metadata(worktree_path).await {
        Ok(found) => !found.is_dir(),
        Err(e) => matches!(e.kind(), NotFound | NotADirectory),
    };
    if gone {
        return WorktreeDisposition::default();
    }

    let mut cost = count_unsaved(worktree_path, project_path)
        .await
        .unwrap_or(WorktreeDisposition { changed_files: 1, unchecked: true, ..Default::default() });
    cost.exists = true;
    cost.locked_by = live_lock(worktree_path, project_path).await;
    cost
}

/// What the tree holds that nothing else does, or `None` where git cannot say.
async fn count_unsaved(worktree_path: &str, project_path: &str) -> Option<WorktreeDisposition> {
    // A tree that lost its `.git` file sits inside the project's own checkout,
    // which git would answer for instead.
    let top = git_line(worktree_path, &["rev-parse", "--show-toplevel"]).await?;
    if fs::canonicalize(top).await.ok()? != fs::canonicalize(worktree_path).await.ok()? {
        return None;
    }

    // `status.showUntrackedFiles=no` hides new files the removal deletes, and
    // `all` counts more than the default does. A submodule can hide its own
    // changes the same way.
    let flags = ["--ignore-submodules=none", "--untracked-files=normal"];
    let (shown, normal) = tokio::join!(count_dirty(worktree_path, &flags[..1]), count_dirty(worktree_path, &flags));
    let changed = shown?.max(normal?);
    let mut ignored_files = ignored_files(Path::new(worktree_path), Path::new(project_path)).await?;

    let current = current_branch(worktree_path).await;
    let mut commits = commits_only_on(worktree_path, "HEAD", current.as_deref()).await?;
    // The removal deletes the tree's own branch, which a switch to another one
    // or a rebase stopped partway leaves behind with the commits still on it.
    // Never counted twice: the count above leaves out whatever this branch holds.
    let own = Path::new(worktree_path).file_name().and_then(|n| n.to_str()).map(worktree_branch);
    if let Some(own) = own.filter(|own| current.as_ref() != Some(own)) {
        commits += commits_only_on(worktree_path, &format!("refs/heads/{own}"), Some(&own)).await?;
    }

    let mut submodule_commits = 0;
    for sub in submodules(Path::new(worktree_path)).await? {
        let at = Path::new(worktree_path).join(&sub);
        ignored_files += self::ignored_files(&at, &Path::new(project_path).join(&sub)).await?;
        submodule_commits += commits_only_in(at.to_str()?).await?;
    }

    Some(WorktreeDisposition {
        changed_files: changed + ignored_files,
        ignored_files,
        unpushed_commits: commits + submodule_commits,
        submodule_commits,
        ..Default::default()
    })
}

/// How many commits and stashes the submodule at `cwd` holds that its remote
/// does not, or `None` where git cannot say. Its tags go with it too, but most
/// came with the clone and may sit on no branch, so a tagged commit counts only
/// where HEAD's reflog says it was made here.
async fn commits_only_in(cwd: &str) -> Option<u32> {
    let untagged = git_count(cwd, &["rev-list", "--count", "HEAD", "--branches", "--not", "--remotes", "--tags", "--"]).await?;
    let stashes = count_changes(&git(cwd, &["stash", "list"]).await?);
    let tagged = git(cwd, &["rev-list", "--tags", "--not", "--remotes", "--"]).await?;
    let log = git(cwd, &["log", "-g", "--format=%H %gs", "HEAD", "--"]).await?;
    let moves = ["checkout:", "clone:", "reset:"];
    let made: HashSet<&str> = log
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(_, why)| !moves.iter().any(|m| why.starts_with(m)))
        .map(|(sha, _)| sha)
        .collect();
    Some(untagged + stashes + tagged.lines().filter(|sha| made.contains(sha)).count() as u32)
}

/// Ignored files in `tree` worth naming before it goes, or `None` where git
/// cannot say. One rule stands for "not build output or installed packages":
/// a file counts unless a folder it sits in is ignored whole, as `node_modules`
/// and `target` are. A copy `project` holds too, such as the `.env` Claude Code
/// carries into a new worktree, is not lost with the tree, nor is what a link
/// points at.
async fn ignored_files(tree: &Path, project: &Path) -> Option<u32> {
    let flags = ["-z", "--no-renames", "--untracked-files=all", "--ignored=matching", "--ignore-submodules=all"];
    let raw = status(tree.to_str()?, &flags).await?;
    let mut count = 0;
    for path in raw.split('\0').filter_map(|l| l.strip_prefix("!! ")).filter(|p| !p.ends_with('/')) {
        let ours = tree.join(path);
        let link = fs::symlink_metadata(&ours).await.is_ok_and(|m| m.is_symlink());
        if !link && !same_file(&ours, &project.join(path)).await {
            count += 1;
        }
    }
    Some(count)
}

/// Whether both files are there with the same contents.
async fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(one), Ok(two)) = tokio::join!(fs::metadata(a), fs::metadata(b)) else { return false };
    if one.len() != two.len() || !two.is_file() {
        return false;
    }
    matches!(tokio::join!(fs::read(a), fs::read(b)), (Ok(one), Ok(two)) if one == two)
}

/// Every submodule checked out under `tree`, nested ones too, as paths from it.
/// Read off the index: `git submodule foreach` refuses one `.gitmodules` lacks.
async fn submodules(tree: &Path) -> Option<Vec<PathBuf>> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut next = Some(PathBuf::new());
    let mut read = 0;
    while let Some(at) = next {
        let raw = git(tree.join(&at).to_str()?, &["ls-files", "--stage", "-z"]).await?;
        for (_, path) in raw.split('\0').filter(|e| e.starts_with("160000 ")).filter_map(|e| e.split_once('\t')) {
            let sub = at.join(path);
            if !found.contains(&sub) && tree.join(&sub).join(".git").exists() {
                found.push(sub);
            }
        }
        next = found.get(read).cloned();
        read += 1;
    }
    Some(found)
}

/// The reason on a worktree's lock, where the process that took it is still
/// alive. A lock a dead session left behind is no reason to keep the tree.
async fn live_lock(worktree_path: &str, project_path: &str) -> Option<String> {
    git(project_path, &["worktree", "list", "--porcelain"])
        .await
        .and_then(|raw| parse_lock_reason(&raw, Path::new(worktree_path)))
        .filter(|reason| lock_owner_pid(reason).is_some_and(pid_is_alive))
}

/// The branch `cwd` has checked out, or `None` for a detached HEAD, a
/// directory that isn't a repo, and a repo whose branch is unborn.
///
/// `symbolic-ref` rather than `rev-parse --abbrev-ref`, which answers the
/// literal string `HEAD` on a detached one — a branch name nothing can look up
/// and everything downstream would treat as real.
pub async fn current_branch(cwd: &str) -> Option<String> {
    git_line(cwd, &["symbolic-ref", "--short", "-q", "HEAD"]).await
}

/// The branch on `origin` this tree's work was pushed to, read off the tracking
/// ref the push moved: `git push origin HEAD:my-fix` leaves the tree on its own
/// branch and moves `origin/my-fix` to HEAD. `own` wins where both are there.
/// `None` where HEAD holds nothing the default branch lacks — every fresh tree
/// sits on a commit other branches share — or where several branches name it.
/// Asked only after a push from this tree: one that pulled or reset onto
/// somebody's branch sits on its tip too.
pub async fn pushed_head(cwd: &str, own: &str) -> Option<String> {
    let base = default_base(cwd).await?;
    if git(cwd, &["merge-base", "--is-ancestor", "HEAD", &base]).await.is_some() {
        return None;
    }
    let refs = git(cwd, &["for-each-ref", "--points-at", "HEAD", "--format=%(refname)", "refs/remotes/origin/"]).await?;
    let names: Vec<&str> =
        refs.lines().filter_map(|r| r.strip_prefix("refs/remotes/origin/")).filter(|n| *n != "HEAD").collect();
    if names.contains(&own) {
        return Some(own.to_string());
    }
    match names.as_slice() {
        [one] => Some(one.to_string()),
        _ => None,
    }
}

/// Whether `commit` is HEAD or behind it in `cwd`.
pub async fn has_commit(cwd: &str, commit: &str) -> bool {
    git(cwd, &["merge-base", "--is-ancestor", commit, "HEAD"]).await.is_some()
}

/// The checked-out branch by `rev-parse`: `None` on a detached HEAD, where it
/// answers the literal string `HEAD`, and on an unborn branch, where it fails.
/// [`current_branch`] names an unborn branch, which the callers here do not
/// want — nothing can be pushed from or synced against it yet.
pub async fn head_branch(cwd: &str) -> Option<String> {
    git_line(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .filter(|s| s != "HEAD")
}

/// The branch HEAD tracks, or `None` where it tracks nothing.
async fn upstream_branch(cwd: &str) -> Option<String> {
    git_line(cwd, &["rev-parse", "--abbrev-ref", "@{u}"]).await
}

/// Where a project's managed worktrees live — the CLI's own `-w` layout.
pub fn worktrees_dir(project_path: &Path) -> PathBuf {
    project_path.join(".claude").join("worktrees")
}

/// `name` as this checkout can start from it: as written where it resolves
/// here, else the commit it names on `origin`, fetched now so a push made
/// moments ago is there. A failed fetch is an error rather than the cached
/// copy: a session started on yesterday's commit reviews work that is not the
/// work asked about.
///
/// Fetched into a ref of this call's own and read back from there, whatever
/// `name` is — branch, tag, full ref. FETCH_HEAD and the tracking refs are
/// shared by every fetch in the repo, so another task's fetch landing between
/// the two could hand this one its commit.
pub async fn pushed_branch(cwd: &str, name: &str) -> Result<String> {
    if resolve_commit(cwd, name).await.is_some() {
        return Ok(name.to_string());
    }
    let temp = format!("refs/dray/fetch/{}", Uuid::now_v7());
    let refspec = format!("+{name}:{temp}");
    let commit = match fetch(cwd, "origin", &refspec).await {
        Ok(_) => resolve_commit(cwd, &temp).await,
        Err(e) => return Err(e.context(format!("could not fetch {name} from origin — push it, then try again"))),
    };
    let _ = git(cwd, &["update-ref", "-d", &temp]).await;
    commit.with_context(|| format!("fetched {name} from origin, but it names no commit"))
}

/// The commit `base` names, or `None` when it names nothing in this repo.
///
/// `^{commit}` rather than a bare verify, so a tag or a tree-ish is either
/// peeled to a commit or refused — `worktree add` wants a commit, and the
/// failure it gives for anything else arrives after the tree is half made.
pub async fn resolve_commit(cwd: &str, base: &str) -> Option<String> {
    git_line(
        cwd,
        &[
            "rev-parse",
            "--verify",
            "-q",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ],
    )
    .await
}

/// The branch a worktree of this name lands on.
///
/// Stated here because two callers need it and they need it for opposite
/// reasons: [`create_worktree`] mints it, and the name resolver has to refuse a
/// name whose branch already exists. Two spellings of one rule would let the
/// resolver bless a name that the creation then resets.
pub fn worktree_branch(name: &str) -> String {
    format!("worktree-{name}")
}

/// Creates a worktree at `<project>/.claude/worktrees/<name>` on a new branch
/// `worktree-<name>`, starting from `base`. Returns the path.
///
/// The symmetric half of [`remove_worktree`], and it exists because the harness
/// cannot do this: `claude -w` resolves the repo's default branch, fetches
/// `origin/<it>` and passes *that* to `git worktree add`, and its flag surface
/// exposes no base ref at all. So a session that has to start from existing
/// work is one Dray makes the tree for and then spawns the child *into*, with
/// no `-w` at all.
///
/// **A branch, never a detached HEAD.** Detaching would suit a session that
/// only reads, but every surface downstream reads a worktree session's branch
/// off its name — the PR tab looks one up, the handoff row offers to push it,
/// and the removal above deletes it — so a tree with no branch breaks four
/// things to prevent a commit nobody was going to object to. Same name the CLI
/// would have minted, so `--from` changes where the branch starts and nothing
/// else about it.
///
/// `-B` rather than `-b`, matching the CLI: a branch left behind by a tree
/// deleted outside Dray would otherwise make that name fail forever, since the
/// name is what the branch is derived from. It cannot clobber live work — git
/// refuses to reset a branch another worktree holds, which is exactly the case
/// where somebody is using it.
///
/// Deliberately **not** locked. The CLI locks the trees it makes and a `-p` run
/// never releases the lock, which is the whole reason removal has to unlock
/// first; a tree made here has no such lock to leave behind.
pub async fn create_worktree(project_path: &str, name: &str, base: &str) -> Result<String> {
    let path = worktrees_dir(Path::new(project_path)).join(name);

    // Checked before the tree, not after: `worktree add` on an unresolvable
    // start point leaves the branch and directory behind on some git versions,
    // and this way the reader gets the ref they typed named back at them.
    if resolve_commit(project_path, base).await.is_none() {
        bail!("{base} is not a branch, tag or commit in this repository");
    }

    let path = path.to_string_lossy().into_owned();
    let branch = worktree_branch(name);

    // `--no-track` so the branch takes no upstream from the base. Without it a
    // base that is a remote-tracking ref makes every later `git push` on this
    // session's branch aim at the *base's* branch.
    run(
        project_path,
        &[
            "worktree",
            "add",
            "--no-track",
            "-B",
            &branch,
            "--end-of-options",
            &path,
            base,
        ],
    )
    .await?;

    Ok(path)
}

/// Whether `cwd` holds nothing uncommitted, untracked files included. Any git
/// failure reads as dirty, since the answer is what lets a branch switch run.
/// Our own worktrees are no change: a repo that ignores no `.claude` would
/// otherwise read dirty for good after its first worktree.
pub async fn is_clean(cwd: &str) -> bool {
    git(cwd, &["status", "--porcelain", "--", ".", ":(exclude).claude/worktrees"])
        .await
        .is_some_and(|s| s.trim().is_empty())
}

/// Puts every tracked file in the checkout at `cwd` back as `HEAD` has it,
/// index included, leaving untracked and ignored files alone.
pub async fn restore_tracked(cwd: &str) -> Result<()> {
    run(cwd, &["restore", "--source=HEAD", "--staged", "--worktree", "--", ".", ":(exclude).claude/worktrees"]).await
}

/// Where the checkout at `cwd` is now, to come back to: its branch, else the
/// commit it is detached on.
pub async fn current_place(cwd: &str) -> Option<String> {
    match head_branch(cwd).await {
        Some(branch) => Some(branch),
        None => resolve_commit(cwd, "HEAD").await,
    }
}

/// Moves the checkout at `cwd` itself onto a new branch `branch` from `base`:
/// [`create_worktree`] for a sandbox task, whose checkout already holds the
/// base's install and build that a fresh tree would redo. `-c`, never `-C`,
/// since the name resolver already refused a name whose branch exists.
pub async fn branch_in_place(cwd: &str, branch: &str, base: &str) -> Result<()> {
    let Some(commit) = resolve_commit(cwd, base).await else {
        bail!("{base} is not a branch, tag or commit in this repository");
    };
    run(cwd, &["switch", "--no-track", "-c", branch, &commit]).await
}

/// Undoes [`branch_in_place`]: back to `place`, and the branch it made gone.
pub async fn undo_branch_in_place(cwd: &str, branch: &str, place: &str) -> Result<()> {
    let local = format!("refs/heads/{place}");
    match git(cwd, &["show-ref", "--verify", "-q", &local]).await {
        Some(_) => run(cwd, &["switch", place]).await?,
        None => run(cwd, &["switch", "--detach", place]).await?,
    }
    run(cwd, &["branch", "-D", branch]).await
}

/// Deletes local branch `branch`, committed work and all.
pub async fn delete_branch(cwd: &str, branch: &str) -> Result<()> {
    run(cwd, &["branch", "-D", "--end-of-options", branch]).await
}

/// A pull request's head as the pull requests page names it, for a session
/// started on it: the branch, and the repository as [`repo_key`] spells it.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PrHead {
    pub branch: String,
    pub repo: String,
    /// A task Dray started on this PR has used the branch before, so commits
    /// on the local branch the remote lacks are that task's unpushed work, to
    /// carry on from rather than a stale copy to refuse. Set by the server.
    #[serde(skip)]
    #[ts(skip)]
    pub ours: bool,
}

/// How a PR's tree was checked out, which decides how its agent pushes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrTree {
    /// On the head by its own name, tracking it: a plain push updates the PR.
    OnBranch,
    /// Detached at the head's tip, because another tree has the branch
    /// checked out — a second task on the PR. It pushes `HEAD:<branch>`.
    Detached,
}

/// A worktree checked out on an existing remote branch *by its own name* — a
/// pull request's head — and tracking it, so a plain push updates that pull
/// request. [`create_worktree`]'s `worktree-<name>` branch forked from the head
/// would have the agent's push open a second PR, and the pull requests page
/// would then find no session for the first.
///
/// `repo` is the PR's repository as [`repo_key`] spells it, which picks the
/// remote to fetch: in a fork's checkout `origin` is the fork and the PR's
/// branch lives on another remote. Matched exactly, else on `owner/name` alone
/// (an SSH host alias). No match is refused rather than read off `origin`,
/// which in a fork is a copy of the branch the PR never sees.
///
/// Fetched first, since a PR opened elsewhere has no local ref here. A local
/// branch of that name is reset onto the remote only where that loses nothing
/// — it is an ancestor of the remote's — and refused otherwise.
pub async fn create_worktree_on_branch(project_path: &str, name: &str, head: &PrHead) -> Result<PrTree> {
    let branch = head.branch.as_str();
    let path = worktrees_dir(Path::new(project_path)).join(name);
    let path = path.to_string_lossy().into_owned();
    let Some(remote) = remote_for(project_path, &head.repo).await else {
        bail!(
            "no remote in {project_path} points at {} — add one (git remote add upstream <its url>), then start the task again",
            head.repo
        );
    };
    let tracking = format!("{remote}/{branch}");

    // Capped: an SSH remote waiting on a passphrase or a dead host would
    // otherwise hold the send, and the reader's spinner, forever.
    let refspec = format!("+refs/heads/{branch}:refs/remotes/{tracking}");
    match tokio::time::timeout(FETCH_LIMIT, fetch(project_path, &remote, &refspec)).await {
        Ok(fetched) => fetched.with_context(|| format!("could not fetch {branch} from {remote}"))?,
        Err(_) => bail!("fetching {branch} from {remote} took over {}s; check that remote, then try again", FETCH_LIMIT.as_secs()),
    };

    let local = format!("refs/heads/{branch}");
    let has_local = resolve_commit(project_path, &local).await.is_some();
    let ahead = has_local && git(project_path, &["merge-base", "--is-ancestor", &local, &tracking]).await.is_none();
    // Strictly ahead: the PR's current head is under the local branch. A
    // rebased or force-pushed PR leaves the two diverged, and carrying the
    // old local on would put the agent on commits the PR no longer has.
    let carry = ahead
        && head.ours
        && git(project_path, &["merge-base", "--is-ancestor", &tracking, &local]).await.is_some();

    // One branch, one tree: git checks a branch out in a single place. A tree
    // already holding it — another task's, live or settled with its tree kept
    // — leaves this one detached at the tip, its own commits on top, pushed by
    // `HEAD:<branch>`. Its tip is the local branch where an earlier task of
    // ours left work there the remote has not seen.
    if branch_checked_out(project_path, branch).await {
        let tip = if carry { local.as_str() } else { tracking.as_str() };
        exec(project_path, &[], &["worktree", "add", "--detach", "--end-of-options", &path, tip]).await?;
        return Ok(PrTree::Detached);
    }

    if ahead {
        // An earlier task's unpushed work: carried on from, by name.
        if carry {
            exec(project_path, &[], &["worktree", "add", "--end-of-options", &path, branch]).await?;
            let _ = git(project_path, &["branch", "--set-upstream-to", &tracking, "--end-of-options", branch]).await;
            return Ok(PrTree::OnBranch);
        }
        // Not "push": after a rebase or force-push these are the PR's old
        // commits, and pushing them would overwrite it.
        bail!(
            "your local {branch} has commits {tracking} does not — likely an older copy of the pull request. \
             Rename it (git branch -m {branch} {branch}-old) or delete it, then start the task again"
        );
    }

    exec(
        project_path,
        &[],
        &["worktree", "add", "--track", "-B", branch, "--end-of-options", &path, &tracking],
    )
    .await?;
    Ok(PrTree::OnBranch)
}

/// Whether any tree of `project_path`'s repo, the root included, has `branch`
/// checked out.
pub async fn branch_checked_out(project_path: &str, branch: &str) -> bool {
    let wanted = format!("branch refs/heads/{branch}");
    git(project_path, &["worktree", "list", "--porcelain"])
        .await
        .is_some_and(|out| out.lines().any(|line| line == wanted))
}

/// Which of `paths`, attached checkouts, holds each of `repos` (`host/owner/name`,
/// [`repo_key`]'s spelling), read off their git remotes the way
/// [`create_worktree_on_branch`] picks one: the pull requests page lists PRs
/// from a GitHub search, and this is how a row finds the checkout a task on it
/// runs in, with no network read. The first checkout naming a repo wins.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn repo_checkouts(
    paths: Vec<String>,
    repos: Vec<String>,
) -> Result<std::collections::HashMap<String, String>, crate::Fail> {
    let remotes: Vec<_> = futures_util::stream::iter(paths.clone())
        .map(|path| async move { git(&path, &["remote", "-v"]).await })
        .buffered(REMOTE_READS)
        .collect()
        .await;
    let mut found = std::collections::HashMap::new();
    for (path, remotes) in paths.iter().zip(&remotes) {
        let Some(remotes) = remotes else { continue };
        let remotes = parse_remotes(remotes);
        for repo in &repos {
            if !found.contains_key(repo) && remote_in(&remotes, repo).is_some() {
                found.insert(repo.clone(), path.clone());
            }
        }
    }
    Ok(found)
}

/// How many checkouts [`repo_checkouts`] asks git about at once.
const REMOTE_READS: usize = 8;

/// Where a new session's worktree starts.
#[derive(Debug, Clone)]
pub enum Base {
    /// A commit, a tag, or another session's branch: the tree gets a
    /// `worktree-<name>` branch of its own starting there, so a reviewer
    /// pointed at a session can never commit onto its work.
    Fork(String),
    /// A branch worked on by its own name, per [`create_worktree_from_branch`].
    Branch(String),
    /// A pull request's head, per [`create_worktree_on_branch`].
    Pr(PrHead),
}

impl Base {
    /// The ref or branch as the caller named it.
    pub fn name(&self) -> &str {
        match self {
            Self::Fork(name) | Self::Branch(name) => name,
            Self::Pr(head) => &head.branch,
        }
    }
}

/// Whether `name` is a branch: local, a remote-tracking copy on any remote,
/// or — asked last, since it goes over the network — on the remote it would
/// be fetched from. `origin/x` is no branch here, so it stays a ref to fork.
pub async fn is_branch(cwd: &str, name: &str) -> bool {
    if name.starts_with('-') || git(cwd, &["check-ref-format", "--branch", name]).await.is_none() {
        return false;
    }
    if resolve_commit(cwd, &format!("refs/heads/{name}")).await.is_some() {
        return true;
    }
    let remotes = git(cwd, &["remote"]).await.unwrap_or_default();
    for remote in remotes.lines().map(str::trim).filter(|r| !r.is_empty()) {
        if resolve_commit(cwd, &format!("refs/remotes/{remote}/{name}")).await.is_some() {
            return true;
        }
    }
    // A tag or commit never needs the network to be told apart.
    if resolve_commit(cwd, name).await.is_some() {
        return false;
    }
    let Some(remote) = branch_remote(cwd, name).await else { return false };
    let refname = format!("refs/heads/{name}");
    let args = ["ls-remote", "--exit-code", "--heads", &remote, &refname];
    let ask = exec(cwd, &[("GIT_TERMINAL_PROMPT", "0")], &args);
    matches!(tokio::time::timeout(FETCH_LIMIT, ask).await, Ok(Ok(_)))
}

/// `<remote>/<branch>` — `origin/x` — fetched into its remote-tracking ref,
/// answered `true` once that ref names a commit.
///
/// Fetched even when the ref is already here: a branch pushed from another
/// machine moments ago is what a reviewer is pointed at, and a stale copy
/// reviews work that is not the work asked about. A fetch that fails leaves
/// the copy as last fetched, if any. `false` for anything not shaped like a
/// remote's branch, without touching the network.
pub async fn fetch_remote_branch(cwd: &str, name: &str) -> bool {
    let remotes = git(cwd, &["remote"]).await.unwrap_or_default();
    // A remote's name may itself hold a slash, so match every one as a prefix.
    let Some((remote, branch)) = remotes
        .lines()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .find_map(|r| name.strip_prefix(r)?.strip_prefix('/').map(|b| (r, b)))
    else {
        return false;
    };
    if branch.starts_with('-') || git(cwd, &["check-ref-format", "--branch", branch]).await.is_none() {
        return false;
    }
    let refspec = format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}");
    match tokio::time::timeout(FETCH_LIMIT, fetch(cwd, remote, &refspec)).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => eprintln!("[fetch] {name} in {cwd}: {e:#}"),
        Err(_) => eprintln!("[fetch] {name} in {cwd} timed out"),
    }
    resolve_commit(cwd, &format!("refs/remotes/{remote}/{branch}")).await.is_some()
}

/// A worktree on a branch the reader picked, by the branch's own name, so the
/// agent's commits land on it — the new-task composer's branch picker and
/// `dray session new --base <branch>` alike:
///
/// - only on the remote: fetched, a local branch made tracking it;
/// - only here: used as it is;
/// - both, the local copy level with or behind the remote: moved up to it;
/// - both, the local copy holding commits the remote lacks: used as it is,
///   so they aren't lost.
///
/// A branch on a remote goes through [`create_worktree_on_branch`] as a
/// pull request's head that is `ours`, so fetching, moving up and detaching
/// live there alone. That function refuses a local copy that has diverged
/// from the remote, rightly for a rebased PR; a picked branch keeps those
/// commits instead and is used as it is, below. The default branch never
/// comes here: the caller starts that one from `origin/<default>`.
pub async fn create_worktree_from_branch(project_path: &str, name: &str, branch: &str) -> Result<PrTree> {
    if branch.starts_with('-') || git(project_path, &["check-ref-format", "--branch", branch]).await.is_none() {
        bail!("{branch} is not a branch name");
    }
    let local = format!("refs/heads/{branch}");
    let has_local = resolve_commit(project_path, &local).await.is_some();
    if let Some(remote) = branch_remote(project_path, branch).await {
        if let Some(url) = git_line(project_path, &["remote", "get-url", &remote]).await {
            let tracking = format!("refs/remotes/{remote}/{branch}");
            // A local branch with no remote copy on record is, as far as this
            // checkout knows, never pushed — so an unreachable remote or an
            // expired login is no reason to refuse it.
            let seen_remotely = resolve_commit(project_path, &tracking).await.is_some();
            let head = PrHead { branch: branch.to_string(), repo: repo_key(&url), ours: true };
            match create_worktree_on_branch(project_path, name, &head).await {
                Err(e)
                    if has_local
                        && (!seen_remotely
                            || format!("{e:#}").contains("couldn't find remote ref")
                            || holds_unpushed(project_path, &local, &tracking).await) => {}
                // Held by another tree, a diverged PR head is detached at the
                // remote's tip; a picked branch keeps its local commits, so the
                // fresh tree moves to the local tip.
                Ok(PrTree::Detached) if has_local && holds_unpushed(project_path, &local, &tracking).await => {
                    let path = worktrees_dir(Path::new(project_path)).join(name).to_string_lossy().into_owned();
                    run(&path, &["checkout", "-q", "--detach", &local]).await?;
                    return Ok(PrTree::Detached);
                }
                made => return made,
            }
        }
    }
    if !has_local {
        bail!("there is no branch {branch} in {project_path} or on its remote");
    }
    let path = worktrees_dir(Path::new(project_path)).join(name).to_string_lossy().into_owned();
    if branch_checked_out(project_path, branch).await {
        run(project_path, &["worktree", "add", "--detach", "--end-of-options", &path, branch]).await?;
        return Ok(PrTree::Detached);
    }
    run(project_path, &["worktree", "add", "--end-of-options", &path, branch]).await?;
    Ok(PrTree::OnBranch)
}

/// Whether `local` holds commits `tracking`, the remote's copy as last
/// fetched, does not.
async fn holds_unpushed(project_path: &str, local: &str, tracking: &str) -> bool {
    resolve_commit(project_path, tracking).await.is_some()
        && git(project_path, &["merge-base", "--is-ancestor", local, tracking]).await.is_none()
}

/// The remote `branch` lives on: the one it tracks, else one holding a
/// remote-tracking copy of it (`origin` first), else `origin`, else any.
pub(crate) async fn branch_remote(cwd: &str, branch: &str) -> Option<String> {
    let tracked = git_line(cwd, &["config", "--get", &format!("branch.{branch}.remote")]).await;
    if let Some(remote) = tracked.filter(|r| r != ".") {
        return Some(remote);
    }
    let listed = git(cwd, &["remote"]).await?;
    let mut remotes: Vec<&str> = listed.lines().map(str::trim).filter(|r| !r.is_empty()).collect();
    remotes.sort_by_key(|r| *r != "origin");
    for remote in &remotes {
        if resolve_commit(cwd, &format!("refs/remotes/{remote}/{branch}")).await.is_some() {
            return Some(remote.to_string());
        }
    }
    remotes.first().map(|r| r.to_string())
}

/// Whether `branch` is the repo's default, the one [`default_base`] names on
/// `origin` — which a new task starts from, fetched, whatever was picked.
pub async fn is_default_branch(cwd: &str, branch: &str) -> bool {
    default_base(cwd).await.is_some_and(|base| base.strip_prefix("origin/") == Some(branch))
}

/// [`default_base`], fetched first: the ref a new task's tree starts from,
/// picked or not, so it starts at the remote's newest commit rather than
/// wherever this clone last fetched. A fetch that fails or outlasts
/// [`DEFAULT_FETCH_LIMIT`] still answers the ref as it stands, the CLI's own
/// fallback when its `-w` fetch fails.
pub async fn fetched_default_base(cwd: &str) -> Option<String> {
    let base = default_base(cwd).await?;
    if let Some(branch) = base.strip_prefix("origin/") {
        let refspec = format!("+refs/heads/{branch}:refs/remotes/origin/{branch}");
        let fetched = async {
            match fetch(cwd, "origin", &refspec).await {
                // Another fetch of it, one ahead of a task beside the task's
                // own, held the ref for the moment this one wanted it.
                Err(e) if format!("{e:#}").contains("cannot lock ref") => fetch(cwd, "origin", &refspec).await,
                answer => answer,
            }
        };
        match tokio::time::timeout(DEFAULT_FETCH_LIMIT, fetched).await {
            Ok(Ok(_)) => {
                fetched_at().insert(cwd.to_string(), Instant::now());
            }
            Ok(Err(e)) => eprintln!("[fetch] {base} in {cwd}, starting from it as last fetched: {e:#}"),
            Err(_) => eprintln!("[fetch] {base} in {cwd} timed out, starting from it as last fetched"),
        }
    }
    Some(base)
}

/// When each checkout's default branch was last fetched here.
static FETCHED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

fn fetched_at() -> std::sync::MutexGuard<'static, HashMap<String, Instant>> {
    FETCHED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `cwd`'s default branch was fetched here within `within`.
pub fn fetched_within(cwd: &str, within: Duration) -> bool {
    fetched_at().get(cwd).is_some_and(|at| at.elapsed() < within)
}

/// How often [`fetch_ahead`] fetches one checkout, however often it is asked.
const AHEAD_EVERY: Duration = Duration::from_secs(30);

/// Fetches `cwd`'s default branch behind the caller, while the reader types
/// the task that will start from it. The task still fetches on its own, so
/// this decides nothing but how likely that fetch is to find nothing new.
pub fn fetch_ahead(cwd: &str) {
    static UNDER_WAY: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
    let under_way = || UNDER_WAY.lock().unwrap_or_else(|e| e.into_inner());
    if fetched_within(cwd, AHEAD_EVERY) || !under_way().insert(cwd.to_string()) {
        return;
    }
    let cwd = cwd.to_string();
    tokio::spawn(async move {
        fetched_default_base(&cwd).await;
        under_way().remove(&cwd);
    });
}

/// The commit a new task starts from as last fetched, with the fetch that
/// says whether it has moved since under way, so the tree is made during that
/// fetch rather than after it.
pub struct Start {
    pub commit: String,
    fetched: tokio::task::JoinHandle<Option<String>>,
}

impl Start {
    /// `None` where there is no `origin` to fetch, so nothing to wait on.
    pub async fn at(cwd: &str) -> Option<Self> {
        let base = default_base(cwd).await.filter(|base| base.starts_with("origin/"))?;
        let commit = resolve_commit(cwd, &base).await?;
        let cwd = cwd.to_string();
        let fetched = tokio::spawn(async move {
            fetched_default_base(&cwd).await?;
            resolve_commit(&cwd, &base).await
        });
        Some(Self { commit, fetched })
    }

    /// Waits out the fetch and answers the commit the task starts from after
    /// all, where that is another one.
    pub async fn moved(self) -> Option<String> {
        let now = self.fetched.await.ok()??;
        (now != self.commit).then_some(now)
    }
}

/// Whether git runs something of the reader's own after a checkout, which may
/// leave the tree changed or cost as much again to run twice.
pub async fn hooks_checkout(cwd: &str) -> bool {
    let (file, configured) = tokio::join!(
        git_line(cwd, &["rev-parse", "--git-path", "hooks/post-checkout"]),
        git(cwd, &["config", "--get-regexp", r"^hook\..*\.event$", "^post-checkout$"]),
    );
    configured.is_some() || file.is_some_and(|file| Path::new(cwd).join(file).exists())
}

/// Puts a tree [`create_worktree`] just made at `path` on `commit` instead, as
/// if it had been made from it.
pub async fn restart_worktree(path: &str, name: &str, commit: &str) -> Result<()> {
    run(path, &["switch", "-q", "--no-track", "-C", &worktree_branch(name), commit]).await
}

/// [`snapshot_tree`] of a tree just made: its commit's own tree wherever git
/// finds nothing changed in it, which costs no walk through a second index.
pub async fn fresh_tree(cwd: &str) -> Option<String> {
    let (status, tree) = tokio::join!(git(cwd, &["status", "--porcelain"]), head_tree(cwd));
    match status.is_some_and(|status| status.is_empty()) {
        true => tree,
        false => snapshot_tree(cwd).await,
    }
}

/// How long [`create_worktree_on_branch`] waits on its fetch.
const FETCH_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// How long [`fetched_default_base`] waits on its fetch. Shorter, as it has a
/// fallback and runs inside `send_msg`, which a client waits on for 60s: a
/// hung remote taking all of that reads as a failed send whose task starts.
const DEFAULT_FETCH_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

/// The remote of the checkout at `cwd` that [`remote_in`] picks for `repo`.
pub(crate) async fn remote_for(cwd: &str, repo: &str) -> Option<String> {
    let out = git(cwd, &["remote", "-v"]).await?;
    remote_in(&parse_remotes(&out), repo).map(str::to_string)
}

/// `git remote -v` as each remote's name and its URL's [`repo_key`].
fn parse_remotes(out: &str) -> Vec<(&str, String)> {
    out.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?, repo_key(fields.next()?)))
        })
        .collect()
}

/// The remote whose URL names `repo` (`host/owner/name`), else one naming
/// `owner/name` on any host.
fn remote_in<'a>(remotes: &[(&'a str, String)], repo: &str) -> Option<&'a str> {
    let tail = repo.split_once('/').map_or(repo, |(_, tail)| tail);
    remotes
        .iter()
        .find(|(_, key)| key == repo)
        .or_else(|| remotes.iter().find(|(_, key)| key.ends_with(&format!("/{tail}"))))
        .map(|(name, _)| *name)
}

/// Deletes a worktree directory and the branch it was checked out on.
///
/// Order is load-bearing at both ends. The unlock has to come first because
/// the lock a `-p` session left behind makes git refuse the removal outright
/// (see [`lock_owner_pid`]); the branch delete has to come last because
/// `git branch -D` refuses a branch some worktree still has checked out, which
/// is exactly what this branch was a moment ago.
///
/// A live lock is the one thing that stops this: unlocking a tree another
/// session is working in would delete files out from under it. Everything else
/// — a missing directory, a registration git has already forgotten — is a
/// worktree that is already gone, and reports success, since the caller's next
/// step is to record that it is gone either way.
///
/// The branch delete is best-effort and reported through the return value
/// rather than as a failure: the directory is what the reader asked to be rid
/// of, and a branch left behind is tidy-up, not a failed removal.
pub async fn remove_worktree(project_path: &str, worktree_path: &str, branch: Option<&str>) -> Result<bool> {
    let project = PathBuf::from(project_path);
    let tree = PathBuf::from(worktree_path);

    if !is_managed_worktree(&project, &tree) {
        bail!("{worktree_path} is not a worktree Dray created, so it will not be removed");
    }

    // The lock alone, not the whole disposition: that also counts dirty files
    // and unpushed commits, two walks of a tree about to be deleted.
    if tree.is_dir() {
        if let Some(reason) = live_lock(worktree_path, project_path).await {
            bail!("that worktree is in use by another session ({reason})");
        }
    }

    // Failure is the ordinary case — most trees are not locked at all — so the
    // result is dropped rather than checked.
    let _ = git(project_path, &["worktree", "unlock", worktree_path]).await;

    if Path::new(worktree_path).exists() {
        if let Err(e) = run(project_path, &["worktree", "remove", "--force", worktree_path]).await {
            // Git no longer recognising the tree is the outcome we wanted, not
            // a failure: prune the stale registration and carry on. Anything
            // else is a real refusal and the reader has to see it.
            if !is_stale_worktree_error(&e.to_string()) {
                return Err(e);
            }
        }
    }

    // Runs whichever way the removal above went — a directory deleted by hand
    // leaves a registration behind that nothing else clears.
    let _ = git(project_path, &["worktree", "prune"]).await;

    let Some(branch) = branch else {
        return Ok(false);
    };

    // `--end-of-options` so a branch whose name begins with `-` is a name and
    // not a flag. The name comes from our own index, but it was minted from a
    // worktree name the user could have chosen.
    Ok(run(
        project_path,
        &["branch", "-D", "--end-of-options", branch],
    )
    .await
    .is_ok())
}

/// Git's ways of saying "that isn't a worktree I know about", which is success
/// dressed as an error for a caller trying to be rid of it.
fn is_stale_worktree_error(stderr: &str) -> bool {
    let stderr = stderr.to_lowercase();
    stderr.contains("is not a working tree")
        || stderr.contains("not a valid directory")
        || stderr.contains("validation failed")
}

/// Something to start on, read off a checkout for onboarding's first-task page
/// when its repository has no open issues or pull requests.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
pub struct WorkSuggestion {
    pub title: String,
    /// The branch or file it came from, drawn small beside the title.
    pub detail: String,
    /// Unix seconds of the commit it came from, for a "2d" after `detail`.
    pub at: Option<i64>,
    /// What the bot is told when it is picked.
    pub prompt: String,
}

/// Up to four things to start on in the checkout at `cwd`: branches with
/// unmerged work, the newest change, and the file holding the most TODOs.
/// Empty for a folder that is no checkout.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn work_suggestions(cwd: String) -> Vec<WorkSuggestion> {
    let now = chrono::Utc::now().timestamp();
    let recent = |at: i64| now - at < 30 * 86_400;
    let base = default_base(&cwd).await.unwrap_or_else(|| "HEAD".into());
    let mut out = Vec::new();

    let refs = git(&cwd, &["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)\t%(committerdate:unix)", "refs/heads"])
        .await
        .unwrap_or_default();
    for line in refs.lines() {
        let Some((branch, at)) = line.split_once('\t') else { continue };
        let Ok(at) = at.parse::<i64>() else { continue };
        if !recent(at) || out.len() == 2 {
            break;
        }
        let Some(words) = branch_words(branch) else { continue };
        let ahead = git_line(&cwd, &["rev-list", "--count", &format!("{base}..{branch}"), "--"]).await;
        if ahead.as_deref().is_none_or(|n| n == "0") {
            continue;
        }
        out.push(WorkSuggestion {
            title: format!("Finish the {words} work"),
            detail: branch.to_string(),
            at: Some(at),
            prompt: format!("Finish the work on the {branch} branch."),
        });
    }

    if let Some(last) = git_line(&cwd, &["log", "-1", "--no-merges", "--format=%s\t%ct", &base, "--"]).await {
        if let Some((subject, at)) = last.split_once('\t').and_then(|(s, at)| Some((s, at.parse::<i64>().ok()?))) {
            if recent(at) {
                let branch = base.rsplit('/').next().unwrap_or(&base);
                out.push(WorkSuggestion {
                    title: format!("Test the latest change: {subject}"),
                    detail: branch.to_string(),
                    at: Some(at),
                    prompt: format!("Test the latest change on {branch}, \"{subject}\", and fix what fails."),
                });
            }
        }
    }

    let todos = git(&cwd, &["grep", "-c", "-I", "-E", r"\b(TODO|FIXME)\b"]).await.unwrap_or_default();
    if let Some((path, count)) = most_todos(&todos) {
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.push(WorkSuggestion {
            title: format!("Clear the {count} TODOs in {name}"),
            detail: name.clone(),
            at: None,
            prompt: format!("Clear the {count} TODOs in {path}."),
        });
    }
    out
}

/// A branch's name as words for a title, or `None` for one that says nothing:
/// the default branch, or a name a tool minted.
fn branch_words(branch: &str) -> Option<String> {
    let last = branch.rsplit('/').next().unwrap_or(branch);
    if ["main", "master", "develop", "trunk"].contains(&last) || last.starts_with("worktree-") || branch.starts_with("dray/") {
        return None;
    }
    let words = last.replace(['-', '_'], " ");
    let words = words.trim();
    (!words.is_empty()).then(|| words.to_string())
}

/// The file with the most TODOs in `git grep -c`'s answer, where it has two or
/// more and is not vendored or built.
fn most_todos(grep: &str) -> Option<(&str, u32)> {
    grep.lines()
        .filter_map(|l| l.rsplit_once(':'))
        .filter(|(path, _)| !["node_modules/", "vendor/", "dist/", "build/", ".min."].iter().any(|skip| path.contains(skip)))
        .filter_map(|(path, n)| Some((path, n.parse::<u32>().ok()?)))
        .filter(|(_, n)| *n >= 2)
        .max_by_key(|(_, n)| *n)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn suggestions_skip_minted_branches_and_vendored_todos() {
        assert_eq!(branch_words("csv-streaming").as_deref(), Some("csv streaming"));
        assert_eq!(branch_words("fix/retry_schedule").as_deref(), Some("retry schedule"));
        assert_eq!(branch_words("worktree-crisp-ochre-fjord"), None);
        assert_eq!(branch_words("main"), None);
        let grep = "node_modules/x.js:40\nsrc/invoice-pdf.tsx:3\nsrc/a.ts:1\n";
        assert_eq!(most_todos(grep), Some(("src/invoice-pdf.tsx", 3)));
        assert_eq!(most_todos("src/a.ts:1\n"), None);
    }

    /// The match a remote create finds its checkout by: one repository, every
    /// spelling a clone might have.
    #[test]
    fn one_repository_has_one_key_however_it_was_cloned() {
        for url in [
            "git@github.com:monorepo-labs/dray.git",
            "https://github.com/monorepo-labs/dray",
            "https://user@github.com/Monorepo-Labs/dray.git/",
            "ssh://git@github.com/monorepo-labs/dray.git",
        ] {
            assert_eq!(repo_key(url), "github.com/monorepo-labs/dray", "{url}");
        }
    }

    /// `--project` on a sandbox names a repo however it is written; a path never does.
    #[test]
    fn a_repo_named_outright_keys_as_its_remote_would() {
        for spec in [
            "yogesharc/yogesh",
            "Yogesharc/Yogesh.git",
            "github.com/yogesharc/yogesh",
            "https://github.com/yogesharc/yogesh",
            "https://github.com/yogesharc/yogesh.git",
            "https://github.com/yogesharc/yogesh/",
            "http://www.github.com/yogesharc/yogesh",
            "git@github.com:yogesharc/yogesh.git",
        ] {
            assert_eq!(github_repo_named(spec).as_deref(), Some("github.com/yogesharc/yogesh"), "{spec}");
        }
        for spec in [
            "/home/me/yogesh",
            "./yogesh",
            "~/code/yogesh",
            "~",
            "yogesh",
            "a/b/c",
            "../x",
            "owner/..",
            "https://gitlab.com/a/b",
            "https://github.com/a/b/tree/main",
            "C:\\code\\b",
        ] {
            assert_eq!(github_repo_named(spec), None, "{spec}");
        }
    }

    /// GitHub's other hosts and a port in the URL still key as github.com.
    #[test]
    fn github_over_443_keys_as_github() {
        for url in [
            "ssh://git@ssh.github.com:443/monorepo-labs/dray.git",
            "git@ssh.github.com:monorepo-labs/dray.git",
            "https://www.github.com/monorepo-labs/dray",
            "https://github.com:443/monorepo-labs/dray.git",
        ] {
            assert_eq!(repo_key(url), "github.com/monorepo-labs/dray", "{url}");
        }
        assert_eq!(repo_key("ssh://git@gitlab.example:2222/a/b.git"), "gitlab.example/a/b");
        assert_eq!(repo_key("ssh://git@[::1]:2222/a/b.git"), "[::1]/a/b", "IPv6 keeps its address");
        assert_eq!(repo_key("https://[fe80::1]/a/b"), "[fe80::1]/a/b");
        assert_eq!(repo_key("file:///srv/x.git"), "/srv/x");
    }

    /// The host `ssh -G` is asked about: SSH remotes alone.
    #[test]
    fn an_ssh_remote_names_its_host() {
        assert_eq!(ssh_host("git@github-work:a/b.git"), Some("github-work"));
        assert_eq!(ssh_host("ssh://git@work:22/a/b"), Some("work"));
        assert_eq!(ssh_host("git+ssh://work/a/b"), Some("work"));
        assert_eq!(ssh_host("https://github.com/a/b"), None);
    }

    #[test]
    fn remote_v_lists_each_fetch_url_once() {
        let listed = "origin\tgit@work:a/b.git (fetch)\norigin\tgit@work:a/b.git (push)\nup\thttps://github.com/a/b (fetch)\nup\thttps://github.com/a/b (push)\n";
        assert_eq!(fetch_urls(listed).collect::<Vec<_>>(), [("origin", "git@work:a/b.git"), ("up", "https://github.com/a/b")]);
    }

    /// A checkout whose only GitHub remote is not `origin` keys as GitHub.
    #[tokio::test]
    async fn a_github_remote_not_named_origin_is_found() {
        let dir = scratch_repo().await;
        let cwd = dir.to_str().unwrap();
        assert_eq!(shared_remote(cwd).await, None);
        git(cwd, &["remote", "add", "origin", "/srv/x.git"]).await.unwrap();
        git(cwd, &["remote", "add", "upstream", "git@github.com:Monorepo-Labs/dray.git"]).await.unwrap();
        assert_eq!(shared_remote(cwd).await.as_deref(), Some("github.com/monorepo-labs/dray"));
        let _ = fs::remove_dir_all(&dir).await;
    }

    #[test]
    fn only_a_network_remote_names_a_shared_repository() {
        for url in [
            "git@github.com:a/b.git",
            "github.com:a/b",
            "https://github.com/a/b",
            "ssh://git@github.com/a/b.git",
        ] {
            assert!(is_network_url(url), "{url}");
        }
        for url in [
            "/srv/x.git",
            "../x.git",
            "./x",
            "repos/x.git",
            "repos/a:b",
            "file:///srv/x.git",
            "file://localhost/srv/x.git",
            "C:\\repos\\x.git",
        ] {
            assert!(!is_network_url(url), "{url}");
        }
    }

    /// Local and remote-tracking `worktree-*` branches both claim their name;
    /// every other ref is ignored, nested ones included, and the remote need
    /// not be `origin`.
    #[test]
    fn worktree_branch_names_come_from_both_ref_spaces() {
        let raw = "refs/heads/main\nrefs/heads/worktree-jolly-gold-cedar\nrefs/heads/fix/worktree-amber-jade-kite\nrefs/heads/fix/pr-tab-survives-worktree-delete\nrefs/remotes/origin/HEAD\nrefs/remotes/origin/main\nrefs/remotes/origin/worktree-calm-navy-isle\nrefs/remotes/origin/fix/worktree-amber-jade-kite\nrefs/remotes/fork/worktree-keen-plum-kite\nrefs/remotes/origin/worktree-\nrefs/tags/worktree-tagged\n";
        assert_eq!(
            parse_worktree_branch_names(raw),
            vec!["jolly-gold-cedar", "calm-navy-isle", "keen-plum-kite"]
        );
    }

    // The verbatim reason `claude -p --worktree` leaves behind, captured from
    // v2.1.239 — a `-p` run never releases it, so this is the string almost
    // every removal has to get past.
    const LOCK_REASON: &str = "claude session locktest (pid 33393 start Sun Aug 23 07:44:13 2026)";

    const WORKTREE_LIST: &str = "worktree /repo\nHEAD abc\nbranch refs/heads/main\n\nworktree /repo/.claude/worktrees/one\nHEAD def\nbranch refs/heads/worktree-one\nlocked claude session locktest (pid 33393 start Sun Aug 23 07:44:13 2026)\n\nworktree /repo/.claude/worktrees/two\nHEAD 012\nbranch refs/heads/worktree-two\n";

    #[test]
    fn reads_the_pid_out_of_a_lock_reason() {
        assert_eq!(lock_owner_pid(LOCK_REASON), Some(33393));
        // A lock someone set by hand names no pid, so it can never be read as
        // ours to clear.
        assert_eq!(lock_owner_pid("do not touch"), None);
        assert_eq!(lock_owner_pid("(pid )"), None);
    }

    #[test]
    fn finds_the_lock_for_one_worktree_only() {
        assert_eq!(
            parse_lock_reason(WORKTREE_LIST, Path::new("/repo/.claude/worktrees/one")),
            Some(LOCK_REASON.to_string())
        );
        // The unlocked record sits after the locked one, so a parser that
        // didn't reset on each `worktree` line would report its neighbour's.
        assert_eq!(
            parse_lock_reason(WORKTREE_LIST, Path::new("/repo/.claude/worktrees/two")),
            None
        );
        assert_eq!(parse_lock_reason(WORKTREE_LIST, Path::new("/repo")), None);
    }

    #[test]
    fn only_direct_children_of_the_worktrees_dir_are_removable() {
        let repo = Path::new("/repo");

        assert!(is_managed_worktree(
            repo,
            Path::new("/repo/.claude/worktrees/one")
        ));

        // Each of these once resolved into something that is not a worktree.
        for path in [
            "/repo",
            "/repo/.claude/worktrees",
            "/repo/.claude/worktrees/one/src",
            "/repo/.claude/worktrees/../../etc",
            "/elsewhere/.claude/worktrees/one",
            "/repo/src",
        ] {
            assert!(
                !is_managed_worktree(repo, Path::new(path)),
                "{path} must not be removable"
            );
        }
    }

    #[test]
    fn a_forgotten_registration_reads_as_already_gone() {
        assert!(is_stale_worktree_error(
            "fatal: '/repo/.claude/worktrees/one' is not a working tree"
        ));
        // A locked tree is a refusal to respect, not a tree to prune.
        assert!(!is_stale_worktree_error(
            "fatal: cannot remove a locked working tree"
        ));
    }

    #[test]
    fn parses_branch_lines_and_drops_blanks() {
        let raw = "main\nfeat/one\n\n  spaced  \n";

        assert_eq!(parse_branches(raw), vec!["main", "feat/one", "spaced"],);
    }

    #[test]
    fn empty_output_is_no_branches() {
        assert!(parse_branches("").is_empty());
        assert!(parse_branches("\n\n").is_empty());
    }

    // The two fixtures below are the verbatim output of
    // `git diff -M -z --name-status` and `--numstat` over a scratch repo
    // carrying one of every status: a rename, a binary edit, a delete, a
    // modify, and an add whose name contains a space.
    const NAME_STATUS: &str =
        "R100\0before.txt\0after.txt\0M\0bin.dat\0D\0gone.txt\0M\0keep.txt\0A\0spaced name.txt\0";
    const NUMSTAT: &str = "0\t0\t\0before.txt\0after.txt\0-\t-\tbin.dat\00\t2\tgone.txt\01\t0\tkeep.txt\02\t0\tspaced name.txt\0";

    #[test]
    fn parses_name_status_including_rename_pairs() {
        let parsed = parse_name_status(NAME_STATUS);

        assert_eq!(
            parsed,
            vec![
                (
                    "R100".into(),
                    "after.txt".into(),
                    Some("before.txt".into())
                ),
                ("M".into(), "bin.dat".into(), None),
                ("D".into(), "gone.txt".into(), None),
                ("M".into(), "keep.txt".into(), None),
                ("A".into(), "spaced name.txt".into(), None),
            ],
        );
    }

    #[test]
    fn parses_numstat_counts_renames_and_binaries() {
        let parsed = parse_numstat(NUMSTAT);

        // The rename is keyed by its new name, matching name-status.
        let renamed = &parsed["after.txt"];
        assert_eq!((renamed.added, renamed.removed, renamed.binary), (0, 0, false));

        // Binary reports `-` for both counts, which must not read as a change
        // of zero lines that happens to be text.
        assert!(parsed["bin.dat"].binary);

        let keep = &parsed["keep.txt"];
        assert_eq!((keep.added, keep.removed), (1, 0));
        // A path with a space survives, which is the whole reason for `-z`.
        assert_eq!(parsed["spaced name.txt"].added, 2);
    }

    #[test]
    fn merges_status_and_counts_onto_one_row_per_file() {
        let merged = merge_changes(parse_name_status(NAME_STATUS), &parse_numstat(NUMSTAT));

        // One row per file — a rename is not split into a delete plus an add.
        assert_eq!(merged.len(), 5);

        let renamed = &merged[0];
        assert_eq!(renamed.status, ChangeStatus::Renamed);
        assert_eq!(renamed.path, "after.txt");
        assert_eq!(renamed.old_path.as_deref(), Some("before.txt"));

        assert_eq!(merged[1].status, ChangeStatus::Modified);
        assert!(merged[1].binary);
        assert_eq!(merged[2].status, ChangeStatus::Deleted);
        assert_eq!(merged[2].removed, 2);
        assert_eq!(merged[4].status, ChangeStatus::Added);
    }

    #[test]
    fn empty_diff_is_no_files() {
        assert!(merge_changes(parse_name_status(""), &parse_numstat("")).is_empty());
    }

    #[test]
    fn reads_status_from_the_letter_not_the_similarity_score() {
        assert_eq!(ChangeStatus::from_code("R100"), ChangeStatus::Renamed);
        assert_eq!(ChangeStatus::from_code("C75"), ChangeStatus::Renamed);
        assert_eq!(ChangeStatus::from_code("A"), ChangeStatus::Added);
        assert_eq!(ChangeStatus::from_code("D"), ChangeStatus::Deleted);
        // An unfamiliar code degrades to a plain edit rather than vanishing:
        // git also emits T (type change), U (unmerged), and X.
        assert_eq!(ChangeStatus::from_code("T"), ChangeStatus::Modified);
        assert_eq!(ChangeStatus::from_code(""), ChangeStatus::Modified);
    }

    /// Builds a throwaway repo with one commit. The parser tests above cover
    /// the formats; this exists for the snapshot itself, where the failure
    /// modes are all environmental — a `GIT_INDEX_FILE` that didn't take, a
    /// `--git-path` resolved against the wrong directory — and none of them
    /// show up in a string fixture.
    pub(crate) async fn scratch_repo() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dray-gittest-{}", Uuid::now_v7()));
        fs::create_dir_all(&dir).await.unwrap();
        let at = dir.to_str().unwrap();

        run(at, &["init", "-q", "."]).await.unwrap();
        run(at, &["config", "user.email", "t@example.com"])
            .await
            .unwrap();
        run(at, &["config", "user.name", "Test"]).await.unwrap();

        fs::write(dir.join("keep.txt"), "a\nb\nc\n").await.unwrap();
        fs::write(dir.join("gone.txt"), "x\ny\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "init"]).await.unwrap();

        dir
    }

    /// What GitLab is recognised by: every network remote, origin first, a
    /// local path left out, nested groups kept whole.
    #[tokio::test]
    async fn remote_keys_list_network_remotes_origin_first() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        assert!(remote_keys(at).await.is_empty());
        run(at, &["remote", "add", "backup", "/tmp/elsewhere.git"]).await.unwrap();
        run(at, &["remote", "add", "mirror", "https://github.com/acme/app.git"]).await.unwrap();
        run(at, &["remote", "add", "origin", "git@gitlab.example.com:acme/platform/app.git"]).await.unwrap();
        assert_eq!(remote_keys(at).await, ["gitlab.example.com/acme/platform/app", "github.com/acme/app"]);
        let _ = fs::remove_dir_all(&dir).await;
    }

    /// An SSH alias is taken through `ssh -G` to the host it names; one the
    /// config says nothing about names itself.
    #[tokio::test]
    async fn an_ssh_alias_with_no_config_keys_as_itself() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        run(at, &["remote", "add", "origin", "gl-dray-test-alias:acme/app.git"]).await.unwrap();
        assert_eq!(remote_keys(at).await, ["gl-dray-test-alias/acme/app"]);
        let _ = fs::remove_dir_all(&dir).await;
    }

    /// The question asked where `gh` is missing, and the whole of what keeps a
    /// machine without the CLI from growing a PR tab on every session: a repo
    /// with no GitHub remote must answer no, and a remote that is not `origin`
    /// must still answer yes.
    #[tokio::test]
    async fn a_github_remote_is_found_under_any_name() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        assert!(
            !has_github_remote(at).await,
            "a repo with no remote at all has no GitHub remote",
        );

        run(at, &["remote", "add", "origin", "https://gitlab.com/a/b.git"])
            .await
            .unwrap();
        assert!(
            !has_github_remote(at).await,
            "somebody else's host is not GitHub",
        );

        // A remote whose *name* holds the host, pointing somewhere else: what a
        // contains-check over `remote -v` cannot tell from the real thing.
        run(at, &["remote", "add", "github.com-mirror", "https://example.test/a/b.git"])
            .await
            .unwrap();
        assert!(
            !has_github_remote(at).await,
            "the name is not the host",
        );

        run(at, &["remote", "add", "upstream", "git@github.com:a/b.git"])
            .await
            .unwrap();
        assert!(
            has_github_remote(at).await,
            "the ssh spelling counts, and so does a remote that isn't origin",
        );

        assert_eq!(sole_github_slug(at).await, None, "several remotes are `gh`'s to choose between");
        for other in ["origin", "github.com-mirror"] {
            run(at, &["remote", "remove", other]).await.unwrap();
        }
        assert_eq!(sole_github_slug(at).await.as_deref(), Some("a/b"));
        run(at, &["config", "remote.upstream.gh-resolved", "c/d"]).await.unwrap();
        assert_eq!(sole_github_slug(at).await, None, "picked with `gh repo set-default`");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// The host rule on its own, where a repo per case would be a repo per
    /// line. The lookalikes are the point: each one passes a substring test.
    #[test]
    fn a_remote_url_answers_with_its_host_alone() {
        for url in [
            "https://github.com/a/b.git",
            "git@github.com:a/b.git",
            "ssh://git@github.com/a/b.git",
            "git://github.com/a/b",
            "https://token@github.com/a/b.git",
        ] {
            assert_eq!(remote_host(url), Some("github.com"), "{url}");
        }

        for url in [
            "https://github.com.example.net/a/b.git",
            "git@notgithub.com:a/b.git",
            "https://gitlab.com/a/b.git",
            "/srv/mirrors/github.com/a/b.git",
            "../github.com/a/b.git",
            // A legal relative remote, and the one local path that reads as a
            // host: no scheme and no scp colon to say otherwise.
            "github.com/mirrors/repo",
        ] {
            assert_ne!(remote_host(url), Some("github.com"), "{url}");
        }
    }

    /// The other half of a slug, and the four spellings a clone leaves behind.
    /// `.git` is on some and not others, and the scp form's separator is a
    /// colon where every other one is a slash — read wrong, either costs an
    /// `owner/repo` that names nothing on GitHub's side.
    #[test]
    fn a_remote_url_answers_with_its_owner_and_repo() {
        for url in [
            "https://github.com/monorepo-labs/dray.git",
            "https://github.com/monorepo-labs/dray",
            "git@github.com:monorepo-labs/dray.git",
            "ssh://git@github.com/monorepo-labs/dray.git",
            "https://token@github.com/monorepo-labs/dray.git",
            "https://x-access-token:ghs_abc@github.com/monorepo-labs/dray.git",
            "ssh://git@github.com:22/monorepo-labs/dray.git",
            "https://github.com/monorepo-labs/dray/",
        ] {
            assert_eq!(remote_path(url), Some("monorepo-labs/dray"), "{url}");
        }

        for url in [
            // The host's root names no repository.
            "https://github.com/",
            "https://github.com",
            "git@github.com:",
            // Three segments is not a slug, and taking the first two of one
            // reaches a different repository than the remote points at.
            "https://github.com/a/b/c.git",
        ] {
            assert_eq!(remote_path(url), None, "{url}");
        }
    }

    /// Adds a worktree the way Claude Code does — under `.claude/worktrees/`,
    /// on a `worktree-<name>` branch — and locks it the way a `-p` session
    /// leaves it locked.
    async fn scratch_worktree(dir: &Path, name: &str, lock: Option<&str>) -> PathBuf {
        let at = dir.to_str().unwrap();
        let path = dir.join(".claude").join("worktrees").join(name);
        let branch = format!("worktree-{name}");

        run(
            at,
            &["worktree", "add", "-q", "-b", &branch, path.to_str().unwrap()],
        )
        .await
        .unwrap();

        if let Some(reason) = lock {
            run(
                at,
                &["worktree", "lock", "--reason", reason, path.to_str().unwrap()],
            )
            .await
            .unwrap();
        }

        path
    }

    /// The whole point of the function: the tree holds the commits of the ref
    /// it was based on, not whatever the default branch is at. That is what
    /// `claude -w` cannot be asked for.
    #[tokio::test]
    async fn creates_a_worktree_at_the_ref_it_was_given() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        // Work sitting on a branch nobody pushed — the case a reviewer spawned
        // off `origin/<default>` would find nothing of.
        run(at, &["checkout", "-q", "-b", "authors-work"]).await.unwrap();
        fs::write(dir.join("feature.txt"), "the work\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "the work"]).await.unwrap();
        run(at, &["checkout", "-q", "-"]).await.unwrap();

        let path = create_worktree(at, "reviewer", "authors-work")
            .await
            .expect("a branch that exists is a base");

        assert!(
            Path::new(&path).join("feature.txt").exists(),
            "the base's own commits are missing from the tree"
        );
        // Its own branch, not the author's: git would refuse to check that one
        // out twice, and a session that shares a branch can move it.
        assert_eq!(
            current_branch(&path).await.as_deref(),
            Some("worktree-reviewer")
        );
        // `--no-track`, or every push from this session would aim at the base.
        assert_eq!(
            git(at, &["config", "--get", "branch.worktree-reviewer.merge"]).await,
            None
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    /// Refused before anything is on disk, so a typo costs an error rather than
    /// a half-made tree the reader has to clean up.
    #[tokio::test]
    async fn refuses_a_base_the_repo_cannot_resolve() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        let err = create_worktree(at, "nope", "no-such-branch")
            .await
            .expect_err("an unresolvable base is not a base");
        assert!(err.to_string().contains("no-such-branch"), "unhelpful: {err}");

        assert!(!dir.join(".claude").join("worktrees").join("nope").exists());
        let branches = git(at, &["branch", "--list", "worktree-nope"]).await.unwrap();
        assert!(branches.trim().is_empty(), "branch left behind: {branches}");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// A commit is as good a base as a branch, and `resolve_commit` peels a
    /// tag rather than handing `worktree add` something it will refuse late.
    #[tokio::test]
    async fn a_commit_and_a_tag_are_both_bases() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        let head = git(at, &["rev-parse", "HEAD"]).await.unwrap();
        let head = head.trim();
        run(at, &["tag", "v1"]).await.unwrap();

        assert_eq!(resolve_commit(at, "v1").await.as_deref(), Some(head));
        create_worktree(at, "at-a-commit", head)
            .await
            .expect("a commit is a base");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// The branch a worktree gets is the one `worktree_branch` names.
    ///
    /// `resolve_unclaimed_worktree_name` refuses a name whose branch already
    /// exists, because `-B` would reset it and take any commits on it with it —
    /// and that check is only worth anything while the two agree. Drift here is
    /// silent in the worst direction: the resolver would look for a branch
    /// nothing ever creates, find none, and hand out the name it was meant to
    /// withhold.
    #[tokio::test]
    async fn the_branch_a_worktree_gets_is_the_one_named_for_it() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        create_worktree(at, "derived", "HEAD").await.unwrap();

        let branches = list_branches(at).await.unwrap().branches;
        assert!(
            branches.contains(&worktree_branch("derived")),
            "the resolver looks for {}, and found {branches:?}",
            worktree_branch("derived")
        );
    }

    /// The name is what the branch is derived from, so a branch left behind by
    /// a tree deleted outside Dray would make that name fail forever. `-B`
    /// resets it — and cannot reach a branch some worktree still holds, which
    /// is every case where the branch is somebody's live work.
    #[tokio::test]
    async fn a_leftover_branch_does_not_block_the_name() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        run(at, &["branch", "worktree-recycled"]).await.unwrap();
        create_worktree(at, "recycled", "HEAD")
            .await
            .expect("a branch with no worktree behind it is ours to reset");

        // And the live half: the same name a second time is git's refusal, not
        // a silent second checkout.
        let err = create_worktree(at, "recycled", "HEAD")
            .await
            .expect_err("a branch another worktree holds must not be reset");
        assert!(err.to_string().contains("already used"), "unexpected: {err}");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// `send_msg` undoes the tree when the index write that follows it fails,
    /// because removal is offered from a session's own row and an orphan with
    /// no row is one nothing in the app can reach. That rollback is this pair,
    /// so the pair has to close: no directory, no branch, no registration.
    #[tokio::test]
    async fn a_created_worktree_is_removable_again() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        let path = create_worktree(at, "rolled-back", "HEAD").await.unwrap();

        let deleted_branch = remove_worktree(at, &path, Some("worktree-rolled-back"))
            .await
            .expect("a tree we made a moment ago is ours to remove");

        // Unlocked, so this needs none of the unlock dance a `-w` tree does —
        // only the CLI locks trees, and only a `-p` run fails to release one.
        assert!(deleted_branch, "the branch outlived its worktree");
        assert!(!Path::new(&path).exists());

        let list = git(at, &["worktree", "list", "--porcelain"]).await.unwrap();
        assert!(!list.contains("rolled-back"), "registration left behind");

        // And the name is free again, which is what makes the rollback complete
        // rather than merely tidy.
        create_worktree(at, "rolled-back", "HEAD")
            .await
            .expect("a rolled-back name must not be burned");

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn a_detached_head_is_no_branch() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        assert!(current_branch(at).await.is_some());
        run(at, &["checkout", "-q", "--detach", "HEAD"]).await.unwrap();
        // `rev-parse --abbrev-ref` answers the literal string "HEAD" here,
        // which is the wrong answer this reads around.
        assert_eq!(current_branch(at).await, None);

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn removes_a_locked_worktree_and_its_branch() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        // A pid that cannot be running, which is what a `-p` session leaves
        // behind once its process is gone.
        let path = scratch_worktree(
            &dir,
            "one",
            Some("claude session one (pid 4294967294 start Sun Aug 23 07:44:13 2026)"),
        )
        .await;

        // Untracked work in the tree: `--force` has to carry it away, since
        // the reader was already told what would be lost.
        fs::write(path.join("scratch.txt"), "wip\n").await.unwrap();

        let deleted_branch = remove_worktree(at, path.to_str().unwrap(), Some("worktree-one"))
            .await
            .expect("a stale lock is ours to clear");

        assert!(deleted_branch, "the branch outlived its worktree");
        assert!(!path.exists(), "the directory is still on disk");

        let branches = git(at, &["branch", "--list", "worktree-one"]).await.unwrap();
        assert!(branches.trim().is_empty(), "branch left behind: {branches}");

        let list = git(at, &["worktree", "list", "--porcelain"]).await.unwrap();
        assert!(!list.contains("worktrees/one"), "registration left behind");

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn refuses_a_worktree_a_live_session_holds() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        // Our own pid: alive by definition, so the guard has to fire.
        let reason = format!("claude session two (pid {} start now)", std::process::id());
        let path = scratch_worktree(&dir, "two", Some(&reason)).await;

        let err = remove_worktree(at, path.to_str().unwrap(), Some("worktree-two"))
            .await
            .expect_err("a live lock must not be cleared");
        assert!(
            err.to_string().contains("another session"),
            "unhelpful refusal: {err}"
        );

        assert!(path.exists(), "a live session's files were deleted");

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn a_directory_deleted_by_hand_still_reports_success() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let path = scratch_worktree(&dir, "three", None).await;

        // What the reader does when they get tired of waiting for this button.
        fs::remove_dir_all(&path).await.unwrap();

        remove_worktree(at, path.to_str().unwrap(), Some("worktree-three"))
            .await
            .expect("an already-gone worktree is the outcome we wanted");

        // The stale registration is the part only the prune clears, and
        // leaving it makes the name unusable for the next session.
        let list = git(at, &["worktree", "list", "--porcelain"]).await.unwrap();
        assert!(
            !list.contains("worktrees/three"),
            "stale registration: {list}"
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn counts_what_removal_would_cost() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let path = scratch_worktree(&dir, "four", None).await;
        let tree = path.to_str().unwrap();

        let clean = worktree_disposition(tree, at).await;
        assert!(clean.exists);
        assert_eq!(clean.changed_files, 0);
        assert_eq!(clean.unpushed_commits, 0);
        assert_eq!(clean.locked_by, None);

        fs::write(path.join("wip.txt"), "x\n").await.unwrap();
        run(tree, &["add", "-A"]).await.unwrap();
        run(tree, &["commit", "-qm", "wip"]).await.unwrap();
        fs::write(path.join("later.txt"), "y\n").await.unwrap();

        let dirty = worktree_disposition(tree, at).await;
        assert_eq!(dirty.changed_files, 1, "the untracked file wasn't counted");
        // One commit, and only this branch holds it. The clean reading above
        // is the other half: the repo has no remote at all, and a count taken
        // against remotes alone called its whole history unpushed.
        assert_eq!(dirty.unpushed_commits, 1);

        // A branch some other ref also holds is not work this removal loses.
        run(at, &["update-ref", "refs/remotes/origin/four", "worktree-four"])
            .await
            .unwrap();
        let pushed = worktree_disposition(tree, at).await;
        assert_eq!(pushed.unpushed_commits, 0, "a pushed branch still warned");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// The removal deletes `worktree-<name>` whatever the tree has checked out,
    /// so commits left on it by a switch, or by a rebase stopped partway, count.
    #[tokio::test]
    async fn counts_commits_the_tree_moved_off() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let path = scratch_worktree(&dir, "moved", None).await;
        let tree = path.to_str().unwrap();
        fs::write(path.join("wip.txt"), "x\n").await.unwrap();
        run(tree, &["add", "-A"]).await.unwrap();
        run(tree, &["commit", "-qm", "wip"]).await.unwrap();

        run(tree, &["switch", "-qc", "other", "HEAD~"]).await.unwrap();
        assert_eq!(worktree_disposition(tree, at).await.unpushed_commits, 1, "on another branch");
        run(tree, &["switch", "-q", "--detach", "other"]).await.unwrap();
        assert_eq!(worktree_disposition(tree, at).await.unpushed_commits, 1, "detached");

        run(tree, &["switch", "-qc", "renamed", "worktree-moved"]).await.unwrap();
        assert_eq!(worktree_disposition(tree, at).await.unpushed_commits, 0, "the branch it moved to holds it");
        run(tree, &["switch", "-q", "other"]).await.unwrap();
        run(at, &["branch", "-qD", "renamed"]).await.unwrap();

        run(at, &["branch", "kept", "worktree-moved"]).await.unwrap();
        assert_eq!(worktree_disposition(tree, at).await.unpushed_commits, 0, "another branch holds it");

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn counts_new_files_git_was_told_to_hide() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        run(at, &["config", "status.showUntrackedFiles", "no"]).await.unwrap();
        let path = scratch_worktree(&dir, "hidden", None).await;
        fs::write(path.join("new.txt"), "x\n").await.unwrap();

        assert_eq!(worktree_disposition(path.to_str().unwrap(), at).await.changed_files, 1);

        fs::write(path.join("edited.txt"), "x\n").await.unwrap();
        run(path.to_str().unwrap(), &["add", "edited.txt"]).await.unwrap();
        assert_eq!(worktree_disposition(path.to_str().unwrap(), at).await.changed_files, 2, "beside a change git shows");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// An ignored file counts unless a folder it sits in is ignored whole, the
    /// project holds the same one, or it is a link.
    #[tokio::test]
    async fn counts_ignored_files_but_not_ignored_folders() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        fs::write(dir.join(".gitignore"), ".env*\nnode_modules\n/target/\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "ignore"]).await.unwrap();
        let path = scratch_worktree(&dir, "ignored", None).await;
        let tree = path.to_str().unwrap();
        for folder in ["node_modules/pkg", "target/debug", "web/node_modules"] {
            fs::create_dir_all(path.join(folder)).await.unwrap();
            fs::write(path.join(folder).join(".env"), "x\n").await.unwrap();
        }
        let ignored = |cost: WorktreeDisposition| (cost.ignored_files, cost.changed_files);
        assert_eq!(ignored(worktree_disposition(tree, at).await), (0, 0), "packages and build output");

        fs::write(path.join(".env"), "KEY=1\n").await.unwrap();
        assert_eq!(ignored(worktree_disposition(tree, at).await), (1, 1));
        fs::write(path.join("web/.env.local"), "KEY=2\n").await.unwrap();
        fs::write(path.join("new.txt"), "x\n").await.unwrap();
        assert_eq!(ignored(worktree_disposition(tree, at).await), (2, 3), "in a folder of nothing else, beside a new file");

        fs::write(dir.join(".env"), "KEY=1\n").await.unwrap();
        assert_eq!(ignored(worktree_disposition(tree, at).await), (1, 2), "the project holds the same one");
        fs::write(dir.join(".env"), "KEY=9\n").await.unwrap();
        assert_eq!(ignored(worktree_disposition(tree, at).await), (2, 3), "the project's differs");

        #[cfg(unix)]
        {
            fs::remove_file(path.join(".env")).await.unwrap();
            std::os::unix::fs::symlink(dir.join(".env"), path.join(".env")).unwrap();
            assert_eq!(ignored(worktree_disposition(tree, at).await), (1, 2), "a link");
        }

        fs::remove_dir_all(&dir).await.ok();
    }

    /// A worktree's submodules are clones of its own, so what only they hold
    /// goes with it.
    #[tokio::test]
    async fn counts_what_only_a_submodule_holds() {
        let inner = scratch_repo().await;
        let lib_repo = scratch_repo().await;
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let add = |from: &PathBuf, to| {
            ["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", from.to_str().unwrap(), to].map(str::to_string)
        };
        for (repo, from, to) in [(&lib_repo, &inner, "deep"), (&dir, &lib_repo, "lib")] {
            let repo = repo.to_str().unwrap();
            run(repo, &add(from, to).each_ref().map(|a| a.as_str())).await.unwrap();
            run(repo, &["commit", "-qm", "submodule"]).await.unwrap();
        }
        let path = scratch_worktree(&dir, "subs", None).await;
        let tree = path.to_str().unwrap();
        assert!(!worktree_disposition(tree, at).await.holds_work(), "not checked out");
        run(tree, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "update", "--init", "--recursive"]).await.unwrap();
        assert!(!worktree_disposition(tree, at).await.holds_work(), "just checked out");

        let commits = |cost: WorktreeDisposition| (cost.submodule_commits, cost.unpushed_commits);
        for (sub, held) in [("lib", 1), ("lib/deep", 2)] {
            let sub = path.join(sub);
            let sub = sub.to_str().unwrap();
            run(sub, &["config", "user.email", "t@example.com"]).await.unwrap();
            run(sub, &["config", "user.name", "Test"]).await.unwrap();
            run(sub, &["commit", "-q", "--allow-empty", "-m", "only here"]).await.unwrap();
            assert_eq!(commits(worktree_disposition(tree, at).await), (held, held));
        }
        let lib = path.join("lib");
        let lib = lib.to_str().unwrap();
        run(lib, &["update-ref", "refs/remotes/origin/pushed", "HEAD"]).await.unwrap();
        assert_eq!(commits(worktree_disposition(tree, at).await), (1, 1), "a pushed one is safe");

        // A tag the clone brought, on no branch, is the remote's. One made here is not.
        let base = git_line(lib, &["rev-parse", "HEAD~"]).await.unwrap();
        let theirs = git_line(lib, &["commit-tree", "HEAD^{tree}", "-p", &base, "-m", "release"]).await.unwrap();
        run(lib, &["tag", "v1", &theirs]).await.unwrap();
        run(lib, &["checkout", "-q", "v1"]).await.unwrap();
        assert_eq!(commits(worktree_disposition(tree, at).await), (1, 1), "a fetched tag");
        run(lib, &["commit", "-q", "--allow-empty", "-m", "tagged here"]).await.unwrap();
        run(lib, &["tag", "mine"]).await.unwrap();
        run(lib, &["checkout", "-q", &base]).await.unwrap();
        assert_eq!(commits(worktree_disposition(tree, at).await), (2, 2), "only a tag made here holds it");
        run(lib, &["tag", "-d", "mine"]).await.unwrap();

        fs::write(path.join("lib/keep.txt"), "stashed\n").await.unwrap();
        run(lib, &["stash", "-q"]).await.unwrap();
        assert_eq!(commits(worktree_disposition(tree, at).await), (2, 2), "its stash is its own");

        fs::write(path.join("lib/.git"), "gitdir: /nowhere\n").await.unwrap();
        assert!(worktree_disposition(tree, at).await.unchecked, "a submodule git cannot read");

        for dir in [&dir, &lib_repo, &inner] {
            fs::remove_dir_all(dir).await.ok();
        }
    }

    /// A tree git cannot read is never a tree holding nothing, not even to a
    /// phone that reads the two counts alone.
    #[tokio::test]
    async fn a_tree_git_cannot_read_is_unchecked() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        for (name, git_file) in [("lost", None), ("astray", Some("gitdir: /nowhere\n"))] {
            let path = scratch_worktree(&dir, name, None).await;
            assert!(!worktree_disposition(path.to_str().unwrap(), at).await.holds_work());
            match git_file {
                Some(text) => fs::write(path.join(".git"), text).await.unwrap(),
                None => fs::remove_file(path.join(".git")).await.unwrap(),
            }
            let cost = worktree_disposition(path.to_str().unwrap(), at).await;
            assert!(cost.exists && cost.unchecked && cost.holds_work(), "{name}: {cost:?}");
            assert_ne!(cost.changed_files, 0, "{name}");
        }

        let path = scratch_worktree(&dir, "gone", None).await;
        run(path.to_str().unwrap(), &["branch", "-qm", "renamed"]).await.unwrap();
        assert!(!worktree_disposition(path.to_str().unwrap(), at).await.unchecked, "a renamed branch is no damage");
        run(path.to_str().unwrap(), &["switch", "-q", "--orphan", "empty"]).await.unwrap();
        assert!(!worktree_disposition(path.to_str().unwrap(), at).await.unchecked, "nor one with no commit yet");

        // Last: git refuses every count in a repo with a damaged branch.
        let path = scratch_worktree(&dir, "damaged", None).await;
        run(path.to_str().unwrap(), &["switch", "-qc", "other"]).await.unwrap();
        fs::write(dir.join(".git/refs/heads/worktree-damaged"), "\0\0\0").await.unwrap();
        assert!(worktree_disposition(path.to_str().unwrap(), at).await.unchecked, "a damaged branch");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// Another machine's answer: one from before `unchecked` could answer 0 for
    /// an `.env`, so its zeros prove nothing.
    #[test]
    fn an_older_servers_zeros_are_not_believed() {
        let read = |raw: &str| serde_json::from_str::<WorktreeDisposition>(raw);
        let older = |exists| read(&format!(r#"{{"exists":{exists},"changedFiles":0,"unpushedCommits":0,"lockedBy":null}}"#)).unwrap();
        assert!(older(true).holds_work());
        assert!(!older(false).holds_work(), "nothing there to lose");
        let now = serde_json::to_string(&WorktreeDisposition { exists: true, ..Default::default() }).unwrap();
        assert!(!read(&now).unwrap().holds_work());
        read(r#"{"exists":true,"changedFiles":0}"#).unwrap_err();
    }

    #[tokio::test]
    async fn a_missing_worktree_reads_as_gone_not_as_clean() {
        let dir = scratch_repo().await;

        let state =
            worktree_disposition(dir.join("nope").to_str().unwrap(), dir.to_str().unwrap()).await;

        assert!(!state.exists, "a missing directory must not read as a tree");

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn will_not_delete_anything_outside_the_worktrees_dir() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        // The project root itself is the one that matters: `worktree_path`
        // built from an empty name would land exactly here.
        remove_worktree(at, at, None)
            .await
            .expect_err("the project root is not removable");

        assert!(dir.join("keep.txt").exists(), "the checkout was deleted");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// A task machine's checkout moves onto the task's branch and keeps its
    /// ignored build output, and a failed start puts it back where it was.
    #[tokio::test]
    async fn branches_a_checkout_in_place_and_back() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let home = head_branch(at).await.unwrap();
        fs::write(dir.join(".gitignore"), "node_modules/\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "ignore"]).await.unwrap();
        fs::create_dir_all(dir.join("node_modules/x")).await.unwrap();
        assert!(is_clean(at).await, "ignored output is no change");
        create_worktree(at, "other-task", "HEAD").await.unwrap();
        assert!(is_clean(at).await, "another task's worktree is no change");
        assert_eq!(dirty_count(at).await, 0, "nor an uncommitted file");
        assert_eq!(dirty_count(dir.join("node_modules").to_str().unwrap()).await, 0);

        branch_in_place(at, "worktree-calm-owl", "HEAD~1").await.unwrap();
        assert_eq!(head_branch(at).await.as_deref(), Some("worktree-calm-owl"));
        assert!(dir.join("node_modules/x").exists(), "the base's install stays");
        assert!(branch_in_place(at, "worktree-calm-owl", "HEAD").await.is_err(), "never resets a branch");

        undo_branch_in_place(at, "worktree-calm-owl", &home).await.unwrap();
        assert_eq!(head_branch(at).await.as_deref(), Some(home.as_str()));
        assert!(git(at, &["rev-parse", "--verify", "-q", "worktree-calm-owl"]).await.is_none());

        fs::write(dir.join("keep.txt"), "edited\n").await.unwrap();
        assert!(!is_clean(at).await);
        assert_eq!(dirty_count(at).await, 1);
        assert_eq!(dirty_count(dir.join("node_modules").to_str().unwrap()).await, 1, "a subfolder counts the whole repo");
        assert!(!is_clean(dir.join("nowhere").to_str().unwrap()).await, "a failed read is not clean");
        fs::remove_dir_all(&dir).await.ok();
    }

    /// What a base's build rewrote goes back, staged or not; its install and
    /// another task's worktree stay.
    #[tokio::test]
    async fn restores_tracked_files_alone() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        fs::write(dir.join(".gitignore"), "node_modules/\n").await.unwrap();
        fs::write(dir.join("Cargo.lock"), "v1\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "lock"]).await.unwrap();
        create_worktree(at, "other-task", "HEAD").await.unwrap();
        fs::write(dir.join(".claude/worktrees/other-task/Cargo.lock"), "theirs\n").await.unwrap();
        fs::create_dir_all(dir.join("node_modules/x")).await.unwrap();
        fs::write(dir.join("Cargo.lock"), "v2\n").await.unwrap();
        fs::write(dir.join("keep.txt"), "staged\n").await.unwrap();
        run(at, &["add", "keep.txt"]).await.unwrap();
        assert!(!is_clean(at).await);

        restore_tracked(at).await.unwrap();
        assert!(is_clean(at).await);
        assert_eq!(fs::read_to_string(dir.join("Cargo.lock")).await.unwrap(), "v1\n");
        assert!(dir.join("node_modules/x").exists(), "the base's install stays");
        let theirs = fs::read_to_string(dir.join(".claude/worktrees/other-task/Cargo.lock")).await.unwrap();
        assert_eq!(theirs, "theirs\n", "another task's tree is untouched");
        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn snapshots_the_tree_without_touching_the_repo() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        // Dirty before the snapshot: this is the state a prompt arrives into,
        // and it must land *inside* the baseline so it drops out of the diff.
        fs::write(dir.join("keep.txt"), "a\nb\nc\nEDITED BY HAND\n")
            .await
            .unwrap();

        let base = snapshot_tree(at).await.expect("a repo snapshots");

        // The user's own index and working tree are untouched — the whole
        // safety claim of running `add` against a copy.
        let staged = git(at, &["diff", "--cached", "--name-only"]).await.unwrap();
        assert!(staged.trim().is_empty(), "the real index was written to");
        let dirty = git(at, &["status", "--porcelain"]).await.unwrap();
        assert!(dirty.contains("keep.txt"), "the edit was committed away");

        let changes = changes_since(at, &base, None).await.unwrap();
        assert!(
            changes.files.is_empty(),
            "pre-existing dirt leaked into the diff: {:?}",
            changes.files
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn reports_only_what_happened_after_the_baseline() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        fs::write(dir.join("keep.txt"), "a\nb\nc\nalready here\n")
            .await
            .unwrap();
        let base = snapshot_tree(at).await.unwrap();

        // Stand-in for a turn: an edit, a delete, and an untracked new file.
        fs::write(dir.join("keep.txt"), "a\nb\nc\nalready here\nfrom the turn\n")
            .await
            .unwrap();
        fs::remove_file(dir.join("gone.txt")).await.unwrap();
        fs::write(dir.join("new.txt"), "brand new\n").await.unwrap();

        let changes = changes_since(at, &base, None).await.unwrap();

        let mut names: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, vec!["gone.txt", "keep.txt", "new.txt"]);
        assert_eq!(changes.added, 2, "one edited line plus one new file's line");
        assert_eq!(changes.removed, 2, "the deleted file's two lines");

        // Only the line this turn added shows, not the one already there.
        let keep = changes.files.iter().find(|f| f.path == "keep.txt").unwrap();
        assert_eq!((keep.added, keep.removed), (1, 0));

        let versions = file_change(at, &base, &changes.head, "keep.txt", None)
            .await
            .unwrap();
        assert_eq!(
            versions.old_text.as_deref(),
            Some("a\nb\nc\nalready here\n"),
            "the old side must be the baseline, not the last commit"
        );
        assert!(versions.new_text.unwrap().contains("from the turn"));
        assert!(versions.unreadable.is_none());

        // A deletion has no new side, and an addition no old one.
        let deleted = file_change(at, &base, &changes.head, "gone.txt", None)
            .await
            .unwrap();
        assert_eq!(deleted.old_text.as_deref(), Some("x\ny\n"));
        assert!(deleted.new_text.is_none());

        let added = file_change(at, &base, &changes.head, "new.txt", None)
            .await
            .unwrap();
        assert!(added.old_text.is_none());
        assert_eq!(added.new_text.as_deref(), Some("brand new\n"));

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn a_frozen_head_excludes_what_lands_after_the_turn() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let base = snapshot_tree(at).await.unwrap();

        // The turn's own work, then the snapshot its `turn_completed` carries.
        fs::write(dir.join("keep.txt"), "a\nb\nc\nthis turn\n")
            .await
            .unwrap();
        let head = snapshot_tree(at).await.unwrap();

        // What arrives later — another session, the user's editor. The whole
        // point of freezing the head is that none of this shows.
        fs::write(dir.join("keep.txt"), "a\nb\nc\nthis turn\nsomeone else\n")
            .await
            .unwrap();
        fs::write(dir.join("other-session.txt"), "not ours\n")
            .await
            .unwrap();

        let changes = changes_since(at, &base, Some(&head)).await.unwrap();
        assert_eq!(changes.head, head, "the frozen id is the one handed back");
        let names: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, vec!["keep.txt"]);
        assert_eq!((changes.added, changes.removed), (1, 0));

        let versions = file_change(at, &base, &head, "keep.txt", None)
            .await
            .unwrap();
        assert_eq!(
            versions.new_text.as_deref(),
            Some("a\nb\nc\nthis turn\n"),
            "contents come from the frozen tree, not the moved-on working tree"
        );

        assert!(
            changes_since(at, &base, Some("--not-a-tree")).await.is_err(),
            "a non-hex head must be rejected before it reaches argv"
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn a_commit_mid_turn_still_reads_as_the_net_change() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let base = snapshot_tree(at).await.unwrap();

        // The agent edits and commits. Content is what the snapshot compares,
        // so the commit is invisible and the change still shows.
        fs::write(dir.join("keep.txt"), "a\nb\nc\nd\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "agent work"]).await.unwrap();

        let changes = changes_since(at, &base, None).await.unwrap();
        assert_eq!(changes.files.len(), 1);
        assert_eq!(changes.files[0].path, "keep.txt");
        assert_eq!(changes.files[0].status, ChangeStatus::Modified);

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn binary_and_oversized_sides_are_withheld_not_mangled() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let base = snapshot_tree(at).await.unwrap();

        fs::write(dir.join("bin.dat"), [0u8, 1, 2, 0xff, 0xfe])
            .await
            .unwrap();
        fs::write(dir.join("big.txt"), "x".repeat((MAX_BLOB + 1) as usize))
            .await
            .unwrap();

        let changes = changes_since(at, &base, None).await.unwrap();
        let bin = changes.files.iter().find(|f| f.path == "bin.dat").unwrap();
        assert!(bin.binary, "git reports `-` counts, which must set the flag");

        let versions = file_change(at, &base, &changes.head, "bin.dat", None)
            .await
            .unwrap();
        assert_eq!(versions.unreadable, Some(Unreadable::Binary));
        assert!(versions.new_text.is_none(), "lossy bytes reached the UI");

        let versions = file_change(at, &base, &changes.head, "big.txt", None)
            .await
            .unwrap();
        assert_eq!(versions.unreadable, Some(Unreadable::TooLarge));
        assert!(versions.new_text.is_none());

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn a_directory_that_is_not_a_repo_has_no_baseline() {
        let dir = std::env::temp_dir().join(format!("dray-plain-{}", Uuid::now_v7()));
        fs::create_dir_all(&dir).await.unwrap();

        // What keeps the panel hidden rather than erroring at the user.
        assert!(snapshot_tree(dir.to_str().unwrap()).await.is_none());

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn gitignored_paths_stay_out_of_the_diff() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        fs::write(dir.join(".gitignore"), "dist/\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "ignore"]).await.unwrap();

        let base = snapshot_tree(at).await.unwrap();

        // A build the agent kicked off is not the turn's work, and burying two
        // real edits under a thousand `dist/` rows makes the panel useless.
        fs::create_dir_all(dir.join("dist")).await.unwrap();
        fs::write(dir.join("dist/bundle.js"), "compiled\n")
            .await
            .unwrap();
        fs::write(dir.join("keep.txt"), "a\nb\nc\nreal edit\n")
            .await
            .unwrap();

        let changes = changes_since(at, &base, None).await.unwrap();
        assert_eq!(
            changes.files.iter().map(|f| &f.path).collect::<Vec<_>>(),
            vec!["keep.txt"],
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    #[test]
    fn parses_a_batch_reply_of_hits_and_misses() {
        // Verbatim shapes from `git cat-file --batch -z`, which is the only
        // place the two forms are distinguished.
        let raw = b"abc123 blob 5\nhello\ndeadbeef:no/such.ts missing\nabc124 blob 0\n\n";

        let sides = parse_batch(raw, 3);

        assert!(matches!(&sides[0], Side::Text(t) if t == "hello"));
        assert!(matches!(sides[1], Side::Missing));
        // An empty file is a hit with a zero-length body, not a miss.
        assert!(matches!(&sides[2], Side::Text(t) if t.is_empty()));
    }

    #[test]
    fn a_truncated_batch_reply_still_answers_every_side() {
        // The alignment guarantee: two sides asked for, two returned, so a
        // short stream cannot slide the new side into the old one's slot and
        // render one file's contents under another's name.
        let sides = parse_batch(b"abc123 blob 99\nshort", 2);

        assert_eq!(sides.len(), 2);
        assert!(matches!(sides[0], Side::Missing));
        assert!(matches!(sides[1], Side::Missing));
        assert_eq!(parse_batch(b"", 2).len(), 2);
    }

    #[test]
    fn batch_content_is_split_on_the_declared_size_not_on_newlines() {
        // A file's own newlines are indistinguishable from the framing one, so
        // only the header's byte count can end the body. Reading to the next
        // LF would truncate every multi-line file at its first line.
        let sides = parse_batch(b"abc123 blob 12\nline1\nline2\n\nabc124 blob 2\nhi\n", 2);

        assert!(matches!(&sides[0], Side::Text(t) if t == "line1\nline2\n"));
        assert!(matches!(&sides[1], Side::Text(t) if t == "hi"));
    }

    #[test]
    fn parses_batch_check_headers() {
        // Verbatim from `git cat-file --batch-check -z`. Bodies never appear
        // here, which is the whole reason this pass exists.
        let raw = b"45b983be36b73c0788dc9cbcb76cbb80fc7bb057 blob 3\nd8a4:no/such.ts missing\n";

        assert_eq!(parse_batch_check(raw, 2), vec![Some(3), None]);
        // Short replies pad, so a slot is never filled by a later side's size.
        assert_eq!(parse_batch_check(b"", 2), vec![None, None]);
    }

    #[tokio::test]
    async fn a_rename_reads_its_old_side_under_the_old_name() {
        // The end-to-end path for `old_path`: the baseline has no file at the
        // new name, so reading both sides under it would report an addition and
        // lose the diff entirely.
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        // Big enough for git to call it a rename. Similarity is measured over
        // bytes against the larger side, so appending one line to a three-line
        // file scores ~40% and is reported as a delete plus an add — a property
        // of the fixture, not of the code under test.
        let before: String = (0..20).map(|i| format!("line {i}\n")).collect();
        fs::write(dir.join("keep.txt"), &before).await.unwrap();
        let base = snapshot_tree(at).await.unwrap();

        fs::rename(dir.join("keep.txt"), dir.join("moved.txt"))
            .await
            .unwrap();
        let after = format!("{before}plus one\n");
        fs::write(dir.join("moved.txt"), &after).await.unwrap();

        let changes = changes_since(at, &base, None).await.unwrap();
        let file = changes
            .files
            .iter()
            .find(|f| f.path == "moved.txt")
            .expect("the new name is what the row is keyed by");
        assert_eq!(file.status, ChangeStatus::Renamed);
        assert_eq!(file.old_path.as_deref(), Some("keep.txt"));

        let versions = file_change(at, &base, &changes.head, &file.path, file.old_path.as_deref())
            .await
            .unwrap();
        // The old side must resolve under `keep.txt`. Read under the new name it
        // would be missing, and the row would draw a whole-file addition.
        assert_eq!(versions.old_text.as_deref(), Some(before.as_str()));
        assert_eq!(versions.new_text.as_deref(), Some(after.as_str()));

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn concurrent_snapshots_of_one_repo_agree() {
        // Reachable in practice: the panel refreshes off the agent's own event
        // stream while the agent is itself running git. Each snapshot writes a
        // private index, so the only shared state is the object database.
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap().to_string();

        let trees = futures_join(&at).await;

        let first = trees[0].as_ref().expect("every snapshot must succeed");
        assert!(
            trees.iter().all(|t| t.as_ref() == Some(first)),
            "same tree, same content, so every id must match: {trees:?}",
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    /// Eight snapshots of one repo at once.
    async fn futures_join(cwd: &str) -> Vec<Option<String>> {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let cwd = cwd.to_string();
                tokio::spawn(async move { snapshot_tree(&cwd).await })
            })
            .collect();

        let mut out = Vec::new();
        for handle in handles {
            out.push(handle.await.unwrap());
        }
        out
    }

    /// The first checkout naming a repo wins, an exact host before a mere
    /// `owner/name`, and one git can't read is passed over.
    #[tokio::test]
    async fn repo_checkouts_takes_the_first_checkout_naming_each_repo() {
        let (one, two, three) = (scratch_repo().await, scratch_repo().await, scratch_repo().await);
        let remotes = [
            (&one, "origin", "git@github.com:me/fork.git"),
            (&one, "upstream", "https://github.com/acme/app.git"),
            (&two, "origin", "https://github.com/acme/app"),
            (&three, "origin", "git@github-work:Acme/Site.git"),
        ];
        for (dir, name, url) in remotes {
            run(dir.to_str().unwrap(), &["remote", "add", name, url]).await.unwrap();
        }
        let at = |dir: &PathBuf| dir.to_str().unwrap().to_string();
        let paths = vec!["/nowhere/at/all".to_string(), at(&one), at(&two), at(&three)];
        let repos = ["github.com/acme/app", "github.com/acme/site", "github.com/me/fork", "github.com/acme/none"];

        let found = repo_checkouts(paths, repos.map(str::to_string).to_vec()).await.unwrap_or_default();
        assert_eq!(found.get("github.com/acme/app"), Some(&at(&one)));
        assert_eq!(found.get("github.com/acme/site"), Some(&at(&three)));
        assert_eq!(found.get("github.com/me/fork"), Some(&at(&one)));
        assert_eq!(found.len(), 3);
        for dir in [one, two, three] {
            fs::remove_dir_all(&dir).await.ok();
        }
    }

    #[tokio::test]
    async fn a_hex_named_file_does_not_break_the_diff() {
        // Without the `--` terminator git reads a bare argument as either a rev
        // or a path, so a working-tree file named like a sha makes the whole
        // command die with "ambiguous argument". Build caches really do name
        // files this way.
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let base = snapshot_tree(at).await.unwrap();

        fs::write(dir.join(&base), "a cache entry named like a sha\n")
            .await
            .unwrap();

        let changes = changes_since(at, &base, None).await.unwrap();
        assert!(changes.files.iter().any(|f| f.path == base));

        fs::remove_dir_all(&dir).await.ok();
    }

    #[test]
    fn tree_ids_must_be_hex() {
        assert!(is_tree_id("e9382e7c6d157d04e8d9f2097acdee3a9e19782e"));
        // A leading dash is the real hazard: git would read it as a flag.
        assert!(!is_tree_id("--output=/tmp/x"));
        assert!(!is_tree_id("HEAD"));
        assert!(!is_tree_id("main"));
        assert!(!is_tree_id(""));
    }

    #[test]
    fn counts_one_change_per_porcelain_line() {
        // Staged, unstaged, and untracked all count — the dialog is asking
        // whether the tree is safe to move, not what kind of dirt it holds.
        let raw = " M src/a.rs\n?? src/b.rs\nA  src/c.rs\n";

        assert_eq!(count_changes(raw), 3);
        assert_eq!(count_changes(""), 0);
        assert_eq!(count_changes("\n"), 0);
    }

    /// One record in the shape [`LOG_FORMAT`] produces.
    fn log_record(sha: &str, parents: &str, subject: &str, body: &str) -> String {
        format!(
            "{sha}\x1f{parents}\x1fTest\x1ft@example.com\x1f2026-08-22T10:00:00+05:45\x1f{subject}\x1f{body}"
        )
    }

    #[test]
    fn parses_a_log_page_into_commits() {
        let raw = format!(
            "{}\0{}\0",
            log_record("aaa1", "bbb2", "second", "why it happened\n"),
            log_record("bbb2", "", "init", ""),
        );

        let commits = parse_log(&raw);

        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].sha, "aaa1");
        assert_eq!(commits[0].parent.as_deref(), Some("bbb2"));
        assert_eq!(commits[0].subject, "second");
        assert_eq!(commits[0].body, "why it happened");
        assert_eq!(commits[0].author, "Test");
        assert_eq!(commits[0].author_email, "t@example.com");
        assert_eq!(commits[0].authored_at, "2026-08-22T10:00:00+05:45");
        // The root commit has no parent to diff against — the caller stands
        // git's empty tree in for it.
        assert_eq!(commits[1].parent, None);
        assert_eq!(commits[1].body, "");
    }

    #[test]
    fn a_merge_reads_only_its_first_parent() {
        let commits = parse_log(&log_record("aaa1", "bbb2 ccc3", "merge", ""));

        assert_eq!(commits[0].parent.as_deref(), Some("bbb2"));
    }

    #[test]
    fn a_message_carrying_the_field_separator_keeps_its_body_whole() {
        // The body is the last field precisely so this cannot shift the others.
        let commits = parse_log(&log_record("aaa1", "bbb2", "subject", "a\x1fb"));

        assert_eq!(commits[0].subject, "subject");
        assert_eq!(commits[0].body, "a\x1fb");
    }

    #[tokio::test]
    async fn a_repo_with_no_commit_yet_diffs_against_the_empty_tree() {
        let dir = std::env::temp_dir().join(format!("dray-unborn-{}", Uuid::now_v7()));
        fs::create_dir_all(&dir).await.unwrap();
        let at = dir.to_str().unwrap();
        run(at, &["init", "-q", "."]).await.unwrap();
        fs::write(dir.join("first.txt"), "hello\n").await.unwrap();

        // A real repository, so it must not read as a plain directory — and its
        // one file has to be listed, which is the whole point of not folding
        // this into `None`.
        let base = head_tree(at).await.expect("an unborn branch still has a repo");
        assert_eq!(base, EMPTY_TREE);

        let changes = changes_since(at, &base, None).await.unwrap();
        assert_eq!(
            changes.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["first.txt"],
        );
        assert_eq!(changes.files[0].status, ChangeStatus::Added);

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn head_tree_names_the_committed_side_and_a_non_repo_has_none() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        let head = head_tree(at).await.expect("a repo with a commit has a tree");

        // Clean tree, so the working-tree snapshot agrees with HEAD — which is
        // what makes an empty uncommitted list empty.
        assert_eq!(snapshot_tree(at).await.as_deref(), Some(head.as_str()));

        let empty = std::env::temp_dir().join(format!("dray-nonrepo-{}", Uuid::now_v7()));
        fs::create_dir_all(&empty).await.unwrap();
        assert_eq!(head_tree(empty.to_str().unwrap()).await, None);

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&empty).await.ok();
    }

    #[tokio::test]
    async fn logs_pages_newest_first() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        fs::write(dir.join("keep.txt"), "a\nb\nc\nd\n").await.unwrap();
        run(at, &["commit", "-aqm", "second"]).await.unwrap();
        fs::write(dir.join("keep.txt"), "a\nb\nc\nd\ne\n").await.unwrap();
        run(at, &["commit", "-aqm", "third"]).await.unwrap();

        let page = log_commits(at, 2, 0).await.unwrap();
        assert_eq!(
            page.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
            ["third", "second"],
        );
        // The page's own commits chain, which is what lets a row diff against
        // its parent without a second read.
        assert_eq!(page[0].parent.as_deref(), Some(page[1].sha.as_str()));

        let next = log_commits(at, 2, 2).await.unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].subject, "init");
        assert_eq!(next[0].parent, None);

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn a_directory_that_is_not_a_repo_has_no_history() {
        let dir = std::env::temp_dir().join(format!("dray-nonrepo-{}", Uuid::now_v7()));
        fs::create_dir_all(&dir).await.unwrap();

        assert!(log_commits(dir.to_str().unwrap(), 50, 0).await.unwrap().is_empty());

        fs::remove_dir_all(&dir).await.ok();
    }

    /// The whole point of the branch list: a session forked from somebody
    /// else's branch reports what it did, not what that branch had already
    /// done. `origin/<default>..HEAD` gets this one wrong — the base's own
    /// commits are not on the default branch either.
    #[tokio::test]
    async fn a_forked_branch_logs_only_its_own_commits() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        run(at, &["checkout", "-q", "-b", "authors-work"]).await.unwrap();
        fs::write(dir.join("feature.txt"), "the work\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "author's commit"]).await.unwrap();
        run(at, &["checkout", "-q", "-"]).await.unwrap();

        let path = create_worktree(at, "reviewer", "authors-work")
            .await
            .expect("a branch that exists is a base");
        fs::write(Path::new(&path).join("review.txt"), "mine\n")
            .await
            .unwrap();
        run(&path, &["add", "-A"]).await.unwrap();
        run(&path, &["commit", "-qm", "reviewer's commit"]).await.unwrap();

        let page = log_branch_commits(&path, 50, 0).await.unwrap();
        assert_eq!(
            page.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
            ["reviewer's commit"],
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    /// The newest entry wins. Reusing a worktree name resets the branch it
    /// left behind, so the reflog holds both bases and only the later one is
    /// where this session actually started.
    #[tokio::test]
    async fn a_reset_branch_forks_from_the_base_it_was_reset_to() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        run(at, &["checkout", "-q", "-b", "base-work"]).await.unwrap();
        fs::write(dir.join("base.txt"), "one\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "base one"]).await.unwrap();

        let path = create_worktree(at, "reviewer", "base-work").await.unwrap();
        // The tree goes and the branch stays, which is what makes the second
        // create a `Reset to` rather than another `Created from`.
        run(at, &["worktree", "remove", "--force", &path]).await.unwrap();

        fs::write(dir.join("base.txt"), "two\n").await.unwrap();
        run(at, &["commit", "-aqm", "base two"]).await.unwrap();

        let path = create_worktree(at, "reviewer", "base-work").await.unwrap();
        fs::write(Path::new(&path).join("mine.txt"), "mine\n")
            .await
            .unwrap();
        run(&path, &["add", "-A"]).await.unwrap();
        run(&path, &["commit", "-qm", "session work"]).await.unwrap();

        let page = log_branch_commits(&path, 50, 0).await.unwrap();
        assert_eq!(
            page.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
            ["session work"],
            "read the base this branch was reset to, not the older one it was created from",
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    /// The `-w` shape, forked from `origin/<default>`, and the reason the log
    /// walks `--first-parent`: a session that merges upstream in mid-flight
    /// pulls commits into HEAD that the fork point predates. Drop the flag and
    /// this one fails.
    #[tokio::test]
    async fn upstream_merged_in_after_the_fork_is_not_this_branch_s_work() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."])
            .await
            .unwrap();

        run(at, &["remote", "add", "origin", bare.to_str().unwrap()])
            .await
            .unwrap();
        // Named rather than pushed by whatever `git init` called the branch, so
        // the remote side reads the same on a machine configured either way.
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/main"])
            .await
            .unwrap();
        run(at, &["remote", "set-head", "origin", "main"]).await.unwrap();
        assert_eq!(default_base(at).await.as_deref(), Some("origin/main"));

        let path = create_worktree(at, "worker", "origin/main")
            .await
            .expect("the default base is a base");
        fs::write(Path::new(&path).join("one.txt"), "1\n").await.unwrap();
        run(&path, &["add", "-A"]).await.unwrap();
        run(&path, &["commit", "-qm", "session work"]).await.unwrap();

        // Upstream moves after the fork, and the session merges it in. The push
        // is what carries it onto `origin/main`, which the worktree shares.
        fs::write(dir.join("keep.txt"), "a\nb\nc\nd\n").await.unwrap();
        run(at, &["commit", "-aqm", "upstream work"]).await.unwrap();
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/main"])
            .await
            .unwrap();
        run(&path, &["merge", "-q", "--no-edit", "origin/main"])
            .await
            .unwrap();

        let subjects = log_branch_commits(&path, 50, 0)
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.subject)
            .collect::<Vec<_>>();

        assert!(subjects.iter().any(|s| s == "session work"), "{subjects:?}");
        assert!(
            !subjects.iter().any(|s| s == "upstream work"),
            "an upstream commit the fork point predates: {subjects:?}"
        );

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&bare).await.ok();
    }

    /// A branch, tag or full ref pushed from another machine and never fetched
    /// here resolves to the commit it names on `origin`, and leaves no ref of
    /// its own behind; one that cannot be fetched is an error.
    #[tokio::test]
    async fn a_ref_pushed_elsewhere_resolves_to_its_commit_on_origin() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."]).await.unwrap();
        run(at, &["remote", "add", "origin", bare.to_str().unwrap()]).await.unwrap();
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/worktree-elsewhere"]).await.unwrap();
        let head = resolve_commit(at, "HEAD").await;

        assert_eq!(Some(pushed_branch(at, "worktree-elsewhere").await.unwrap()), head);
        assert_eq!(Some(pushed_branch(at, "refs/heads/worktree-elsewhere").await.unwrap()), head);
        assert!(pushed_branch(at, "worktree-nowhere").await.is_err());
        run(at, &["tag", "v-elsewhere"]).await.unwrap();
        run(at, &["push", "-q", "origin", "v-elsewhere"]).await.unwrap();
        run(at, &["tag", "-d", "v-elsewhere"]).await.unwrap();
        // A tag only the remote has is no branch, and its commit forks.
        assert!(!is_branch(at, "v-elsewhere").await);
        let fetched = pushed_branch(at, "v-elsewhere").await.unwrap();
        assert_eq!(Some(fetched.clone()), head);
        assert!(!is_branch(at, &fetched).await, "a commit forks");
        assert_eq!(git(at, &["for-each-ref", "refs/dray/"]).await.as_deref(), Some(""), "temp refs are deleted");
        let here = current_branch(at).await.unwrap();
        assert_eq!(pushed_branch(at, &here).await.unwrap(), here);

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&bare).await.ok();
    }

    /// A PR's head is fetched from the remote holding its repo, checked out by
    /// its own name and tracking it; a local branch ahead of it is refused
    /// unless a task of ours left it so, and carried on from then; a second
    /// tree while one holds the branch is detached at its tip.
    #[tokio::test]
    async fn a_tree_on_a_pr_branch_tracks_it_by_name() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let bare = std::env::temp_dir().join(format!("dray-upstream-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."]).await.unwrap();
        // The fork layout: `origin` names some other repo, the PR's is `upstream`.
        run(at, &["remote", "add", "origin", "git@github.com:me/fork.git"]).await.unwrap();
        run(at, &["remote", "add", "upstream", bare.to_str().unwrap()]).await.unwrap();
        run(at, &["push", "-q", "upstream", "HEAD:refs/heads/feature/pr"]).await.unwrap();
        let upstream_key = repo_key(bare.to_str().unwrap());
        assert_eq!(remote_for(at, &upstream_key).await.as_deref(), Some("upstream"));
        assert_eq!(remote_for(at, "github.com/me/fork").await.as_deref(), Some("origin"));
        assert_eq!(remote_for(at, "github-alias/me/fork").await.as_deref(), Some("origin"));
        let head = |repo: &str, ours: bool| PrHead { branch: "feature/pr".into(), repo: repo.into(), ours };
        let err = create_worktree_on_branch(at, "pr-0", &head("github.com/someone/else", false)).await.unwrap_err();
        assert!(err.to_string().contains("no remote"), "{err}");

        let tree = worktrees_dir(&dir).join("pr-1").to_string_lossy().into_owned();
        let made = create_worktree_on_branch(at, "pr-1", &head(&upstream_key, false)).await.unwrap();
        assert_eq!(made, PrTree::OnBranch);
        assert_eq!(current_branch(&tree).await.as_deref(), Some("feature/pr"));
        assert_eq!(
            git_line(&tree, &["rev-parse", "--abbrev-ref", "@{u}"]).await.as_deref(),
            Some("upstream/feature/pr")
        );

        // While pr-1 holds the branch, a second task's tree is detached at it.
        let second = worktrees_dir(&dir).join("pr-1b").to_string_lossy().into_owned();
        let made = create_worktree_on_branch(at, "pr-1b", &head(&upstream_key, false)).await.unwrap();
        assert_eq!(made, PrTree::Detached);
        assert_eq!(current_branch(&second).await, None);
        assert_eq!(git_line(&second, &["rev-parse", "HEAD"]).await, git_line(at, &["rev-parse", "upstream/feature/pr"]).await);
        // A commit made on the detached tree is on no ref, so deleting the tree
        // must warn about it.
        assert_eq!(worktree_disposition(&second, at).await.unpushed_commits, 0);
        fs::write(Path::new(&second).join("detached.txt"), "x\n").await.unwrap();
        run(&second, &["add", "detached.txt"]).await.unwrap();
        run(&second, &["commit", "-qm", "detached"]).await.unwrap();
        assert_eq!(worktree_disposition(&second, at).await.unpushed_commits, 1);
        run(at, &["worktree", "remove", "--force", &second]).await.unwrap();

        // An earlier task's unpushed commit, its tree gone.
        fs::write(Path::new(&tree).join("keep.txt"), "local only\n").await.unwrap();
        run(&tree, &["add", "keep.txt"]).await.unwrap();
        run(&tree, &["commit", "-qm", "local"]).await.unwrap();
        let ahead = git_line(at, &["rev-parse", "feature/pr"]).await;
        run(at, &["worktree", "remove", "--force", &tree]).await.unwrap();

        // Not known to be ours: refused, the commit kept.
        let err = create_worktree_on_branch(at, "pr-2", &head(&upstream_key, false)).await.unwrap_err();
        assert!(err.to_string().contains("has commits") && !err.to_string().contains("push"), "{err}");
        assert_eq!(git_line(at, &["rev-parse", "feature/pr"]).await, ahead);

        // Ours: carried on from, by name, still tracking the PR.
        let resumed = worktrees_dir(&dir).join("pr-3").to_string_lossy().into_owned();
        let made = create_worktree_on_branch(at, "pr-3", &head(&upstream_key, true)).await.unwrap();
        assert_eq!(made, PrTree::OnBranch);
        assert_eq!(git_line(&resumed, &["rev-parse", "HEAD"]).await, ahead);
        assert_eq!(
            git_line(&resumed, &["rev-parse", "--abbrev-ref", "@{u}"]).await.as_deref(),
            Some("upstream/feature/pr")
        );

        run(at, &["worktree", "remove", "--force", &resumed]).await.unwrap();

        // The PR rebased under it: local and remote diverged, so even a branch
        // of ours is refused rather than carried on from stale commits.
        let other = std::env::temp_dir().join(format!("dray-rebase-{}", Uuid::now_v7()));
        run(at, &["worktree", "add", "-q", "--detach", other.to_str().unwrap(), "upstream/feature/pr"]).await.unwrap();
        let o = other.to_str().unwrap();
        fs::write(other.join("rebased.txt"), "y\n").await.unwrap();
        run(o, &["add", "rebased.txt"]).await.unwrap();
        run(o, &["commit", "-qm", "rebased"]).await.unwrap();
        run(o, &["push", "-q", "-f", "upstream", "HEAD:refs/heads/feature/pr"]).await.unwrap();
        run(at, &["worktree", "remove", "--force", o]).await.unwrap();
        let err = create_worktree_on_branch(at, "pr-5", &head(&upstream_key, true)).await.unwrap_err();
        assert!(err.to_string().contains("has commits"), "{err}");

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&bare).await.ok();
    }

    /// What `worktree add` leaves in a tree's `HEAD` for a moment, which the
    /// fetch beside it may land in.
    #[tokio::test]
    async fn a_fetch_goes_through_while_another_tree_is_made() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."]).await.unwrap();
        run(at, &["remote", "add", "origin", bare.to_str().unwrap()]).await.unwrap();
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await.unwrap();
        run(at, &["fetch", "-q", "origin"]).await.unwrap();
        run(at, &["remote", "set-head", "origin", "main"]).await.unwrap();
        let old = resolve_commit(at, "origin/main").await.unwrap();
        run(at, &["commit", "-q", "--allow-empty", "-m", "landed"]).await.unwrap();
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await.unwrap();
        let newer = resolve_commit(at, "HEAD").await.unwrap();
        run(at, &["update-ref", "refs/remotes/origin/main", &old]).await.unwrap();

        create_worktree(at, "making", &old).await.unwrap();
        let head = dir.join(".git/worktrees/making/HEAD");
        let made = fs::read_to_string(&head).await.unwrap();
        fs::write(&head, "0".repeat(40)).await.unwrap();
        let making = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            fs::write(head, made).await.unwrap();
        });
        fetched_default_base(at).await;
        assert_eq!(resolve_commit(at, "origin/main").await, Some(newer));
        making.await.unwrap();

        for gone in [dir, bare] {
            fs::remove_dir_all(&gone).await.ok();
        }
    }

    /// A tree made beside the fetch ends where one made after it would, and its
    /// baseline is what a snapshot of it reads.
    #[tokio::test]
    async fn a_tree_made_beside_the_fetch_starts_at_the_newest_commit() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."]).await.unwrap();
        assert!(Start::at(at).await.is_none(), "nothing to fetch");
        run(at, &["remote", "add", "origin", bare.to_str().unwrap()]).await.unwrap();
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await.unwrap();
        run(at, &["fetch", "-q", "origin"]).await.unwrap();
        run(at, &["remote", "set-head", "origin", "main"]).await.unwrap();

        let still = Start::at(at).await.unwrap();
        let path = create_worktree(at, "still", &still.commit).await.unwrap();
        assert_eq!(still.moved().await, None);
        assert!(fetched_within(at, Duration::from_secs(60)));
        assert_eq!(fresh_tree(&path).await, snapshot_tree(&path).await);

        // A commit with another file lands there, unheard of here.
        let blob = std::env::temp_dir().join(format!("dray-new-{}", Uuid::now_v7()));
        run(at, &["worktree", "add", "-q", "--detach", blob.to_str().unwrap(), "HEAD"]).await.unwrap();
        fs::write(blob.join("landed.txt"), "new\n").await.unwrap();
        run(blob.to_str().unwrap(), &["add", "."]).await.unwrap();
        run(blob.to_str().unwrap(), &["commit", "-qm", "landed"]).await.unwrap();
        let newer = resolve_commit(blob.to_str().unwrap(), "HEAD").await.unwrap();
        run(at, &["push", "-q", "origin", &format!("{newer}:refs/heads/elsewhere")]).await.unwrap();
        run(bare.to_str().unwrap(), &["update-ref", "refs/heads/main", &newer]).await.unwrap();

        let start = Start::at(at).await.unwrap();
        let path = create_worktree(at, "moved", &start.commit).await.unwrap();
        let now = start.moved().await.unwrap();
        assert_eq!(now, newer);
        restart_worktree(&path, "moved", &now).await.unwrap();
        assert_eq!(resolve_commit(&path, "HEAD").await, Some(newer));
        assert_eq!(head_branch(&path).await, Some(worktree_branch("moved")));
        assert!(Path::new(&path).join("landed.txt").exists());
        let baseline = fresh_tree(&path).await;
        assert_eq!(baseline, snapshot_tree(&path).await);

        // Anything already in it is part of the baseline, as a snapshot has it.
        fs::write(Path::new(&path).join("hooked.txt"), "x\n").await.unwrap();
        assert_ne!(fresh_tree(&path).await, baseline);
        assert_eq!(fresh_tree(&path).await, snapshot_tree(&path).await);

        assert!(!hooks_checkout(at).await);
        fs::create_dir_all(dir.join(".git/hooks")).await.unwrap();
        fs::write(dir.join(".git/hooks/post-checkout"), "#!/bin/sh\n").await.unwrap();
        assert!(hooks_checkout(at).await);

        for gone in [dir, bare, blob] {
            fs::remove_dir_all(&gone).await.ok();
        }
    }

    /// A clone whose `origin/main` is behind its remote starts a new task at
    /// the remote's newest commit, and one that cannot reach its remote still
    /// starts, from the ref as last fetched.
    #[tokio::test]
    async fn the_default_base_is_fetched_before_a_tree_starts_from_it() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."]).await.unwrap();
        run(at, &["remote", "add", "origin", bare.to_str().unwrap()]).await.unwrap();
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await.unwrap();
        run(at, &["fetch", "-q", "origin"]).await.unwrap();
        run(at, &["remote", "set-head", "origin", "main"]).await.unwrap();
        let stale = resolve_commit(at, "origin/main").await.unwrap();

        // Pushed from elsewhere: moved onto the remote's main there, so this
        // clone's `origin/main` never hears of it.
        let tree = git_line(at, &["rev-parse", "HEAD^{tree}"]).await.unwrap();
        let newer = git_line(at, &["commit-tree", &tree, "-p", &stale, "-m", "upstream"]).await.unwrap();
        run(at, &["push", "-q", "origin", &format!("{newer}:refs/heads/elsewhere")]).await.unwrap();
        run(bare.to_str().unwrap(), &["update-ref", "refs/heads/main", &newer]).await.unwrap();
        assert_eq!(resolve_commit(at, "origin/main").await.as_deref(), Some(stale.as_str()));

        assert_eq!(fetched_default_base(at).await.as_deref(), Some("origin/main"));
        let path = create_worktree(at, "fresh", "origin/main").await.unwrap();
        assert_eq!(resolve_commit(&path, "HEAD").await, Some(newer.clone()), "started at the remote's newest");

        run(at, &["remote", "set-url", "origin", "/nonexistent/dray-origin"]).await.unwrap();
        assert_eq!(fetched_default_base(at).await.as_deref(), Some("origin/main"), "a failed fetch is no refusal");
        assert_eq!(resolve_commit(at, "origin/main").await, Some(newer));

        fs::remove_dir_all(&bare).await.ok();
        fs::remove_dir_all(&dir).await.ok();
    }

    /// `git push origin HEAD:my-fix` from a tree on its own branch (#1838): the
    /// push is read back off the tracking ref it moved, and only for work the
    /// default branch lacks.
    #[tokio::test]
    async fn a_push_under_another_name_is_read_back() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."]).await.unwrap();
        run(at, &["remote", "add", "origin", bare.to_str().unwrap()]).await.unwrap();
        run(at, &["branch", "-M", "main"]).await.unwrap();
        run(at, &["push", "-q", "-u", "origin", "main"]).await.unwrap();
        run(at, &["remote", "set-head", "origin", "main"]).await.unwrap();
        run(at, &["checkout", "-qb", "worktree-a"]).await.unwrap();
        // A fresh tree shares main's commit with any branch made from it.
        run(at, &["push", "-q", "origin", "HEAD:empty"]).await.unwrap();
        assert_eq!(pushed_head(at, "worktree-a").await, None);

        fs::write(dir.join("keep.txt"), "changed\n").await.unwrap();
        run(at, &["commit", "-qam", "work"]).await.unwrap();
        assert_eq!(pushed_head(at, "worktree-a").await, None, "nothing pushed yet");
        run(at, &["push", "-q", "origin", "HEAD:my-fix"]).await.unwrap();
        assert_eq!(pushed_head(at, "worktree-a").await.as_deref(), Some("my-fix"));
        let tip = resolve_commit(at, "HEAD").await.unwrap();
        assert!(has_commit(at, &tip).await);

        // Two names for one commit is no answer, unless one is the tree's own.
        run(at, &["push", "-q", "origin", "HEAD:other"]).await.unwrap();
        assert_eq!(pushed_head(at, "worktree-a").await, None);
        run(at, &["push", "-q", "origin", "HEAD"]).await.unwrap();
        assert_eq!(pushed_head(at, "worktree-a").await.as_deref(), Some("worktree-a"));

        // Committed on past the push: HEAD names nothing on origin.
        fs::write(dir.join("keep.txt"), "more\n").await.unwrap();
        run(at, &["commit", "-qam", "more"]).await.unwrap();
        assert_eq!(pushed_head(at, "worktree-a").await, None);
        assert!(has_commit(at, &tip).await, "the pushed tip is still behind HEAD");
    }

    /// The branch picker's rules, one branch per case: only on the remote,
    /// only here, behind its remote, ahead of it, checked out elsewhere, and
    /// the default branch, which is no branch to work on by name.
    #[tokio::test]
    async fn a_tree_from_a_picked_branch_follows_where_the_branch_lives() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."]).await.unwrap();
        run(at, &["remote", "add", "origin", bare.to_str().unwrap()]).await.unwrap();
        run(at, &["branch", "-M", "main"]).await.unwrap();
        run(at, &["push", "-q", "-u", "origin", "main"]).await.unwrap();
        run(at, &["remote", "set-head", "origin", "main"]).await.unwrap();
        assert!(is_default_branch(at, "main").await);
        assert!(!is_default_branch(at, "other").await);

        // Remote only: made on the remote, so this checkout has never seen it.
        run(bare.to_str().unwrap(), &["branch", "remote-only", "main"]).await.unwrap();
        assert!(is_branch(at, "remote-only").await, "ls-remote finds a branch never fetched");
        let tree = |name: &str| worktrees_dir(&dir).join(name).to_string_lossy().into_owned();
        let made = create_worktree_from_branch(at, "t-remote", "remote-only").await.unwrap();
        assert_eq!(made, PrTree::OnBranch);
        assert_eq!(current_branch(&tree("t-remote")).await.as_deref(), Some("remote-only"));
        assert_eq!(
            git_line(&tree("t-remote"), &["rev-parse", "--abbrev-ref", "@{u}"]).await.as_deref(),
            Some("origin/remote-only")
        );

        // Local only: used as it is, no upstream given.
        run(at, &["branch", "local-only"]).await.unwrap();
        let at_local = tree("t-local");
        assert_eq!(create_worktree_from_branch(at, "t-local", "local-only").await.unwrap(), PrTree::OnBranch);
        assert_eq!(current_branch(&at_local).await.as_deref(), Some("local-only"));
        assert_eq!(git_line(&at_local, &["rev-parse", "--abbrev-ref", "@{u}"]).await, None);

        // Behind its remote: moved up to it.
        run(at, &["branch", "behind"]).await.unwrap();
        run(at, &["checkout", "-q", "behind"]).await.unwrap();
        fs::write(dir.join("keep.txt"), "remote moved\n").await.unwrap();
        run(at, &["commit", "-qam", "remote moved"]).await.unwrap();
        run(at, &["push", "-q", "-u", "origin", "behind"]).await.unwrap();
        let remote_tip = git_line(at, &["rev-parse", "HEAD"]).await;
        run(at, &["reset", "-q", "--hard", "HEAD~1"]).await.unwrap();
        run(at, &["checkout", "-q", "main"]).await.unwrap();
        let at_behind = tree("t-behind");
        assert_eq!(create_worktree_from_branch(at, "t-behind", "behind").await.unwrap(), PrTree::OnBranch);
        assert_eq!(git_line(&at_behind, &["rev-parse", "HEAD"]).await, remote_tip);
        assert_eq!(current_branch(&at_behind).await.as_deref(), Some("behind"));

        // Ahead of its remote: the local commit is kept, not reset away.
        run(at, &["branch", "ahead"]).await.unwrap();
        run(at, &["push", "-q", "-u", "origin", "ahead"]).await.unwrap();
        run(at, &["checkout", "-q", "ahead"]).await.unwrap();
        fs::write(dir.join("keep.txt"), "unpushed\n").await.unwrap();
        run(at, &["commit", "-qam", "unpushed"]).await.unwrap();
        let local_tip = git_line(at, &["rev-parse", "HEAD"]).await;
        run(at, &["checkout", "-q", "main"]).await.unwrap();
        let at_ahead = tree("t-ahead");
        assert_eq!(create_worktree_from_branch(at, "t-ahead", "ahead").await.unwrap(), PrTree::OnBranch);
        assert_eq!(git_line(&at_ahead, &["rev-parse", "HEAD"]).await, local_tip);
        assert_eq!(current_branch(&at_ahead).await.as_deref(), Some("ahead"));

        // Diverged — each side has a commit the other lacks — keeps the local
        // commits too, where a PR's head would be refused as a stale copy.
        run(at, &["branch", "diverged"]).await.unwrap();
        run(at, &["push", "-q", "-u", "origin", "diverged"]).await.unwrap();
        let elsewhere = tree("t-elsewhere");
        run(at, &["worktree", "add", "-q", "--detach", &elsewhere, "diverged"]).await.unwrap();
        fs::write(Path::new(&elsewhere).join("theirs.txt"), "remote side\n").await.unwrap();
        run(&elsewhere, &["add", "theirs.txt"]).await.unwrap();
        run(&elsewhere, &["commit", "-qm", "remote side"]).await.unwrap();
        run(&elsewhere, &["push", "-q", "origin", "HEAD:refs/heads/diverged"]).await.unwrap();
        run(at, &["worktree", "remove", "--force", &elsewhere]).await.unwrap();
        run(at, &["checkout", "-q", "diverged"]).await.unwrap();
        fs::write(dir.join("keep.txt"), "local side\n").await.unwrap();
        run(at, &["commit", "-qam", "local side"]).await.unwrap();
        let diverged_tip = git_line(at, &["rev-parse", "HEAD"]).await;
        run(at, &["checkout", "-q", "main"]).await.unwrap();
        assert_eq!(create_worktree_from_branch(at, "t-diverged", "diverged").await.unwrap(), PrTree::OnBranch);
        assert_eq!(git_line(&tree("t-diverged"), &["rev-parse", "HEAD"]).await, diverged_tip);
        // t-diverged now holds it: a second tree is detached, at the local tip.
        assert_eq!(create_worktree_from_branch(at, "t-diverged-2", "diverged").await.unwrap(), PrTree::Detached);
        assert_eq!(git_line(&tree("t-diverged-2"), &["rev-parse", "HEAD"]).await, diverged_tip);

        // Checked out elsewhere — the project root here — is detached at its tip.
        run(at, &["checkout", "-q", "-b", "busy"]).await.unwrap();
        let busy_tip = git_line(at, &["rev-parse", "HEAD"]).await;
        let at_busy = tree("t-busy");
        let made = create_worktree_from_branch(at, "t-busy", "busy").await.unwrap();
        assert_eq!(current_branch(&at_busy).await, None);
        assert_eq!(git_line(&at_busy, &["rev-parse", "HEAD"]).await, busy_tip);
        assert_eq!(made, PrTree::Detached);

        // A branch never pushed, held by another tree: detached as well.
        let made = create_worktree_from_branch(at, "t-held-local", "local-only").await.unwrap();
        assert_eq!(made, PrTree::Detached);
        assert_eq!(current_branch(&tree("t-held-local")).await, None);

        // Nowhere at all, and a flag dressed as a branch.
        assert!(!is_branch(at, "no-such-branch").await);
        assert!(create_worktree_from_branch(at, "t-none", "no-such-branch").await.is_err());
        assert!(create_worktree_from_branch(at, "t-flag", "--force").await.is_err());
        assert!(!is_branch(at, "origin/main").await, "a remote-tracking ref is a ref to fork");

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&bare).await.ok();
    }

    /// `origin/<branch>` for a branch pushed from another clone, never
    /// fetched here: fetched, and moved up when it is here but stale.
    #[tokio::test]
    async fn a_remote_branch_never_fetched_is_fetched() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."]).await.unwrap();
        run(at, &["remote", "add", "origin", bare.to_str().unwrap()]).await.unwrap();
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await.unwrap();

        run(bare.to_str().unwrap(), &["branch", "pushed-elsewhere", "main"]).await.unwrap();
        assert!(resolve_commit(at, "origin/pushed-elsewhere").await.is_none());
        assert!(fetch_remote_branch(at, "origin/pushed-elsewhere").await);
        assert!(resolve_commit(at, "origin/pushed-elsewhere").await.is_some());

        let tree = git_line(at, &["rev-parse", "HEAD^{tree}"]).await.unwrap();
        let head = git_line(at, &["rev-parse", "HEAD"]).await.unwrap();
        let newer = git_line(at, &["commit-tree", &tree, "-p", &head, "-m", "newer"]).await.unwrap();
        run(at, &["push", "-q", "origin", &format!("{newer}:refs/heads/pushed-elsewhere")]).await.unwrap();
        run(at, &["update-ref", "refs/remotes/origin/pushed-elsewhere", &head]).await.unwrap();
        assert!(fetch_remote_branch(at, "origin/pushed-elsewhere").await);
        assert_eq!(resolve_commit(at, "origin/pushed-elsewhere").await, Some(newer));

        assert!(!fetch_remote_branch(at, "origin/no-such-branch").await);
        assert!(!fetch_remote_branch(at, "elsewhere/main").await, "no such remote");
        assert!(!fetch_remote_branch(at, "origin/--force").await);
        assert!(!fetch_remote_branch(at, "main").await);

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&bare).await.ok();
    }

    /// A branch never pushed starts with its remote unreachable.
    #[tokio::test]
    async fn a_local_branch_needs_no_remote() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        run(at, &["remote", "add", "origin", "/nonexistent/dray-remote.git"]).await.unwrap();
        run(at, &["branch", "offline"]).await.unwrap();
        let made = create_worktree_from_branch(at, "t-offline", "offline").await.unwrap();
        assert_eq!(made, PrTree::OnBranch);

        fs::remove_dir_all(&dir).await.ok();
    }

    /// Work that has landed is still this branch's work. Excluding
    /// `origin/<default>` as well as the fork point emptied this list the
    /// moment the session's own commits reached that branch and somebody
    /// fetched — the list going blank exactly when the work shipped. Only an
    /// immutable exclusion can be used here, which is why the merge case is
    /// covered by `--first-parent` instead.
    #[tokio::test]
    async fn work_that_has_landed_upstream_is_still_this_branch_s_work() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        let bare = std::env::temp_dir().join(format!("dray-origin-{}", Uuid::now_v7()));
        fs::create_dir_all(&bare).await.unwrap();
        run(bare.to_str().unwrap(), &["init", "-q", "--bare", "."])
            .await
            .unwrap();

        run(at, &["remote", "add", "origin", bare.to_str().unwrap()])
            .await
            .unwrap();
        run(at, &["push", "-q", "origin", "HEAD:refs/heads/main"])
            .await
            .unwrap();
        run(at, &["remote", "set-head", "origin", "main"]).await.unwrap();

        let path = create_worktree(at, "worker", "origin/main").await.unwrap();
        fs::write(Path::new(&path).join("one.txt"), "1\n").await.unwrap();
        run(&path, &["add", "-A"]).await.unwrap();
        run(&path, &["commit", "-qm", "session work"]).await.unwrap();

        // The branch lands on the default branch and the worktree learns about
        // it, which is what makes `origin/main` contain this session's commit.
        run(&path, &["push", "-q", "origin", "HEAD:refs/heads/main"])
            .await
            .unwrap();
        run(&path, &["fetch", "-q", "origin"]).await.unwrap();

        let page = log_branch_commits(&path, 50, 0).await.unwrap();
        assert_eq!(
            page.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
            ["session work"],
            "the list emptied itself once the work landed",
        );

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&bare).await.ok();
    }

    /// No remote, and an initial commit whose reflog says `commit (initial)` —
    /// so nothing on record names a base. Empty rather than the whole of HEAD,
    /// which the history beside it already draws.
    #[tokio::test]
    async fn a_branch_with_no_nameable_base_logs_nothing() {
        let dir = scratch_repo().await;

        let page = log_branch_commits(dir.to_str().unwrap(), 50, 0)
            .await
            .unwrap();
        assert!(page.is_empty(), "logged HEAD whole: {page:?}");

        fs::remove_dir_all(&dir).await.ok();
    }

    /// A folder the user attached that git knows nothing about. Empty like
    /// every other read here, never an error.
    #[tokio::test]
    async fn a_directory_that_is_not_a_repo_has_no_branch_history() {
        let dir = std::env::temp_dir().join(format!("dray-nonrepo-{}", Uuid::now_v7()));
        fs::create_dir_all(&dir).await.unwrap();

        assert!(log_branch_commits(dir.to_str().unwrap(), 50, 0)
            .await
            .unwrap()
            .is_empty());

        fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn the_working_tree_lists_the_newest_edit_first() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let base = head_tree(at).await.unwrap();

        // `gone.txt` sorts first alphabetically, so a list still in git's own
        // order would put it on top whichever was edited last.
        fs::write(dir.join("gone.txt"), "x\ny\nfirst\n").await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        fs::write(dir.join("keep.txt"), "a\nb\nc\nsecond\n").await.unwrap();

        let live = changes_since(at, &base, None).await.unwrap();
        assert_eq!(
            live.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["keep.txt", "gone.txt"],
        );

        // A frozen range describes trees, not the disk, so it keeps git's order
        // however the files have been touched since.
        let frozen = snapshot_tree(at).await.unwrap();
        let then = changes_since(at, &base, Some(&frozen)).await.unwrap();
        assert_eq!(
            then.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["gone.txt", "keep.txt"],
        );

        fs::remove_dir_all(&dir).await.ok();
    }

    /// The composer's action row draws itself off these four facts, and a dirty
    /// count that ignores untracked files would hide the Commit button for the
    /// commonest case of all — an agent that just wrote a new file.
    #[tokio::test]
    async fn work_status_answers_what_is_left_to_do() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();

        let clean = work_status(at).await;
        assert_eq!(clean.dirty, 0);
        assert!(clean.branch.is_some());
        assert_eq!(clean.upstream, None);

        fs::write(dir.join("new.txt"), "fresh\n").await.unwrap();
        assert_eq!(work_status(at).await.dirty, 1);

        fs::remove_dir_all(&dir).await.ok();
    }

    /// The default branch is compared against `branch`, so it has to arrive
    /// without its remote — `origin/main` would never equal `main` and the row
    /// would offer to open a pull request against the branch it is already on.
    #[tokio::test]
    async fn work_status_names_the_default_branch_without_its_remote() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let remote = std::env::temp_dir().join(format!("dray-remote-{}", Uuid::now_v7()));

        fs::create_dir_all(&remote).await.unwrap();
        run(remote.to_str().unwrap(), &["init", "-q", "--bare", "."])
            .await
            .unwrap();
        run(at, &["remote", "add", "origin", remote.to_str().unwrap()])
            .await
            .unwrap();
        run(at, &["push", "-q", "-u", "origin", "HEAD"]).await.unwrap();

        let status = work_status(at).await;
        let default = status.default_branch.expect("a pushed branch resolves one");
        assert!(!default.starts_with("origin/"), "still carries its remote: {default}");
        assert_eq!(Some(default), status.branch);

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&remote).await.ok();
    }

    /// What a pull request would contain, which is not what [`WorkStatus::ahead`]
    /// counts. A branch pushed in full is level with its upstream and still ahead
    /// of the base — the case where the button is most wanted, and the one
    /// reading `ahead` would hide.
    #[tokio::test]
    async fn work_status_counts_commits_against_the_base_not_the_upstream() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let remote = std::env::temp_dir().join(format!("dray-remote-{}", Uuid::now_v7()));

        fs::create_dir_all(&remote).await.unwrap();
        run(remote.to_str().unwrap(), &["init", "-q", "--bare", "."])
            .await
            .unwrap();
        run(at, &["remote", "add", "origin", remote.to_str().unwrap()])
            .await
            .unwrap();
        run(at, &["push", "-q", "-u", "origin", "HEAD"]).await.unwrap();

        // On the base itself, with everything pushed: nothing to propose.
        let on_base = work_status(at).await;
        assert_eq!(on_base.ahead_of_base, Some(0));

        run(at, &["checkout", "-q", "-b", "feature"]).await.unwrap();
        fs::write(dir.join("keep.txt"), "a\nb\nc\nchanged\n").await.unwrap();
        run(at, &["add", "-A"]).await.unwrap();
        run(at, &["commit", "-qm", "work"]).await.unwrap();

        // Committed but unpushed: ahead of both.
        let unpushed = work_status(at).await;
        assert_eq!(unpushed.ahead_of_base, Some(1));

        run(at, &["push", "-q", "-u", "origin", "HEAD"]).await.unwrap();

        // Pushed in full. `ahead` falls back to zero and `ahead_of_base` must
        // not — this is the exact state a branch is in when its PR is opened.
        let pushed = work_status(at).await;
        assert_eq!(pushed.ahead, 0);
        assert_eq!(pushed.ahead_of_base, Some(1));

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&remote).await.ok();
    }

    /// Only the remote comes off. A default branch holding slashes of its own —
    /// `release/current` — cut down to its last segment matches no branch, which
    /// reads as "you are on a feature branch" and offers a pull request against
    /// the branch the work is already on.
    #[tokio::test]
    async fn work_status_keeps_slashes_inside_the_default_branch_name() {
        let dir = scratch_repo().await;
        let at = dir.to_str().unwrap();
        let remote = std::env::temp_dir().join(format!("dray-remote-{}", Uuid::now_v7()));

        fs::create_dir_all(&remote).await.unwrap();
        run(remote.to_str().unwrap(), &["init", "-q", "--bare", "."])
            .await
            .unwrap();
        run(at, &["remote", "add", "origin", remote.to_str().unwrap()])
            .await
            .unwrap();

        run(at, &["checkout", "-q", "-b", "release/current"]).await.unwrap();
        run(at, &["push", "-q", "-u", "origin", "HEAD"]).await.unwrap();
        // `-b` on the ref git would have written for us, so `origin/HEAD`
        // resolves the way a cloned repo's does.
        run(
            at,
            &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/release/current"],
        )
        .await
        .unwrap();

        let status = work_status(at).await;
        assert_eq!(status.default_branch.as_deref(), Some("release/current"));
        // And so the handoff row sees it as the branch it is on, not a feature
        // branch to open a pull request from.
        assert_eq!(status.default_branch, status.branch);

        fs::remove_dir_all(&dir).await.ok();
        fs::remove_dir_all(&remote).await.ok();
    }

    /// Outside a repo every field has to answer "nothing to do" rather than
    /// error — the row hides on `branch` being `None`.
    #[tokio::test]
    async fn work_status_outside_a_repo_offers_nothing() {
        let dir = std::env::temp_dir().join(format!("dray-plain-{}", Uuid::now_v7()));
        fs::create_dir_all(&dir).await.unwrap();

        let status = work_status(dir.to_str().unwrap()).await;
        assert_eq!(status.branch, None);
        assert_eq!(status.dirty, 0);

        fs::remove_dir_all(&dir).await.ok();
    }
}
