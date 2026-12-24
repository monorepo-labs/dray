//! A GitLab project's merge requests, read and acted on through `glab` (#2007).
//!
//! **Answered in GitHub's own shapes.** Every command in [`github`] asks
//! [`project_of`] first and hands a GitLab checkout here, so the panel, the
//! sidebar marks, the merge card, the stall nudges and the settle-on-merge
//! flow read a merge request exactly as they read a pull request and none of
//! them learn a second vocabulary. What GitLab says is folded into GitHub's
//! words on the way out: `opened` is `OPEN`, a `detailedMergeStatus` becomes
//! the `mergeable`/`mergeStateStatus` pair `mergeVerdict` reads, a pipeline's
//! jobs are the checks.
//!
//! `glab`, not the REST API by hand, for `gh`'s reason: it holds the reader's
//! token for every host they signed in to, self-hosted ones included, and
//! [`hosts`] is how a checkout on one of those is recognised at all — a
//! self-hosted GitLab's name is the reader's own, so no fixed list can.
//!
//! Every call is `glab api` with `GITLAB_HOST=<host>`, run from home, never a `glab
//! mr` subcommand: those read the repo off the directory and the host off
//! glab's own default, where a `gitlab:` key has no directory and a checkout
//! may sit on a host that is not the default.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::Deserialize;
use tokio::process::Command;

use crate::binpath;
use crate::github::{
    CheckState, CommentKind, MergeAccess, MergeMethod, PrCheck, PrChecksState, PrComment, PrDetail, PrListing, PrMark,
    PrMarkState, PrReviewer, PrSearchFilter, PullRequest, ReviewerState, SearchedPr,
};

/// Where a `cwd` names a GitLab project by host and path rather than by
/// checkout: `gitlab:gitlab.example.com/group/sub/project`. The `github:`
/// slug's twin, for a merge card whose task's checkout is elsewhere.
pub const KEY_PREFIX: &str = "gitlab:";

/// `glab` isn't installed. Ours, like `github::NO_CLI`, and read back the same
/// way.
pub(crate) const NO_CLI: &str = "GitLab CLI (glab) not found.";

/// Prefix of the sentence a logged-out host answers with, the host after it.
pub(crate) const LOGGED_OUT: &str = "glab is not logged in to ";

/// A write that went out and got nothing whole back, so it may have landed.
pub(crate) const UNANSWERED: &str = "GitLab didn't answer.";

/// One GitLab project: the host it lives on and its full path, nested groups
/// and all.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Project {
    pub host: String,
    pub path: String,
}

impl Project {
    /// The `gitlab:` key that names it.
    /// The host lowercased, as a key read off an MR's URL spells it, so one
    /// project is one key; glab is handed its own spelling at the gate.
    pub fn key(&self) -> String {
        format!("{KEY_PREFIX}{}/{}", self.host.to_lowercase(), self.path)
    }

    /// The path as the REST API's `projects/:id` takes it.
    fn id(&self) -> String {
        encode(&self.path)
    }

    /// A path GitLab answered with, relative to the host, made absolute. Avatars
    /// and job links come back as `/uploads/…` and `/group/p/-/jobs/1`.
    pub(crate) fn absolute(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else {
            format!("{}://{}{path}", scheme(&self.host), self.host)
        }
    }
}

/// Percent-encodes everything but GitLab's own path characters, so
/// `group/sub/project` is one `projects/:id` segment and a branch is one ref.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The project a `gitlab:` key names. A leading `/` is taken too, as
/// `github::slug_of` takes one: a remote server's key arrives as a path.
pub(crate) fn key_of(cwd: &str) -> Option<Project> {
    let cwd = cwd.strip_prefix('/').unwrap_or(cwd);
    let (host, path) = cwd.strip_prefix(KEY_PREFIX)?.split_once('/')?;
    (!host.is_empty() && path.contains(|c| c != '/')).then(|| Project { host: host.to_string(), path: path.trim_matches('/').to_string() })
}

/// The project a merge request's URL names:
/// `https://host/group/sub/project/-/merge_requests/7`.
pub fn project_from_mr_url(url: &str) -> Option<Project> {
    let (_, rest) = url.split_once("://")?;
    let (host, path) = rest.split_once('/')?;
    let (path, tail) = path.split_once("/-/merge_requests/")?;
    let digits = tail.split(['/', '#', '?']).next()?;
    (!host.is_empty() && !path.is_empty() && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| Project { host: host.to_lowercase(), path: path.to_string() })
}

// ── which hosts are GitLab ───────────────────────────────────────────────────

/// What `glab auth status` lists: every host glab has config for, and those it
/// is signed in to.
#[derive(Debug, Clone, Default, PartialEq)]
struct Hosts {
    known: Vec<String>,
    signed_in: Vec<String>,
    /// Hosts glab calls over plain http, a test instance on this machine.
    http: Vec<String>,
    /// Who each signed-in host knows the reader as.
    users: Vec<(String, String)>,
    /// Hosts asked on their own that never answered: unreachable, which is
    /// not the same as logged out.
    silent: Vec<String>,
    /// Whether `glab auth status` answered. A failed read knows no host, and
    /// is never taken as "this remote is not GitLab".
    read: bool,
}

static HOSTS: HostCache = HostCache::new();

/// The last reading of glab's hosts, and a lock so one refresh runs at a time:
/// a refresh is a glab per host for up to 10s, and every caller arriving
/// during it would otherwise start its own batch.
struct HostCache {
    held: Mutex<Option<(Instant, Hosts)>>,
    refresh: tokio::sync::Mutex<()>,
    /// Moved by [`HostCache::forget`]. A refresh started before a Recheck
    /// read the hosts before the sign-in it was pressed after, so its answer
    /// is not kept, and nobody arriving after the Recheck takes it.
    generation: std::sync::atomic::AtomicU64,
    /// When each silent host was last asked again, see [`ask_again`].
    retried: Mutex<Vec<(String, Instant)>>,
}

impl HostCache {
    const fn new() -> Self {
        Self {
            held: Mutex::new(None),
            refresh: tokio::sync::Mutex::const_new(()),
            generation: std::sync::atomic::AtomicU64::new(0),
            retried: Mutex::new(Vec::new()),
        }
    }

    /// Whether `host` may be asked again now, marking it asked if so.
    fn claim_retry(&self, host: &str) -> bool {
        let mut retried = self.retried.lock().unwrap();
        match retried.iter_mut().find(|(h, _)| h == host) {
            Some((_, at)) if at.elapsed() < FAILED_HOSTS_FOR => false,
            Some((_, at)) => {
                *at = Instant::now();
                true
            }
            None => {
                retried.push((host.to_string(), Instant::now()));
                true
            }
        }
    }

    /// Folds a silent host's late answer into the held reading.
    fn settle(&self, host: &str, text: &str) {
        if let Some((_, hosts)) = self.held.lock().unwrap().as_mut() {
            hosts.silent.retain(|h| h != host);
            fold(hosts, host, text);
        }
    }

    fn fresh(&self) -> Option<Hosts> {
        let held = self.held.lock().unwrap();
        let (at, hosts) = held.as_ref()?;
        (at.elapsed() < if hosts.read { HOSTS_FOR } else { FAILED_HOSTS_FOR }).then(|| hosts.clone())
    }

    fn generation(&self) -> u64 {
        self.generation.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[cfg(test)]
    fn set(&self, hosts: Option<Hosts>) {
        *self.held.lock().unwrap() = hosts.map(|hosts| (Instant::now(), hosts));
    }

    /// Drops the reading, and any refresh running now from being kept.
    fn forget(&self) {
        let mut held = self.held.lock().unwrap();
        self.generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *held = None;
        self.retried.lock().unwrap().clear();
    }

    /// The held reading while it stands, else `read`'s, which only one caller
    /// runs: the rest wait on it and take its answer, unless a Recheck came
    /// between, which has them read again.
    async fn get<F, Fut>(&self, read: F) -> Hosts
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Hosts>,
    {
        if let Some(hosts) = self.fresh() {
            return hosts;
        }
        let _one = self.refresh.lock().await;
        // A forget clears what is held, so a reading still here was kept in
        // this caller's generation or a later one.
        if let Some(hosts) = self.fresh() {
            return hosts;
        }
        let started = self.generation();
        let hosts = read().await;
        let mut held = self.held.lock().unwrap();
        if self.generation() == started {
            *held = Some((Instant::now(), hosts.clone()));
        }
        hosts
    }
}

/// How long a reading of `glab auth status` stands. It asks every host's API,
/// a second or more, and a sign-in is what `recheck_gh` is pressed after. A
/// failed read stands a short while only, so a slow network is not ten
/// minutes of every GitLab call refused.
const HOSTS_FOR: Duration = Duration::from_secs(600);
const FAILED_HOSTS_FOR: Duration = Duration::from_secs(30);

/// The hosts glab is set up for, read from `glab auth status` and held a few
/// minutes. Empty where glab is not installed.
async fn hosts() -> Hosts {
    HOSTS.get(read_hosts).await
}

async fn read_hosts() -> Hosts {
    let Some(bin) = binpath::glab().await else { return Hosts::default() };
    let names = config_hosts();
    if names.is_empty() {
        all_hosts(&bin).await
    } else {
        each_host(names, |host| answer(auth_status(&bin, Some(&host))), STATUS_WAIT).await
    }
}

/// How long one host's `glab auth status` may take. A host that does not
/// answer — behind a VPN that is off, say — takes glab 30s to give up on.
const STATUS_WAIT: Duration = Duration::from_secs(10);

/// Each host asked on its own and all at once, so one host that never answers
/// costs its own sign-in alone: `--all` asks them in turn and prints nothing
/// past a dead one until it gives up, which held every other host with it.
/// A host still silent after `wait` is known, not signed in and `silent`,
/// which [`gate`] reports as unreachable and asks again; the read failed only
/// where no host answered at all, the reader likely offline.
async fn each_host<F, Fut>(names: Vec<String>, run: F, wait: Duration) -> Hosts
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    let answers = futures_util::future::join_all(names.iter().map(|host| {
        let asked = run(host.clone());
        async move { tokio::time::timeout(wait, asked).await.ok().flatten() }
    }))
    .await;
    let mut hosts = Hosts { known: names, ..Hosts::default() };
    for (host, text) in hosts.known.clone().iter().zip(answers) {
        match text {
            Some(text) => fold(&mut hosts, host, &text),
            None => hosts.silent.push(host.clone()),
        }
    }
    hosts
}

/// One host's `glab auth status --hostname` answer, added to `hosts`.
fn fold(hosts: &mut Hosts, host: &str, text: &str) {
    hosts.read = true;
    let said = parse_auth_status(text);
    if said.signed_in.iter().any(|h| h.eq_ignore_ascii_case(host)) && !hosts.signed_in.iter().any(|h| h == host) {
        hosts.signed_in.push(host.to_string());
    }
    if !hosts.users.iter().any(|(h, _)| h == host) {
        hosts.users.extend(said.users.into_iter().find(|(h, _)| h.eq_ignore_ascii_case(host)).map(|(_, user)| (host.to_string(), user)));
    }
    if said.http.iter().any(|h| h.eq_ignore_ascii_case(host)) && !hosts.http.iter().any(|h| h == host) {
        hosts.http.push(host.to_string());
    }
}

/// Asks a host the held reading found silent once more, at most every
/// [`FAILED_HOSTS_FOR`]: a VPN switched on is not ten minutes of "could not
/// reach", and only a call to that host waits on it.
async fn ask_again(host: &str) -> Hosts {
    if HOSTS.claim_retry(host) {
        if let Some(bin) = binpath::glab().await {
            if let Ok(Some(text)) = tokio::time::timeout(STATUS_WAIT, answer(auth_status(&bin, Some(host)))).await {
                HOSTS.settle(host, &text);
            }
        }
    }
    hosts().await
}

/// The silent host `host` names, as glab spells it.
fn silent_name(hosts: &Hosts, host: &str) -> Option<String> {
    hosts.silent.iter().find(|h| h.eq_ignore_ascii_case(host)).cloned()
}

/// What a `glab auth status` printed, both streams, or `None` where it could
/// not run. It reports to stderr, and exits non-zero on any failing host.
async fn answer(mut command: Command) -> Option<String> {
    let out = command.output().await.ok()?;
    Some(format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

/// Every host through one `glab auth status --all`, where glab's config file
/// could not be found to name them. A glab from before `--all` listed every
/// host plainly, so it is asked that way.
async fn all_hosts(bin: &std::path::Path) -> Hosts {
    for all in [true, false] {
        let mut command = auth_status(bin, None);
        if all {
            command.arg("--all");
        }
        let Ok(Some(text)) = tokio::time::timeout(STATUS_WAIT, answer(command)).await else { break };
        if lacks_all(&text) {
            continue;
        }
        return Hosts { read: true, ..parse_auth_status(&text) };
    }
    Hosts::default()
}

/// Whether glab refused `--all`, a build from before it. glab 1.116 styles
/// its errors "Unknown flag: --all".
fn lacks_all(said: &str) -> bool {
    said.to_lowercase().contains("unknown flag: --all")
}

/// The hosts glab's config files list, read off disk without asking any of
/// them. Every file found is read and their hosts merged, since which one a
/// given glab reads has moved between releases; a host only a stale file
/// names is asked like any other and answers as not signed in.
fn config_hosts() -> Vec<String> {
    merge_config_hosts(config_files().iter().filter_map(|path| std::fs::read_to_string(path).ok()))
}

fn merge_config_hosts(texts: impl Iterator<Item = String>) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for text in texts {
        for host in parse_config_hosts(&text) {
            if !hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
                hosts.push(host);
            }
        }
    }
    hosts
}

/// Where glab keeps `config.yml`: `GLAB_CONFIG_DIR` alone where set, else the
/// XDG directory, `~/.config` (which glab 1.116 prefers where it exists), the
/// Mac's `~/Library/Application Support`, and Windows' `APPDATA`.
fn config_files() -> Vec<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("GLAB_CONFIG_DIR") {
        return vec![std::path::PathBuf::from(dir).join("config.yml")];
    }
    let mut dirs = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        dirs.push(std::path::PathBuf::from(xdg));
    }
    if let Some(home) = std::env::home_dir() {
        dirs.push(home.join(".config"));
        dirs.push(home.join("Library/Application Support"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(std::path::PathBuf::from(appdata));
    }
    dirs.into_iter().map(|dir| dir.join("glab-cli").join("config.yml")).collect()
}

/// The keys under `hosts:` in glab's `config.yml`, one indent in.
fn parse_config_hosts(text: &str) -> Vec<String> {
    let mut hosts = Vec::new();
    let mut inside = false;
    let mut indent = None;
    for line in text.lines() {
        let bare = line.trim();
        if bare.is_empty() || bare.starts_with('#') {
            continue;
        }
        let depth = line.len() - line.trim_start().len();
        if depth == 0 {
            inside = bare == "hosts:";
            indent = None;
            continue;
        }
        if inside && depth == *indent.get_or_insert(depth) {
            if let Some(key) = bare.strip_suffix(':') {
                // As written: glab matches a host's name case and all.
                let key = key.trim_matches(['"', '\'']).to_string();
                if !key.is_empty() && !hosts.iter().any(|h: &String| h.eq_ignore_ascii_case(&key)) {
                    hosts.push(key);
                }
            }
        }
    }
    hosts
}

/// `glab auth status` for `host`, or for every host glab's context picks
/// where `None`: from home, with no `GITLAB_HOST` inherited, either of which
/// narrows it to one host, and no token from the environment, which glab
/// would otherwise send to every host it asks.
fn auth_status(bin: &std::path::Path, host: Option<&str>) -> Command {
    let mut command = Command::new(bin);
    command.args(["auth", "status"]).stdin(Stdio::null()).kill_on_drop(true);
    if let Some(host) = host {
        command.args(["--hostname", host]);
    }
    for var in ["GITLAB_HOST", "GL_HOST", "GITLAB_URI"] {
        command.env_remove(var);
    }
    if let Some(home) = std::env::home_dir() {
        command.current_dir(home);
    }
    quiet(&mut command);
    command
}

/// Reads `glab auth status`: each host on a line of its own at the margin, its
/// findings indented under it, "Logged in to <host> as …" where it is signed
/// in. Captured live from glab 1.116.
fn parse_auth_status(text: &str) -> Hosts {
    let mut hosts = Hosts::default();
    let mut current: Option<String> = None;
    for line in text.lines() {
        let bare = line.trim();
        if bare.is_empty() {
            continue;
        }
        if !line.starts_with([' ', '\t']) {
            // A host has a dot, or a port where it has none: `localhost:8929`.
            current = (bare.contains(['.', ':']) && !bare.contains(char::is_whitespace)).then(|| bare.to_string());
            if let Some(host) = &current {
                if !hosts.known.contains(host) {
                    hosts.known.push(host.clone());
                }
            }
            continue;
        }
        // A finding counts only where it names its header's host.
        if let Some(host) = &current {
            let (lower, name) = (bare.to_lowercase(), host.to_lowercase());
            if lower.contains(&format!("logged in to {name} ")) && !hosts.signed_in.contains(host) {
                hosts.signed_in.push(host.clone());
                // "✓ Logged in to gitlab.com as someone (/path/config.yml)"
                if let Some(user) = bare.split_once(" as ").and_then(|(_, rest)| rest.split_whitespace().next()) {
                    hosts.users.push((host.clone(), user.to_string()));
                }
            }
            if lower.contains(&format!("api calls for {name} are made over http protocol")) && !hosts.http.contains(host) {
                hosts.http.push(host.clone());
            }
        }
    }
    hosts
}

/// `http` for a host glab calls over plain http, else `https`, off the last
/// reading of `glab auth status`; a link GitLab answers host-relative takes it.
fn scheme(host: &str) -> &'static str {
    let http = HOSTS.held.lock().unwrap().as_ref().is_some_and(|(_, hosts)| hosts.http.iter().any(|h| h.eq_ignore_ascii_case(host)));
    if http { "http" } else { "https" }
}

/// Whether a remote's key names `project`. A key carries no port, since git's
/// `repo_key` drops it, where glab names a host by it: `localhost:8929`.
pub(crate) fn names_project(key: &str, project: &Project) -> bool {
    key.split_once('/').is_some_and(|(host, path)| {
        same_host(host, &project.host) && path.eq_ignore_ascii_case(&project.path)
    })
}

/// A remote key's host against glab's, the port aside.
fn same_host(key_host: &str, glab_host: &str) -> bool {
    key_host.eq_ignore_ascii_case(crate::git::without_port(glab_host))
}

/// glab's own name for a remote key's host, which carries the port the key
/// dropped. Signed-in hosts first, so a remote on `git.corp:8443` is not read
/// as the logged-out `git.corp` beside it: the exact name, else the one host
/// of that name. Then the same among every known host. Two ports on one name
/// with nothing to choose between them is `None`.
fn glab_name(key_host: &str, hosts: &Hosts) -> Option<String> {
    let pick = |list: &[String]| {
        if let Some(exact) = list.iter().find(|h| h.eq_ignore_ascii_case(key_host)) {
            return Some(exact.clone());
        }
        match list.iter().filter(|h| same_host(key_host, h)).collect::<Vec<_>>()[..] {
            [one] => Some(one.clone()),
            _ => None,
        }
    };
    pick(&hosts.signed_in).or_else(|| pick(&hosts.known))
}

/// The hosts glab is signed in to, for a GitLab issue named without one, and
/// the ones that did not answer, last: [`gate`] asks those again and says
/// they could not be reached, where leaving them out read as logged out.
pub(crate) async fn signed_in_hosts() -> Vec<String> {
    let hosts = hosts().await;
    hosts.signed_in.into_iter().chain(hosts.silent).collect()
}

/// Who the reader is on GitLab and where, or `None` where glab is signed in
/// to nothing. `Err` while glab's sign-ins are still being read: they take up
/// to ten seconds where a host is unreachable, and Linear's and GitHub's
/// connections are read beside them.
pub(crate) async fn account() -> Result<Option<(String, String)>, ()> {
    let read = tokio::time::timeout(ACCOUNT_WAIT, tokio::spawn(hosts())).await.ok().and_then(Result::ok);
    let hosts = match read {
        Some(hosts) => hosts,
        None => HOSTS.held.lock().unwrap().as_ref().map(|(_, held)| held.clone()).ok_or(())?,
    };
    if hosts.signed_in.is_empty() {
        return Ok(None);
    }
    let user = hosts.users.first().map(|(_, user)| user.clone()).unwrap_or_default();
    Ok(Some((user, hosts.signed_in.join(", "))))
}

const ACCOUNT_WAIT: Duration = Duration::from_secs(2);

/// Whether glab may be pointed at `host`: only one it is signed in to.
///
/// A host's name comes from a remote or a prompt's tag, so anyone can write
/// one, and glab sends `GITLAB_TOKEN` to whatever `GITLAB_HOST` names, signed
/// in there or not. Measured against a local listener. So a host glab holds
/// no sign-in for is answered as logged out without glab ever reaching it.
///
/// Answers glab's own spelling of the host, which glab matches case and all,
/// where a URL or remote may spell it otherwise.
fn trusted<'a>(host: &str, signed_in: &'a [String]) -> Option<&'a str> {
    signed_in.iter().find(|h| h.eq_ignore_ascii_case(host)).map(String::as_str)
}

/// The environment every glab run gets: never a prompt, never an update
/// check, and no token from the environment. Not `NO_PROMPT`, which glab
/// 1.116 answers with a deprecation line on every call. An inherited
/// `GITLAB_TOKEN` overrides the stored login on every host, so the gate,
/// reading the login, let a call through that the env token then had
/// refused as logged out; Dray goes by `glab auth login` alone.
fn quiet(command: &mut Command) {
    command.env("GLAB_NO_PROMPT", "1").env("GLAB_CHECK_UPDATE", "false");
    for var in ["GITLAB_TOKEN", "GITLAB_ACCESS_TOKEN", "OAUTH_TOKEN"] {
        command.env_remove(var);
    }
}

/// Forgets the hosts and every checkout's forge, for `recheck_gh`: a reader
/// pressing it has usually just installed glab or signed in.
pub fn forget() {
    forget_glab_then(binpath::forget_glab, &HOSTS);
    crate::issues::gitlab::forget_projects();
    FORGES.lock().unwrap().clear();
    NO_MERGE_CHECKS.lock().unwrap().clear();
}

/// glab's path first, then the hosts: a refresh starting between the two
/// otherwise finds the old miss and holds "no glab" for another 30s.
fn forget_glab_then(forget_glab: impl FnOnce(), hosts: &HostCache) {
    forget_glab();
    hosts.forget();
}

/// Whether `host` is GitLab by its name alone: gitlab.com, or a host named
/// `gitlab.` like most self-hosted ones. Anything else needs glab to say so.
fn named_gitlab(host: &str) -> bool {
    host == "gitlab.com" || host.starts_with("gitlab.")
}

/// Each checkout's answer from [`project_of`]: a remote does not move while
/// the app runs, `repo_slug`'s own bargain. A miss on a host glab might yet
/// be signed in to is the exception, held only as long as [`keep`] says.
static FORGES: LazyLock<Mutex<HashMap<String, Forge>>> = LazyLock::new(Default::default);

#[derive(Debug, Clone)]
struct Forge {
    project: Option<Project>,
    until: Option<Instant>,
}

impl Forge {
    fn current(&self) -> bool {
        self.until.is_none_or(|until| Instant::now() < until)
    }
}

/// Whether [`project_of`]'s answer is kept, and how long: `Some(None)` for the
/// process, `Some(Some(_))` for a while, `None` not at all.
fn keep(found: bool, hosts_read: bool, have_glab: bool) -> Option<Option<Duration>> {
    match (found, hosts_read, have_glab) {
        // Without glab the remote's name is all there is. Its miss is held by
        // `binpath` until a recheck, which clears this map too, so every poll
        // need not run `git remote` again to learn the same thing.
        (_, _, false) => Some(None),
        (true, true, true) => Some(None),
        // A host glab is not signed in to yet: `glab auth login` makes it
        // GitLab, so the miss stands only as long as the host list it was
        // judged against.
        (false, true, true) => Some(Some(HOSTS_FOR)),
        // A failed read knows no host and no port.
        (_, false, true) => None,
    }
}

/// The GitLab project `cwd` names — a `gitlab:` key, or a checkout whose
/// remote is on a GitLab host — or `None`, which is GitHub as it always was.
///
/// **A github.com remote settles it for GitHub**, whatever else the checkout
/// has, so a GitHub repo mirrored to GitLab is read exactly as before. Hosts
/// are recognised by name first and through `glab auth status` only where the
/// name says nothing, so a GitHub checkout never spawns glab.
pub(crate) async fn project_of(cwd: &str) -> Option<Project> {
    if let Some(project) = key_of(cwd) {
        return Some(project);
    }
    if crate::github::slug_of(cwd).is_some() {
        return None;
    }
    if let Some(known) = FORGES.lock().unwrap().get(cwd).filter(|f| f.current()) {
        return known.project.clone();
    }
    let keys = crate::git::remote_keys(cwd).await;
    if keys.is_empty() {
        // No remote yet, or git could not be read: asked again next time,
        // since one may be added while the app runs.
        return None;
    }
    if keys.iter().any(|k| crate::git::on_github(k)) {
        FORGES.lock().unwrap().insert(cwd.to_string(), Forge { project: None, until: None });
        return None;
    }
    // Read even for a `gitlab.*` host, whose name settles the forge but not
    // its port: glab names `gitlab.corp:8443` with it, and the key has none.
    let hosts = hosts().await;
    let found = pick_project(&keys, &hosts);
    let have_glab = binpath::glab().await.is_some();
    if let Some(for_) = keep(found.is_some(), hosts.read, have_glab) {
        let until = for_.map(|d| Instant::now() + d);
        FORGES.lock().unwrap().insert(cwd.to_string(), Forge { project: found.clone(), until });
    }
    found
}

/// The first remote key on a GitLab host, origin first, where no remote is on
/// github.com. A host is GitLab where glab knows it or its name says so.
fn pick_project(keys: &[String], hosts: &Hosts) -> Option<Project> {
    if keys.iter().any(|k| crate::git::on_github(k)) {
        return None;
    }
    keys.iter().find_map(|key| {
        let (host, path) = key.split_once('/')?;
        if !path.contains('/') {
            return None;
        }
        // glab's own name wins: it is the one `GITLAB_HOST` takes.
        let host = glab_name(host, hosts).or_else(|| named_gitlab(host).then(|| host.to_string()))?;
        Some(Project { host, path: path.to_string() })
    })
}

// ── running it ───────────────────────────────────────────────────────────────

/// `glab api …` against `host`, from home. `Err` is the sentence to show:
/// [`NO_CLI`] with no glab, [`LOGGED_OUT`] and the host on a 401, glab's own
/// line otherwise.
///
/// Refused as logged out, glab never run, for a host it is not signed in to —
/// see [`trusted`].
pub(crate) async fn api(host: &str, args: &[&str]) -> Result<String, String> {
    api_with(host, args, None).await
}

/// [`api`] posting `body` as JSON to `route`, once. [`UNANSWERED`] where
/// nobody knows whether it landed.
pub(crate) async fn post(host: &str, route: &str, body: &serde_json::Value) -> Result<String, String> {
    let args = ["-X", "POST", "-H", "Content-Type: application/json", route, "--input", "-"];
    api_with(host, &args, Some(&body.to_string())).await
}

async fn api_with(host: &str, args: &[&str], input: Option<&str>) -> Result<String, String> {
    let bin = binpath::glab().await.ok_or(NO_CLI)?;
    let name = gate(host).await?;
    let home = std::env::home_dir().ok_or("no home directory")?;
    let mut command = api_command(&bin, &name, args, &home);
    let out = crate::github::run_with(&mut command, input).await.map_err(|e| format!("could not run glab: {e}"))?;
    if !out.status.success() {
        let said = crate::git::stderr_or(&out, || "glab exited with an error".to_string());
        // Before `classify`, which keeps one line of an error glab wraps.
        if input.is_some() && crate::github::unanswered(&said) {
            return Err(UNANSWERED.into());
        }
        return Err(classify(host, said));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The `glab api` run [`api`] makes, against glab's own `name` for the host.
fn api_command(bin: &std::path::Path, name: &str, args: &[&str], home: &std::path::Path) -> Command {
    let mut command = Command::new(bin);
    // The host rides `GITLAB_HOST`, never `--hostname`, which glab 1.116
    // refuses for a host with a port ("invalid hostname"): `localhost:8929`.
    command.args(["api"]).args(args).env("GITLAB_HOST", name).current_dir(home).stdin(Stdio::null()).kill_on_drop(true);
    // glab prompts where it cannot decide, and a prompt on a pipe nobody
    // reads is a call that never returns.
    quiet(&mut command);
    command
}

/// glab's stderr, with a logged-out host told apart. Matched on what glab
/// prints, captured live: "glab: 401 Unauthorized (HTTP 401)", and "has not
/// been authenticated" for a host with no token at all.
fn classify(host: &str, said: String) -> String {
    let lower = said.to_lowercase();
    if lower.contains("http 401") || lower.contains("401 unauthorized") || lower.contains("not been authenticated") || lower.contains("no token") {
        format!("{LOGGED_OUT}{host}")
    } else {
        // glab writes "glab: " ahead of the API's own words.
        said.lines().map(str::trim).rfind(|l| !l.is_empty() && *l != "ERROR").unwrap_or("glab exited with an error").trim_start_matches("glab: ").to_string()
    }
}

/// Refuses a host glab is not signed in to (see [`trusted`]) as logged out,
/// and says so plainly where glab's sign-ins could not be read at all, rather
/// than telling a reader who is offline to log in. A host that alone stayed
/// silent is asked again first, and reported unreachable if it still is.
async fn gate(host: &str) -> Result<String, String> {
    let mut hosts = hosts().await;
    if let Some(name) = silent_name(&hosts, host) {
        hosts = ask_again(&name).await;
    }
    match trusted(host, &hosts.signed_in) {
        Some(name) => Ok(name.to_string()),
        None if !hosts.read => Err("Could not reach GitLab: `glab auth status` did not answer.".into()),
        None if silent_name(&hosts, host).is_some() => {
            Err(format!("Could not reach GitLab at {host}: `glab auth status` did not answer."))
        }
        None => Err(format!("{LOGGED_OUT}{host}")),
    }
}

/// `glab repo clone` of `project` into `dir`, on glab's own protocol and
/// login; refused for a host glab is not signed in to, as [`api`] refuses.
pub(crate) async fn clone_command(project: &Project, dir: &std::path::Path) -> Result<Command, String> {
    let bin = binpath::glab().await.ok_or(NO_CLI)?;
    let name = gate(&project.host).await?;
    Ok(clone_run(&bin, &name, project, dir))
}

fn clone_run(bin: &std::path::Path, name: &str, project: &Project, dir: &std::path::Path) -> Command {
    let mut command = Command::new(bin);
    command.args(clone_args(project, dir)).env("GITLAB_HOST", name);
    quiet(&mut command);
    command
}

/// The project by its path, the host riding `GITLAB_HOST`: given a URL, glab
/// 1.116 still asks its default host who the reader is first, a 401 for a
/// reader signed in only to a self-hosted one, then has git clone the https
/// URL whatever protocol glab is set to, which an SSH-only private repo refuses.
fn clone_args(project: &Project, dir: &std::path::Path) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = ["repo", "clone", &project.path].iter().map(Into::into).collect();
    args.push(dir.into());
    args.extend(["--", "--progress"].map(Into::into));
    args
}

/// GraphQL against `host`, with `vars` as `-f name=value` pairs. GitLab answers
/// a bad query with `errors` and glab exits non-zero on it, but a partial
/// answer can carry both, so `errors` is read before `data` all the same.
async fn graphql<T: DeserializeOwned>(host: &str, query: &str, vars: &[(&str, &str)]) -> Result<T, String> {
    let args = graphql_args(query, vars);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    read_graphql(&api(host, &args).await?)
}

fn graphql_args(query: &str, vars: &[(&str, &str)]) -> Vec<String> {
    let mut args = vec!["graphql".to_string(), "-f".to_string(), format!("query={query}")];
    for (name, value) in vars {
        args.extend(["-f".to_string(), format!("{name}={value}")]);
    }
    args
}

fn read_graphql<T: DeserializeOwned>(out: &str) -> Result<T, String> {
    #[derive(Deserialize)]
    struct Answer<T> {
        data: Option<T>,
        #[serde(default)]
        errors: Vec<Message>,
    }
    #[derive(Deserialize)]
    struct Message {
        message: String,
    }
    let answer: Answer<T> = serde_json::from_str(out).map_err(|e| format!("could not read GitLab's answer: {e}"))?;
    if let Some(first) = answer.errors.first() {
        return Err(first.message.clone());
    }
    answer.data.ok_or_else(|| "GitLab answered with nothing".to_string())
}

// ── the wire ─────────────────────────────────────────────────────────────────

/// Every merge request opened from `$branch`: open ones, and the two newest of
/// each settled state, as `github::QUERY`'s two connections are. Notes are
/// asked with `ONLY_COMMENTS`, since system notes ("added 3 commits") are most
/// of a busy MR's discussions and would push every real comment out of the page.
/// GitLab refuses a query above 250 complexity; notes at 100 measured 253.
/// `retried:false` because a pipeline lists every attempt of a retried job,
/// so a green pipeline whose flaky job passed on its second try drew a red
/// check for the first.
const QUERY: &str = r#"
query($path:ID!,$branch:String!){
 project(fullPath:$path){
  open: mergeRequests(sourceBranches:[$branch],state:opened,first:5,sort:CREATED_DESC){nodes{...mr}}
  merged: mergeRequests(sourceBranches:[$branch],state:merged,first:2,sort:CREATED_DESC){nodes{...mr}}
  closed: mergeRequests(sourceBranches:[$branch],state:closed,first:2,sort:CREATED_DESC){nodes{...mr}}
 }}
fragment mr on MergeRequest{
 iid title webUrl state draft targetBranch sourceBranch sourceBranchExists projectId sourceProjectId
 conflicts detailedMergeStatus $CHECKS approved updatedAt squashOnMerge
 diffStatsSummary{additions deletions fileCount}
 author{username avatarUrl}
 reviewers{nodes{mergeRequestInteraction{reviewState}}}
 headPipeline{status jobs(first:50,retried:false){nodes{name status webPath stage{name}}}}
 notes(filter:ONLY_COMMENTS,first:50){nodes{id body createdAt url author{username avatarUrl} position{filePath newLine oldLine} discussion{id resolved}}}
}
"#;

/// Every merge request a sidebar row can be marked with, `github::QUERY_MARKS`'s
/// two halves. `currentUser` rides along for the listing's "mine".
const QUERY_MARKS: &str = r#"
query($path:ID!){
 currentUser{username}
 project(fullPath:$path){
  open: mergeRequests(state:opened,first:100,sort:UPDATED_DESC){nodes{
   iid webUrl sourceBranch diffHeadSha draft detailedMergeStatus $CHECKS conflicts approved squashOnMerge author{username}
   reviewers{nodes{username mergeRequestInteraction{reviewState}}} headPipeline{status jobs(retried:false){count}} $LISTING
  }}
  merged: mergeRequests(state:merged,first:100,sort:UPDATED_DESC){nodes{iid webUrl sourceBranch draft}}
 }}
"#;

/// What the pull requests page draws on a row, spliced in only while it lists
/// the project — the same bargain as `github::LISTING`.
const LISTING: &str =
    "title updatedAt projectId sourceProjectId userNotesCount author{username avatarUrl} diffStatsSummary{additions deletions}";

/// One merge request's description, labels and reviewers, for the pull
/// requests page's pane.
const QUERY_DETAIL: &str = r#"
query($path:ID!,$iid:String!){
 project(fullPath:$path){mergeRequest(iid:$iid){
  description createdAt author{username avatarUrl}
  labels(first:20){nodes{title color}}
  reviewers(first:20){nodes{username avatarUrl mergeRequestInteraction{reviewState approved}}}
  approvedBy(first:20){nodes{username avatarUrl}}
 }}}
"#;

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Option<Vec<T>>,
    #[serde(default)]
    count: Option<u32>,
}

fn take<T>(nodes: Option<Nodes<T>>) -> Vec<T> {
    nodes.and_then(|n| n.nodes).unwrap_or_default()
}

#[derive(Deserialize)]
struct ProjectData<P> {
    project: Option<P>,
    #[serde(default, rename = "currentUser")]
    current_user: Option<RawUser>,
}

#[derive(Deserialize)]
struct PanelProject {
    open: Option<Nodes<RawMr>>,
    merged: Option<Nodes<RawMr>>,
    closed: Option<Nodes<RawMr>>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct RawUser {
    #[serde(default)]
    username: String,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawStats {
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
    #[serde(default)]
    file_count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReviewer {
    #[serde(default)]
    username: String,
    avatar_url: Option<String>,
    merge_request_interaction: Option<RawInteraction>,
}

/// One of the checks GitLab runs before a merge; `detailedMergeStatus` is
/// only the highest-ranked one failing.
#[derive(Deserialize)]
struct RawMergeCheck {
    #[serde(default)]
    identifier: String,
    #[serde(default)]
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawInteraction {
    review_state: Option<String>,
    #[serde(default)]
    approved: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPipeline {
    status: Option<String>,
    jobs: Option<Nodes<RawJob>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawJob {
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: String,
    web_path: Option<String>,
    stage: Option<RawStage>,
}

#[derive(Deserialize)]
struct RawStage {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawNote {
    #[serde(default)]
    id: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    url: String,
    author: Option<RawUser>,
    position: Option<RawPosition>,
    discussion: Option<RawDiscussion>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPosition {
    file_path: Option<String>,
    new_line: Option<u32>,
    old_line: Option<u32>,
}

#[derive(Deserialize)]
struct RawDiscussion {
    #[serde(default)]
    id: String,
    #[serde(default)]
    resolved: bool,
}

/// The fields every read asks for, optional where a query leaves one out.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMr {
    iid: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    web_url: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    target_branch: String,
    #[serde(default)]
    source_branch: String,
    source_branch_exists: Option<bool>,
    project_id: Option<u64>,
    source_project_id: Option<u64>,
    #[serde(default)]
    conflicts: bool,
    detailed_merge_status: Option<String>,
    mergeability_checks: Option<Vec<RawMergeCheck>>,
    #[serde(default)]
    approved: bool,
    #[serde(default)]
    updated_at: String,
    diff_head_sha: Option<String>,
    diff_stats_summary: Option<RawStats>,
    author: Option<RawUser>,
    reviewers: Option<Nodes<RawReviewer>>,
    head_pipeline: Option<RawPipeline>,
    notes: Option<Nodes<RawNote>>,
    user_notes_count: Option<u32>,
    /// Whether it squashes when merged, the project's always or never
    /// included: what its merge menu starts on.
    squash_on_merge: Option<bool>,
}

impl RawMr {
    fn number(&self) -> u64 {
        self.iid.parse().unwrap_or(0)
    }

    /// Unknown reads as a fork, `PullRequest::is_cross_repository`'s rule.
    fn cross(&self) -> bool {
        match (self.project_id, self.source_project_id) {
            (Some(a), Some(b)) => a != b,
            _ => true,
        }
    }

    /// GitLab's verdict on whether it can land, in GitHub's two fields — see
    /// [`merge_fields`].
    fn merge_fields(&self) -> (String, String) {
        merge_fields(self.detailed_merge_status.as_deref(), self.conflicts, self.pipeline_failed())
    }

    fn pipeline_failed(&self) -> bool {
        pipeline_stopped(self.head_pipeline.as_ref().and_then(|p| p.status.as_deref()))
    }

    /// Whether approval rules still want an approval. Read off the merge
    /// checks, not `approvalsLeft`, a paid tier's field that fails the whole
    /// query on GitLab CE; and off every check, since the merge status names
    /// only the highest-ranked failure, so a running pipeline hid it.
    fn approvals_owed(&self) -> bool {
        self.detailed_merge_status.as_deref() == Some("NOT_APPROVED")
            || self.mergeability_checks.iter().flatten().any(|c| c.identifier == "NOT_APPROVED" && c.status == "FAILED")
    }

    /// GitHub's `reviewDecision`: changes asked by any reviewer, else approvals
    /// still owed, else approved; `None` where the project asks for none.
    fn review_decision(&self) -> Option<String> {
        let reviewers = self.reviewers.as_ref().and_then(|r| r.nodes.as_ref());
        let changes = reviewers.is_some_and(|r| {
            r.iter().any(|r| {
                r.merge_request_interaction.as_ref().and_then(|i| i.review_state.as_deref()) == Some("REQUESTED_CHANGES")
            })
        });
        if changes {
            Some("CHANGES_REQUESTED".into())
        } else if self.approvals_owed() {
            Some("REVIEW_REQUIRED".into())
        } else if self.approved {
            Some("APPROVED".into())
        } else {
            None
        }
    }
}

/// GitHub's word for an MR's state.
fn pr_state(state: &str) -> String {
    match state {
        "opened" => "OPEN",
        "merged" => "MERGED",
        _ => "CLOSED",
    }
    .to_string()
}

/// `detailedMergeStatus` read into GitHub's `mergeable` and
/// `mergeStateStatus`, the pair `mergeVerdict` turns on.
///
/// Checking and unchecked are `UNKNOWN`, as GitHub's lazy recompute is. A
/// word this build does not know is `BLOCKED`, not `UNKNOWN`: unknown draws
/// "Checking mergeability…" forever, where blocked says only that it cannot
/// land, which is true of every status but `MERGEABLE`. A failed pipeline on
/// an otherwise mergeable MR is `UNSTABLE`, GitHub's word for merging past red.
fn merge_fields(status: Option<&str>, conflicts: bool, pipeline_failed: bool) -> (String, String) {
    let (mergeable, state) = match status {
        _ if conflicts => ("CONFLICTING", "DIRTY"),
        Some("MERGEABLE") if pipeline_failed => ("MERGEABLE", "UNSTABLE"),
        Some("MERGEABLE") => ("MERGEABLE", "CLEAN"),
        Some("CONFLICT") => ("CONFLICTING", "DIRTY"),
        Some("NEED_REBASE") => ("MERGEABLE", "BEHIND"),
        Some("DRAFT_STATUS") => ("MERGEABLE", "DRAFT"),
        None | Some("CHECKING" | "UNCHECKED" | "PREPARING" | "APPROVALS_SYNCING") => ("UNKNOWN", "UNKNOWN"),
        Some(_) => ("MERGEABLE", "BLOCKED"),
    };
    (mergeable.to_string(), state.to_string())
}

/// Whether a pipeline ended without passing. A cancelled one counts: its jobs
/// never ran to green, so an MR on it must not read as ready to merge.
fn pipeline_stopped(status: Option<&str>) -> bool {
    matches!(status, Some("FAILED" | "CANCELED" | "CANCELING"))
}

/// A pipeline's state, cut to the three a row draws.
fn checks_state(status: Option<&str>) -> PrChecksState {
    match status {
        Some("CREATED" | "WAITING_FOR_RESOURCE" | "PREPARING" | "PENDING" | "RUNNING" | "WAITING_FOR_CALLBACK" | "SCHEDULED") => {
            PrChecksState::Running
        }
        _ if pipeline_stopped(status) => PrChecksState::Failing,
        _ => PrChecksState::Clear,
    }
}

/// A job's state, in the panel's six. Manual is neutral: a job waiting for
/// somebody to press play is no check standing in the way.
fn job_state(status: &str) -> CheckState {
    match status {
        "SUCCESS" => CheckState::Success,
        "FAILED" => CheckState::Failure,
        "CANCELED" | "CANCELING" => CheckState::Cancelled,
        "SKIPPED" => CheckState::Skipped,
        "MANUAL" => CheckState::Neutral,
        _ => CheckState::Pending,
    }
}

fn person(project: &Project, user: &Option<RawUser>) -> (String, Option<String>) {
    match user {
        Some(u) => (u.username.clone(), u.avatar_url.as_deref().map(|a| project.absolute(a))),
        None => (String::new(), None),
    }
}

/// The notes as the panel's timeline: one row per discussion, its first note
/// carrying the rest as replies, a diff note's file and line as `path`.
fn timeline(project: &Project, notes: Vec<RawNote>) -> Vec<PrComment> {
    let mut rows: Vec<PrComment> = Vec::new();
    let mut by_discussion: HashMap<String, usize> = HashMap::new();
    for note in notes {
        let (author, avatar) = person(project, &note.author);
        let path = note.position.as_ref().and_then(|p| {
            let file = p.file_path.clone()?;
            Some(match p.new_line.or(p.old_line) {
                Some(line) => format!("{file}:{line}"),
                None => file,
            })
        });
        let (discussion, resolved) = note.discussion.map_or((String::new(), false), |d| (d.id, d.resolved));
        let row = PrComment {
            id: note.id,
            author,
            avatar,
            body: note.body,
            created_at: note.created_at,
            url: note.url,
            kind: CommentKind::Comment,
            path,
            resolved,
            replies: Vec::new(),
        };
        match by_discussion.get(&discussion).filter(|_| !discussion.is_empty()) {
            Some(&at) => rows[at].replies.push(row),
            None => {
                by_discussion.insert(discussion, rows.len());
                rows.push(row);
            }
        }
    }
    for row in &mut rows {
        row.replies.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    }
    rows.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    rows
}

/// A pipeline's jobs as the panel's checks.
fn checks_of(project: &Project, pipeline: RawPipeline) -> Vec<PrCheck> {
    take(pipeline.jobs)
        .into_iter()
        .map(|job| PrCheck {
            name: job.name,
            state: job_state(&job.status),
            url: job.web_path.map(|p| project.absolute(&p)),
            // A stage is the nearest GitLab has to a workflow: what groups jobs.
            workflow: job.stage.and_then(|s| s.name).filter(|n| !n.is_empty()),
            avatar: None,
        })
        .collect()
}

fn pull_request(project: &Project, mr: RawMr) -> PullRequest {
    let (mergeable, merge_state_status) = mr.merge_fields();
    let review_decision = mr.review_decision();
    let number = mr.number();
    let cross = mr.cross();
    let (author, _) = person(project, &mr.author);
    let stats = mr.diff_stats_summary.unwrap_or(RawStats { additions: 0, deletions: 0, file_count: 0 });
    let checks = mr.head_pipeline.map(|p| checks_of(project, p)).unwrap_or_default();
    PullRequest {
        number,
        title: mr.title.unwrap_or_default(),
        url: mr.web_url,
        state: pr_state(&mr.state),
        is_draft: mr.draft,
        author,
        base_ref_name: mr.target_branch,
        head_ref_name: mr.source_branch,
        head_ref_exists: mr.source_branch_exists.unwrap_or(false),
        is_cross_repository: cross,
        mergeable,
        merge_state_status,
        review_decision,
        checks,
        comments: timeline(project, take(mr.notes)),
        additions: stats.additions,
        deletions: stats.deletions,
        changed_files: stats.file_count,
        updated_at: mr.updated_at,
        squash_on_merge: mr.squash_on_merge,
    }
}

fn read_prs(project: &Project, out: &str) -> Result<Vec<PullRequest>, String> {
    let data: ProjectData<PanelProject> = read_graphql(out)?;
    let Some(found) = data.project else { return Err(not_found(project)) };
    let open = take(found.open);
    let mut settled: Vec<RawMr> = take(found.merged).into_iter().chain(take(found.closed)).collect();
    settled.sort_by_key(|mr| std::cmp::Reverse(mr.number()));
    settled.truncate(2);
    recheck_unchecked(project, open.iter());
    Ok(open.into_iter().chain(settled).map(|mr| pull_request(project, mr)).collect())
}

fn not_found(project: &Project) -> String {
    format!("GitLab could not find {} on {}.", project.path, project.host)
}

#[derive(Deserialize)]
struct MarksProject {
    open: Option<Nodes<RawMr>>,
    merged: Option<Nodes<RawMr>>,
}

fn read_marks(project: &Project, out: &str) -> Result<Vec<PrMark>, String> {
    let data: ProjectData<MarksProject> = read_graphql(out)?;
    let viewer = data.current_user.map(|u| u.username).unwrap_or_default();
    let Some(found) = data.project else { return Err(not_found(project)) };
    let open = take(found.open);
    // The reader's own alone: a sidebar poll asking GitLab to recompute every
    // colleague's MR in the project, once a minute each, is load nobody wanted.
    recheck_unchecked(project, open.iter().filter(|mr| !viewer.is_empty() && mr.author.as_ref().is_some_and(|a| a.username == viewer)));
    let open = open.into_iter().map(|mr| open_mark(project, mr, &viewer));
    let merged = take(found.merged).into_iter().map(|mr| PrMark {
        number: mr.number(),
        url: mr.web_url,
        head_ref_name: mr.source_branch,
        head_oid: None,
        is_draft: mr.draft,
        state: PrMarkState::Merged,
        checks_state: PrChecksState::Clear,
        check_count: None,
        mergeable: None,
        merge_state_status: None,
        review_decision: None,
        listing: None,
        squash_on_merge: None,
    });
    Ok(open.chain(merged).collect())
}

/// One open merge request as a sidebar mark, its listing too where the read
/// asked for one. `viewer` is the reader's own username, for "mine" and
/// "review requested".
fn open_mark(project: &Project, mr: RawMr, viewer: &str) -> PrMark {
    let (mergeable, merge_state_status) = mr.merge_fields();
    let review_decision = mr.review_decision();
    let pipeline = mr.head_pipeline.as_ref();
    let checks_state = checks_state(pipeline.and_then(|p| p.status.as_deref()));
    let check_count = Some(pipeline.and_then(|p| p.jobs.as_ref()).and_then(|j| j.count).unwrap_or(0));
    let listing = mr.title.clone().map(|title| {
        let (author, author_avatar) = person(project, &mr.author);
        let stats = mr.diff_stats_summary.as_ref();
        let asked = mr.reviewers.as_ref().and_then(|r| r.nodes.as_ref()).is_some_and(|r| {
            r.iter().any(|r| {
                r.username == viewer
                    && r.merge_request_interaction.as_ref().and_then(|i| i.review_state.as_deref()) != Some("APPROVED")
            })
        });
        PrListing {
            title,
            viewer_did_author: !viewer.is_empty() && author == viewer,
            author,
            author_avatar,
            updated_at: mr.updated_at.clone(),
            additions: stats.map_or(0, |s| s.additions),
            deletions: stats.map_or(0, |s| s.deletions),
            comment_count: mr.user_notes_count.unwrap_or(0),
            is_cross_repository: mr.cross(),
            review_requested: !viewer.is_empty() && asked,
        }
    });
    PrMark {
        number: mr.number(),
        url: mr.web_url,
        head_ref_name: mr.source_branch,
        head_oid: mr.diff_head_sha.filter(|s| !s.is_empty()),
        is_draft: mr.draft,
        state: PrMarkState::Open,
        checks_state,
        check_count,
        mergeable: Some(mergeable),
        merge_state_status: Some(merge_state_status),
        review_decision,
        listing,
        squash_on_merge: mr.squash_on_merge,
    }
}

/// When each MR was last asked to recheck, so a poll asks once a minute at most.
static RECHECKED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// Asks GitLab to work out mergeability for open MRs still `UNCHECKED`.
///
/// GitLab computes it lazily, on the MR page being opened or on this REST
/// read, and GraphQL alone never prompts it: measured, an MR read `UNCHECKED`
/// for hours over GraphQL and `need_rebase` four seconds after this. A read,
/// not a write — it changes nothing on the MR — off the reply, since its
/// answer is the next poll's.
fn recheck_unchecked<'a>(project: &Project, open: impl Iterator<Item = &'a RawMr>) {
    let due: Vec<u64> = open
        .filter(|mr| matches!(mr.detailed_merge_status.as_deref(), None | Some("UNCHECKED")))
        .map(RawMr::number)
        .filter(|n| {
            let key = format!("{}#{n}", project.key());
            let mut seen = RECHECKED.lock().unwrap();
            let fresh = seen.get(&key).is_none_or(|at| at.elapsed() > Duration::from_secs(60));
            if fresh {
                seen.insert(key, Instant::now());
            }
            fresh
        })
        .collect();
    if due.is_empty() {
        return;
    }
    let project = project.clone();
    tokio::spawn(async move {
        for n in due {
            let path = format!("projects/{}/merge_requests/{n}?with_merge_status_recheck=true", project.id());
            let _ = api(&project.host, &[&path]).await;
        }
    });
}

// ── what github.rs hands over ────────────────────────────────────────────────

/// `github::prs_for_branch` for a GitLab project.
pub(crate) async fn prs_for_branch(project: &Project, branch: &str) -> Result<Vec<PullRequest>, String> {
    let vars = [("path", project.path.as_str()), ("branch", branch)];
    let out = with_checks(&project.host, QUERY, |query| graphql_out(&project.host, query, &vars)).await?;
    read_prs(project, &out)
}

/// `github::pr_marks` for a GitLab project.
pub(crate) async fn marks(project: &Project, listing: bool) -> Result<Vec<PrMark>, String> {
    let query = QUERY_MARKS.replace("$LISTING", if listing { LISTING } else { "" });
    let vars = [("path", project.path.as_str())];
    let out = with_checks(&project.host, &query, |query| graphql_out(&project.host, query, &vars)).await?;
    read_marks(project, &out)
}

/// The reader's open merge requests on one host, `github::QUERY_SEARCH`'s twin:
/// `$LISTS` is one aliased `currentUser` connection per list the filter wants.
/// The node is the marks read's with its listing, so a row is drawn the same
/// whether it came from here or from a project's marks. All three lists at 50
/// measured 212 of GitLab's 250 complexity, so a field added here wants
/// measuring with `queryComplexity{score}` first.
const QUERY_SEARCH: &str = r#"
query{currentUser{username $LISTS}}
fragment mr on MergeRequest{
 iid webUrl sourceBranch diffHeadSha draft detailedMergeStatus $CHECKS conflicts approved squashOnMerge
 reviewers{nodes{username mergeRequestInteraction{reviewState}}} headPipeline{status jobs(retried:false){count}} $LISTING
}
"#;

/// The `currentUser` lists a search reads. GitLab has no `involves:`, so
/// involving the reader is having written it, being assigned it or being asked
/// to review it.
fn search_lists(filter: PrSearchFilter) -> &'static [&'static str] {
    match filter {
        PrSearchFilter::Involves => &["authoredMergeRequests", "assignedMergeRequests", "reviewRequestedMergeRequests"],
        PrSearchFilter::Author => &["authoredMergeRequests"],
        PrSearchFilter::ReviewRequested => &["reviewRequestedMergeRequests"],
    }
}

fn search_query(filter: PrSearchFilter) -> String {
    let lists: String = search_lists(filter)
        .iter()
        .enumerate()
        .map(|(i, list)| format!(" l{i}: {list}(state:opened,first:50,sort:UPDATED_DESC){{nodes{{...mr}}}}"))
        .collect();
    QUERY_SEARCH.replace("$LISTS", &lists).replace("$LISTING", LISTING)
}

/// What [`search`] found across GitLab: the merge requests, and each signed-in
/// host whose read failed, by name with glab's sentence.
#[derive(Default)]
pub(crate) struct Searched {
    pub prs: Vec<SearchedPr>,
    pub failed: Vec<(String, String)>,
}

/// How long one host's search may take before the page goes on without it,
/// so a self-hosted GitLab behind a VPN that is off never holds GitHub's rows.
pub(crate) const SEARCH_WAIT: Duration = Duration::from_secs(8);

/// The reader's open merge requests on every host glab is signed in to, as
/// `filter` picks them, for `github::pr_search`. A host glab holds no sign-in
/// for is never asked, and no glab at all is no hosts: both are quiet, as the
/// marks are. Every host is asked at once.
pub(crate) async fn search(filter: PrSearchFilter) -> Searched {
    // glab's sign-ins are read once in ten minutes, a host at a time up to
    // 10s; GitHub's rows never wait for that, the next poll lists GitLab.
    // Spawned, so a read given up on here still finishes and is kept.
    let Ok(Ok(hosts)) = tokio::time::timeout(SEARCH_WAIT, tokio::spawn(hosts())).await else {
        return Searched::default();
    };
    let hosts = hosts.signed_in;
    let query = search_query(filter);
    let reads = futures_util::future::join_all(hosts.iter().map(|host| {
        let query = &query;
        async move {
            let read = with_checks(host, query, |query| graphql_out(host, query, &[]));
            match tokio::time::timeout(SEARCH_WAIT, read).await {
                Ok(out) => out.and_then(|out| read_search(host, &out, filter)),
                // Quiet, not a red row: the first read after a launch ran
                // past this while the server was still starting, and the
                // next poll listed it. The cost is a host that never answers
                // going unnamed here, as it does in glab's sign-in reading.
                Err(_) => {
                    eprintln!("[pr_search] GitLab at {host} took over {}s; listed next poll", SEARCH_WAIT.as_secs());
                    Ok(Vec::new())
                }
            }
        }
    }))
    .await;
    let mut found = Searched::default();
    for (host, read) in hosts.iter().zip(reads) {
        match read {
            Ok(prs) => found.prs.extend(prs),
            // Signed out since glab's sign-ins were read: quiet, as a host
            // never signed in to is.
            Err(said) if said.starts_with(LOGGED_OUT) => {}
            Err(said) => found.failed.push((host.clone(), said)),
        }
    }
    found
}

/// Splits parsing off the spawn, like [`read_marks`]. One merge request on
/// several lists is listed once; review requested keeps only those still
/// waiting on the reader, as GitHub's `review-requested:@me` drops a PR once
/// reviewed.
fn read_search(host: &str, out: &str, filter: PrSearchFilter) -> Result<Vec<SearchedPr>, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        current_user: Option<SearchUser>,
    }
    #[derive(Deserialize)]
    struct SearchUser {
        #[serde(default)]
        username: String,
        #[serde(flatten)]
        lists: HashMap<String, serde_json::Value>,
    }
    let data: Data = read_graphql(out)?;
    let Some(user) = data.current_user else { return Err(format!("{LOGGED_OUT}{host}")) };
    let mut lists: Vec<(String, serde_json::Value)> = user.lists.into_iter().collect();
    lists.sort_by(|a, b| a.0.cmp(&b.0));
    let mut seen = std::collections::HashSet::new();
    let mut prs = Vec::new();
    for (_, list) in lists {
        let Ok(nodes) = serde_json::from_value::<Nodes<RawMr>>(list) else { continue };
        for mr in take(Some(nodes)) {
            let Some(found) = project_from_mr_url(&mr.web_url) else { continue };
            if !seen.insert(mr.web_url.clone()) {
                continue;
            }
            // glab's own spelling of the host, which avatars are made absolute
            // against; the path is the one GitLab linked.
            let project = Project { host: host.to_string(), path: found.path };
            if !user.username.is_empty() && mr.author.as_ref().is_some_and(|a| a.username == user.username) {
                recheck_unchecked(&project, std::iter::once(&mr));
            }
            let mark = open_mark(&project, mr, &user.username);
            if matches!(filter, PrSearchFilter::ReviewRequested) && !mark.listing.as_ref().is_some_and(|l| l.review_requested) {
                continue;
            }
            prs.push(SearchedPr { repo: project.key(), owner_is_org: false, mark });
        }
    }
    Ok(prs)
}

/// What `$CHECKS` asks for in a query: every merge check, which
/// `detailedMergeStatus` names only the top failing one of.
const MERGE_CHECKS: &str = "mergeabilityChecks{identifier status}";

/// Hosts whose GitLab has no `mergeabilityChecks`, older than 16.5, so their
/// queries leave it out from the first try rather than failing each poll.
static NO_MERGE_CHECKS: LazyLock<Mutex<std::collections::HashSet<String>>> = LazyLock::new(Default::default);

/// Runs `query` with the merge checks spliced in, and once more without them
/// where the host's GitLab does not know the field: an older self-hosted one
/// refuses the whole query over it, and the merge status alone then stands.
async fn with_checks<F, Fut>(host: &str, query: &str, run: F) -> Result<String, String>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<String, String>>,
{
    if !NO_MERGE_CHECKS.lock().unwrap().contains(host) {
        match run(query.replace("$CHECKS", MERGE_CHECKS)).await {
            Err(said) if lacks_merge_checks(&said) => {
                NO_MERGE_CHECKS.lock().unwrap().insert(host.to_string());
            }
            answer => return answer,
        }
    }
    run(query.replace("$CHECKS", "")).await
}

/// GitLab's refusal of a field it does not have, as glab passes it on:
/// "Field 'mergeabilityChecks' doesn't exist on type 'MergeRequest'".
fn lacks_merge_checks(said: &str) -> bool {
    said.contains("'mergeabilityChecks'") && said.contains("doesn't exist")
}

async fn graphql_out(host: &str, query: String, vars: &[(&str, &str)]) -> Result<String, String> {
    let args = graphql_args(&query, vars);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    api(host, &args).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DetailProject {
    merge_request: Option<RawDetail>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDetail {
    description: Option<String>,
    #[serde(default)]
    created_at: String,
    author: Option<RawUser>,
    labels: Option<Nodes<RawLabel>>,
    reviewers: Option<Nodes<RawReviewer>>,
    approved_by: Option<Nodes<RawUser>>,
}

#[derive(Deserialize)]
struct RawLabel {
    #[serde(default)]
    title: String,
    #[serde(default)]
    color: String,
}

/// `github::pr_detail` for a GitLab project.
pub(crate) async fn detail(project: &Project, number: u64) -> Result<PrDetail, String> {
    let data: ProjectData<DetailProject> =
        graphql(&project.host, QUERY_DETAIL, &[("path", &project.path), ("iid", &number.to_string())]).await?;
    read_detail(project, data)
}

fn read_detail(project: &Project, data: ProjectData<DetailProject>) -> Result<PrDetail, String> {
    let raw = data.project.and_then(|p| p.merge_request).ok_or("GitLab did not find this merge request.")?;
    let mut reviewers: Vec<PrReviewer> = take(raw.approved_by)
        .into_iter()
        .map(|u| PrReviewer { name: u.username, avatar: u.avatar_url.map(|a| project.absolute(&a)), state: ReviewerState::Approved })
        .collect();
    for r in take(raw.reviewers) {
        if r.username.is_empty() || reviewers.iter().any(|known| known.name == r.username) {
            continue;
        }
        let interaction = r.merge_request_interaction.as_ref();
        let state = match interaction.and_then(|i| i.review_state.as_deref()) {
            _ if interaction.is_some_and(|i| i.approved) => ReviewerState::Approved,
            Some("REQUESTED_CHANGES") => ReviewerState::ChangesRequested,
            Some("REVIEWED") => ReviewerState::Commented,
            _ => ReviewerState::Requested,
        };
        reviewers.push(PrReviewer { name: r.username, avatar: r.avatar_url.map(|a| project.absolute(&a)), state });
    }
    Ok(PrDetail {
        body: raw.description.unwrap_or_default(),
        created_at: raw.created_at,
        author_avatar: person(project, &raw.author).1,
        labels: take(raw.labels).into_iter().map(|l| crate::issues::IssueLabel { name: l.title, color: l.color }).collect(),
        reviewers,
    })
}

/// One MR as the REST API answers it, cut to what the actions below read.
#[derive(Deserialize)]
struct RestMr {
    #[serde(default)]
    state: String,
    #[serde(default)]
    source_branch: String,
    sha: Option<String>,
    project_id: Option<u64>,
    source_project_id: Option<u64>,
    /// Whether the MR is set to squash, the reader's tick or the project's
    /// default; GitLab answers `squash_on_merge` from 16.x, `squash` before.
    squash_on_merge: Option<bool>,
    #[serde(default)]
    squash: bool,
}

async fn rest_mr(project: &Project, number: u64) -> Result<RestMr, String> {
    let out = api(&project.host, &[&format!("projects/{}/merge_requests/{number}", project.id())]).await?;
    serde_json::from_str(&out).map_err(|e| format!("could not read GitLab's answer: {e}"))
}

/// The MR's source branch, where it is this project's own, or `None` for a
/// fork's — the guard `github::pr_head_read` keeps. `Err` where GitLab could
/// not be asked.
pub(crate) async fn head_read(project: &Project, number: u64) -> Result<Option<String>, String> {
    let mr = rest_mr(project, number).await?;
    Ok(own_head(&mr).map(str::to_string))
}

fn own_head(mr: &RestMr) -> Option<&str> {
    let own = matches!((mr.project_id, mr.source_project_id), (Some(a), Some(b)) if a == b);
    (own && !mr.source_branch.is_empty()).then_some(mr.source_branch.as_str())
}

/// The project and number of the MR at `url`.
fn mr_of_url(url: &str) -> Option<(Project, u64)> {
    let project = project_from_mr_url(url)?;
    let number = url.rsplit("/-/merge_requests/").next()?.split(['/', '#', '?']).next()?.parse().ok()?;
    Some((project, number))
}

/// The source branch of the MR at `url`, where it is this project's and its
/// tip is in `cwd`'s tree: `task_pr`'s check after a `glab mr create`.
pub(crate) async fn created_head(cwd: &str, url: &str) -> Option<String> {
    let (project, number) = mr_of_url(url)?;
    let mr = rest_mr(&project, number).await.ok()?;
    let head = own_head(&mr)?.to_string();
    crate::git::has_commit(cwd, mr.sha.as_deref()?).await.then_some(head)
}

/// Merges it with GitLab's merge API, and checks a failure against the MR
/// before reporting it, as `github::merge_pr` does.
pub(crate) async fn merge(project: &Project, number: u64, method: MergeMethod) -> Result<(), String> {
    let settings = api(&project.host, &[&format!("projects/{}", project.id())]).await?;
    let mr = rest_mr(project, number).await?;
    let squashes = mr.squash_on_merge.unwrap_or(mr.squash);
    let calls = merge_calls(project, number, method, &settings, squashes)?;
    let (last, first) = calls.split_last().ok_or("nothing to call")?;
    for call in first {
        let call: Vec<&str> = call.iter().map(String::as_str).collect();
        api(&project.host, &call).await?;
    }
    let last: Vec<&str> = last.iter().map(String::as_str).collect();
    if let Err(e) = api(&project.host, &last).await {
        if rest_mr(project, number).await.map(|mr| mr.state == "merged").unwrap_or(false) {
            return Ok(());
        }
        // The MR stays open, so the squash it was set to before is put back.
        // Best effort: the merge's own failure is what the reader needs.
        for call in undo_calls(first) {
            let call: Vec<&str> = call.iter().map(String::as_str).collect();
            if let Err(undo) = api(&project.host, &call).await {
                eprintln!("[gitlab merge !{number}] could not put squash back: {undo}");
            }
        }
        return Err(e);
    }
    Ok(())
}

/// What reverses the calls a merge makes before merging, should the merge
/// fail: the only one is turning the MR's squash off, so it is turned on again.
fn undo_calls(before: &[Vec<String>]) -> Vec<Vec<String>> {
    before
        .iter()
        .filter(|call| call.last().is_some_and(|a| a == "squash=false"))
        .map(|call| {
            let mut undo = call.clone();
            *undo.last_mut().unwrap() = "squash=true".into();
            undo
        })
        .collect()
}

/// The calls a merge by `method` makes, in order, against the project's own
/// settings (`projects/:id`'s answer) and whether the MR is set to squash, or
/// the sentence saying why it cannot be done.
///
/// GitLab merges by the project's method — merge commit, semi-linear or
/// fast-forward — and a merge asks only whether to squash. So Rebase is a
/// plain merge on a project whose history is already linear and refused on a
/// merge-commit one, rather than quietly landing a merge commit. And the merge
/// API only ever turns squash *on*: an MR set to squash squashes whatever the
/// call says. So Merge on one turns its squash off first, and is refused where
/// the project always squashes, as Squash is where it never does.
fn merge_calls(project: &Project, number: u64, method: MergeMethod, settings: &str, mr_squashes: bool) -> Result<Vec<Vec<String>>, String> {
    let settings: serde_json::Value = serde_json::from_str(settings).map_err(|e| format!("could not read GitLab's answer: {e}"))?;
    let merge_method = settings["merge_method"].as_str().unwrap_or("merge");
    let squash_option = settings["squash_option"].as_str().unwrap_or("default_off");
    let squash = match method {
        MergeMethod::Rebase if merge_method == "merge" => {
            return Err("This GitLab project merges with a merge commit, so it cannot rebase and merge. Pick Merge or Squash.".into())
        }
        MergeMethod::Squash if squash_option == "never" => return Err("This GitLab project does not allow squashing. Pick Merge.".into()),
        MergeMethod::Squash => true,
        _ if squash_option == "always" => return Err("This GitLab project always squashes. Pick Squash and merge.".into()),
        _ => false,
    };
    let route = format!("projects/{}/merge_requests/{number}", project.id());
    let strings = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    let mut calls = Vec::new();
    if !squash && mr_squashes {
        calls.push(strings(&["-X", "PUT", &route, "-F", "squash=false"]));
    }
    let mut merge = strings(&["-X", "PUT", &format!("{route}/merge")]);
    if squash {
        merge.extend(strings(&["-F", "squash=true"]));
    }
    calls.push(merge);
    Ok(calls)
}

/// Deletes a merged or closed MR's source branch from the project, read back
/// off the MR behind the fork guard `github::delete_branch` keeps.
pub(crate) async fn delete_branch(project: &Project, number: u64) -> Result<(), String> {
    let mr = rest_mr(project, number).await?;
    let branch = own_head(&mr).ok_or("that branch lives in a fork, so it is not this project's to delete")?;
    let route = branch_route(project, branch);
    api(&project.host, &["-X", "DELETE", &route]).await.map(|_| ())
}

/// The branch's REST route, the branch one encoded segment however many
/// slashes it holds.
fn branch_route(project: &Project, branch: &str) -> String {
    format!("projects/{}/repository/branches/{}", project.id(), encode(branch))
}

/// Reopens an MR closed elsewhere.
pub(crate) async fn reopen(project: &Project, number: u64) -> Result<(), String> {
    let args = reopen_args(project, number);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    api(&project.host, &args).await.map(|_| ())
}

fn reopen_args(project: &Project, number: u64) -> Vec<String> {
    let route = format!("projects/{}/merge_requests/{number}", project.id());
    ["-X", "PUT", &route, "-f", "state_event=reopen"].map(str::to_string).to_vec()
}

/// Takes a draft out of draft through `mergeRequestSetDraft`, rather than by
/// editing a "Draft:" prefix off the title.
const MARK_READY: &str =
    "mutation($path:ID!,$iid:String!){mergeRequestSetDraft(input:{projectPath:$path,iid:$iid,draft:false}){errors}}";

/// Takes a draft out of draft.
pub(crate) async fn mark_ready(project: &Project, number: u64) -> Result<(), String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        merge_request_set_draft: Option<Errors>,
    }
    #[derive(Deserialize)]
    struct Errors {
        #[serde(default)]
        errors: Vec<String>,
    }
    let data: Data = graphql(&project.host, MARK_READY, &[("path", &project.path), ("iid", &number.to_string())]).await?;
    match data.merge_request_set_draft.and_then(|d| d.errors.into_iter().next()) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Whether the MR is merged, `None` where asking failed.
pub(crate) async fn merged_state(project: &Project, number: u64) -> Option<bool> {
    rest_mr(project, number).await.ok().map(|mr| mr.state == "merged")
}

/// [`MergeAccess`] for a GitLab project: who glab is on its host, and whether
/// they hold Developer or above there, which merging takes. A protected
/// target branch can ask for more, and GitLab says so at merge time.
pub(crate) async fn merge_access(project: &Project) -> MergeAccess {
    let login = api(&project.host, &["user"])
        .await
        .ok()
        .and_then(|out| serde_json::from_str::<serde_json::Value>(&out).ok())
        .and_then(|v| v["username"].as_str().map(str::to_string))
        .filter(|l| !l.is_empty());
    if login.is_none() {
        return MergeAccess::default();
    }
    let can_merge = match api(&project.host, &[&format!("projects/{}", project.id())]).await {
        Ok(out) => access_from(&out),
        Err(e) if e.contains("404") => Some(false),
        Err(_) => None,
    };
    MergeAccess { login, can_merge }
}

/// Reads `projects/:id`'s `permissions`: the higher of project and group
/// access, Developer (30) and up.
fn access_from(project: &str) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(project).ok()?;
    let permissions = value.get("permissions")?;
    let level = ["project_access", "group_access"]
        .iter()
        .filter_map(|k| permissions.get(*k)?.get("access_level")?.as_u64())
        .max()
        .unwrap_or(0);
    Some(level >= 30)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held by every test that writes the process-wide [`HOSTS`]: tests run in
    /// parallel, and one's reading would land under another's assertions.
    fn hosts_held() -> std::sync::MutexGuard<'static, ()> {
        static HELD: Mutex<()> = Mutex::new(());
        HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn project() -> Project {
        Project { host: "gitlab.example.com".into(), path: "acme/platform/app".into() }
    }

    #[test]
    fn keys_and_urls_name_the_project_with_its_nested_groups() {
        let p = project();
        assert_eq!(p.key(), "gitlab:gitlab.example.com/acme/platform/app");
        assert_eq!(key_of(&p.key()), Some(p.clone()));
        assert_eq!(key_of(&format!("/{}", p.key())), Some(p.clone()));
        assert_eq!(key_of("gitlab:gitlab.example.com"), None);
        assert_eq!(key_of("github:o/r"), None);
        assert_eq!(p.id(), "acme%2Fplatform%2Fapp");
        let url = "https://gitlab.example.com/acme/platform/app/-/merge_requests/1732";
        assert_eq!(project_from_mr_url(url), Some(p.clone()));
        assert_eq!(project_from_mr_url(&format!("{url}#note_1")), Some(p));
        assert_eq!(project_from_mr_url("https://gitlab.example.com/acme/app/-/issues/3"), None);
        assert_eq!(project_from_mr_url("https://github.com/o/r/pull/7"), None);
    }

    #[test]
    fn auth_status_lists_every_host_and_the_signed_in_ones() {
        // Captured from glab 1.116, gitlab.com configured with no token.
        let said = "gitlab.com\n  x gitlab.com: API call failed: GET https://gitlab.com/api/v4/user: 401 {message: 401 Unauthorized}\n  ✓ Git operations for gitlab.com configured to use ssh protocol.\n  ! No token found (checked config file, keyring, and environment variables).\ngitlab.example.com\n  ✓ Logged in to gitlab.example.com as someone (/Users/x/Library/Application Support/glab-cli/config.yml)\n  ✓ Token found in configuration file (plaintext): ****\n          \n   ERROR  \n          \n  X could not authenticate to one or more of the configured GitLab instances.\n";
        let hosts = parse_auth_status(said);
        assert_eq!(hosts.known, ["gitlab.com", "gitlab.example.com"]);
        assert_eq!(hosts.signed_in, ["gitlab.example.com"]);
        // A host on a port and plain http, a test instance on this machine.
        let local = "localhost:8929\n  ✓ Logged in to localhost:8929 as root (/x/config.yml)\n  ✓ Git operations for localhost:8929 configured to use http protocol.\n  ✓ API calls for localhost:8929 are made over http protocol.\n";
        let hosts = parse_auth_status(local);
        assert_eq!((hosts.known.as_slice(), hosts.signed_in.as_slice(), hosts.http.as_slice()), (["localhost:8929".to_string()].as_slice(), ["localhost:8929".to_string()].as_slice(), ["localhost:8929".to_string()].as_slice()));
    }

    #[test]
    fn a_github_remote_wins_and_a_gitlab_host_is_known_by_name_or_by_glab() {
        let keys = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let none = Hosts::default();
        assert_eq!(
            pick_project(&keys(&["gitlab.com/acme/sub/app"]), &none),
            Some(Project { host: "gitlab.com".into(), path: "acme/sub/app".into() })
        );
        assert_eq!(pick_project(&keys(&["gitlab.com/acme/app", "github.com/acme/app"]), &none), None);
        assert_eq!(pick_project(&keys(&["code.corp.dev/team/app"]), &none), None);
        let known = Hosts { known: vec!["code.corp.dev".into()], ..Hosts::default() };
        assert_eq!(
            pick_project(&keys(&["code.corp.dev/team/app"]), &known),
            Some(Project { host: "code.corp.dev".into(), path: "team/app".into() })
        );
        // A host alone names no project.
        assert_eq!(pick_project(&keys(&["gitlab.com/app"]), &none), None);
        // git drops a remote's port; glab's name for the host keeps it.
        let local = Hosts { known: vec!["localhost:8929".into()], ..Hosts::default() };
        let project = Project { host: "localhost:8929".into(), path: "acme/platform/web-app".into() };
        assert_eq!(pick_project(&keys(&["localhost/acme/platform/web-app"]), &local), Some(project.clone()));
        assert!(names_project("localhost/acme/platform/web-app", &project));
        assert!(!names_project("localhost/acme/other", &project));
    }

    #[test]
    fn a_gitlab_named_host_gets_its_port_back_from_glab() {
        let keys = vec!["gitlab.corp/team/app".to_string()];
        let hosts = Hosts { known: vec!["gitlab.corp:8443".into()], signed_in: vec!["gitlab.corp:8443".into()], ..Hosts::default() };
        assert_eq!(pick_project(&keys, &hosts).unwrap().host, "gitlab.corp:8443");
        // With glab unread, the name alone still says GitLab.
        assert_eq!(pick_project(&keys, &Hosts::default()).unwrap().host, "gitlab.corp");
    }

    #[test]
    fn one_host_name_on_two_ports_prefers_exact_then_the_signed_in_one() {
        let name = |known: &[&str], signed_in: &[&str]| {
            let hosts = Hosts {
                known: known.iter().map(|s| s.to_string()).collect(),
                signed_in: signed_in.iter().map(|s| s.to_string()).collect(),
                ..Hosts::default()
            };
            glab_name("git.corp", &hosts)
        };
        assert_eq!(name(&["git.corp:8443", "git.corp"], &[]).as_deref(), Some("git.corp"), "exact first");
        assert_eq!(name(&["git.corp", "git.corp:8443"], &["git.corp:8443"]).as_deref(), Some("git.corp:8443"), "signed in beats exact");
        assert_eq!(name(&["git.corp", "git.corp:8443"], &["git.corp", "git.corp:8443"]).as_deref(), Some("git.corp"));
        assert_eq!(name(&["git.corp:8080", "git.corp:8443"], &["git.corp:8443"]).as_deref(), Some("git.corp:8443"));
        assert_eq!(name(&["git.corp:8443"], &[]).as_deref(), Some("git.corp:8443"), "the only one known");
        assert_eq!(name(&["git.corp:8080", "git.corp:8443"], &[]), None, "nothing to choose by");
        assert_eq!(name(&["git.corp:8080", "git.corp:8443"], &["git.corp:8080", "git.corp:8443"]), None);
        assert_eq!(name(&["other.corp"], &[]), None);
    }

    #[test]
    fn auth_status_asks_one_host_with_nothing_inherited() {
        let command = auth_status(std::path::Path::new("glab"), Some("localhost:8929"));
        let std = command.as_std();
        assert_eq!(std.get_args().collect::<Vec<_>>(), ["auth", "status", "--hostname", "localhost:8929"]);
        let cleared: Vec<_> = std.get_envs().filter(|(_, v)| v.is_none()).map(|(k, _)| k.to_owned()).collect();
        for var in ["GITLAB_HOST", "GITLAB_TOKEN", "GITLAB_ACCESS_TOKEN", "OAUTH_TOKEN"] {
            assert!(cleared.iter().any(|k| k == var), "{var} is not inherited");
        }
        assert!(std.get_current_dir().is_some(), "a cwd in a repo narrows it to that remote's host");
        assert!(lacks_all("ERROR\n  Unknown flag: --all\n"));
        assert!(!lacks_all("gitlab.com\n  ✓ Logged in to gitlab.com as x\n"));
    }

    #[test]
    fn config_hosts_are_the_keys_under_hosts() {
        // glab 1.116's config.yml, tokens left out.
        let config = "git_protocol: ssh\nhost: gitlab.com\nhosts:\n    gitlab.com:\n        api_protocol: https\n        api_host: gitlab.com\n        token:\n    \"Git.Corp:8443\":\n        api_protocol: https\n    localhost:8929:\n        api_protocol: http\n        user: root\nno_prompt: false\n";
        assert_eq!(parse_config_hosts(config), ["gitlab.com", "Git.Corp:8443", "localhost:8929"], "as written");
        assert!(parse_config_hosts("host: gitlab.com\n").is_empty());
    }

    #[test]
    fn config_files_merge_their_hosts() {
        let dot_config = "hosts:\n    gitlab.com:\n        token:\n    git.corp:8443:\n        token: x\n".to_string();
        let app_support = "hosts:\n    GitLab.com:\n        token:\n    localhost:8929:\n        token: x\n".to_string();
        assert_eq!(merge_config_hosts([dot_config, app_support].into_iter()), ["gitlab.com", "git.corp:8443", "localhost:8929"]);
    }

    #[test]
    fn a_mixed_case_host_is_signed_in_and_named_as_glab_writes_it() {
        let said = "Git.Corp:8443\n  ✓ Logged in to Git.Corp:8443 as x (/x/config.yml)\n";
        assert_eq!(parse_auth_status(said).signed_in, ["Git.Corp:8443"]);
        assert_eq!(parse_auth_status(said).users, [("Git.Corp:8443".to_string(), "x".to_string())]);
        let hosts = Hosts { known: vec!["Git.Corp:8443".into()], signed_in: vec!["Git.Corp:8443".into()], ..Hosts::default() };
        assert_eq!(glab_name("git.corp", &hosts).as_deref(), Some("Git.Corp:8443"));
        assert_eq!(trusted("git.corp:8443", &hosts.signed_in), Some("Git.Corp:8443"));
    }

    #[test]
    fn no_glab_run_inherits_a_token() {
        let mut command = Command::new("glab");
        quiet(&mut command);
        let cleared: Vec<_> = command.as_std().get_envs().filter(|(_, v)| v.is_none()).map(|(k, _)| k.to_owned()).collect();
        for var in ["GITLAB_TOKEN", "GITLAB_ACCESS_TOKEN", "OAUTH_TOKEN"] {
            assert!(cleared.iter().any(|k| k == var), "{var} overrides the stored login");
        }
    }

    #[tokio::test]
    async fn one_refresh_serves_every_caller_waiting_on_it() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let cache = HostCache::new();
        let reads = AtomicUsize::new(0);
        let read = || async {
            reads.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(50)).await;
            Hosts { read: true, signed_in: vec!["gitlab.com".into()], ..Hosts::default() }
        };
        let answers = futures_util::future::join_all((0..8).map(|_| cache.get(read))).await;
        assert_eq!(reads.load(Ordering::SeqCst), 1, "one batch of glab, not eight");
        assert!(answers.iter().all(|h| h.signed_in == ["gitlab.com"]));
        cache.set(None);
        cache.get(read).await;
        assert_eq!(reads.load(Ordering::SeqCst), 2, "a forgotten reading is read again");
    }

    /// Recheck forgets glab's path while the hosts still stand, so no refresh
    /// can start between the two on the old "no glab".
    #[test]
    fn recheck_forgets_glab_before_the_hosts() {
        let cache = HostCache::new();
        cache.set(Some(Hosts { read: true, ..Hosts::default() }));
        let mut hosts_then = None;
        forget_glab_then(|| hosts_then = Some(cache.fresh().is_some()), &cache);
        assert_eq!(hosts_then, Some(true), "glab is forgotten first");
        assert!(cache.fresh().is_none(), "then the hosts");
    }

    /// A host that was silent is asked again at most every thirty seconds, and
    /// its late answer lands in the held reading.
    #[test]
    fn a_silent_host_is_asked_again_and_its_answer_kept() {
        let cache = HostCache::new();
        cache.set(Some(Hosts { read: true, known: vec!["git.corp".into()], silent: vec!["git.corp".into()], ..Hosts::default() }));
        assert!(cache.claim_retry("git.corp"));
        assert!(!cache.claim_retry("git.corp"), "not again so soon");
        cache.settle("git.corp", "git.corp\n  ✓ Logged in to git.corp as x (/x/config.yml)\n");
        let hosts = cache.fresh().unwrap();
        assert!(hosts.silent.is_empty());
        assert_eq!(hosts.signed_in, ["git.corp"]);
        cache.forget();
        assert!(cache.claim_retry("git.corp"), "Recheck lifts the wait");
    }

    #[tokio::test]
    async fn a_recheck_during_a_refresh_is_not_answered_by_it() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let cache = Arc::new(HostCache::new());
        let gate = Arc::new(tokio::sync::Notify::new());
        let reads = Arc::new(AtomicUsize::new(0));
        let read = |gate: Arc<tokio::sync::Notify>, reads: Arc<AtomicUsize>| async move {
            let n = reads.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                gate.notified().await;
            }
            // The first read saw the hosts before the sign-in; later ones after it.
            Hosts { read: true, signed_in: if n == 0 { vec![] } else { vec!["git.corp".into()] }, ..Hosts::default() }
        };
        let stale = tokio::spawn({
            let (cache, gate, reads) = (cache.clone(), gate.clone(), reads.clone());
            async move { cache.get(|| read(gate, reads)).await }
        });
        while reads.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        // Recheck pressed mid-refresh; a caller arrives after it and waits.
        cache.forget();
        let after = tokio::spawn({
            let (cache, gate, reads) = (cache.clone(), gate.clone(), reads.clone());
            async move { cache.get(|| read(gate, reads)).await }
        });
        tokio::task::yield_now().await;
        gate.notify_one();
        assert!(stale.await.unwrap().signed_in.is_empty(), "the caller from before still gets its answer");
        assert_eq!(after.await.unwrap().signed_in, ["git.corp"], "the caller after the Recheck reads again");
        assert_eq!(reads.load(Ordering::SeqCst), 2);
        assert_eq!(cache.fresh().unwrap().signed_in, ["git.corp"], "only the fresh reading is kept");
    }

    #[test]
    fn api_and_clone_runs_inherit_no_token() {
        let p = Project { host: "Git.Corp:8443".into(), path: "a/b".into() };
        let api = api_command(std::path::Path::new("glab"), "Git.Corp:8443", &["graphql"], std::path::Path::new("/"));
        let clone = clone_run(std::path::Path::new("glab"), "Git.Corp:8443", &p, std::path::Path::new("/tmp/x"));
        for command in [api, clone] {
            let std = command.as_std();
            let env: Vec<_> = std.get_envs().map(|(k, v)| (k.to_owned(), v.map(|v| v.to_owned()))).collect();
            for var in ["GITLAB_TOKEN", "GITLAB_ACCESS_TOKEN", "OAUTH_TOKEN"] {
                assert!(env.iter().any(|(k, v)| k == var && v.is_none()), "{var} is not inherited");
            }
            assert!(env.iter().any(|(k, v)| k == "GITLAB_HOST" && v.as_deref() == Some(std::ffi::OsStr::new("Git.Corp:8443"))));
        }
    }

    #[test]
    fn a_key_spells_its_host_as_a_url_key_does() {
        let p = Project { host: "Git.Corp:8443".into(), path: "Team/App".into() };
        assert_eq!(p.key(), "gitlab:git.corp:8443/Team/App");
    }

    #[tokio::test]
    async fn a_host_that_never_answers_costs_only_itself() {
        let said = |host: &str| format!("{host}\n  ✓ Logged in to {host} as root (/x/config.yml)\n  ✓ API calls for {host} are made over http protocol.\n");
        let names = vec!["gitlab.com".to_string(), "10.255.255.1".to_string(), "localhost:8929".to_string()];
        let run = |host: String| {
            let text = match host.as_str() {
                "gitlab.com" => format!("{host}\n  x {host}: API call failed: 401\n"),
                _ => said(&host),
            };
            async move {
                if host == "10.255.255.1" {
                    std::future::pending::<()>().await;
                }
                Some(text)
            }
        };
        let started = Instant::now();
        let hosts = each_host(names.clone(), run, Duration::from_millis(100)).await;
        assert!(started.elapsed() < Duration::from_secs(2), "the dead host is not waited out");
        assert!(hosts.read);
        assert_eq!(hosts.known, names);
        assert_eq!(hosts.signed_in, ["localhost:8929"], "the silent host is known, not signed in");
        assert_eq!(hosts.silent, ["10.255.255.1"], "and unreachable, not logged out");
        assert_eq!(hosts.http, ["localhost:8929"]);

        // Every host silent: the reader is offline, and the read failed.
        let silent = |_: String| async { std::future::pending::<Option<String>>().await };
        let hosts = each_host(names, silent, Duration::from_millis(50)).await;
        assert!(!hosts.read && hosts.signed_in.is_empty());
    }

    #[test]
    fn a_finding_counts_only_under_the_host_it_names() {
        let said = "gitlab.com\n  x gitlab.com: 401\n  ✓ Logged in to git.corp as x\n  ✓ API calls for git.corp are made over http protocol.\ngit.corp\n  ✓ Logged in to git.corp as x\n";
        let hosts = parse_auth_status(said);
        assert_eq!(hosts.signed_in, ["git.corp"]);
        assert!(hosts.http.is_empty());
    }

    #[tokio::test]
    async fn an_older_gitlab_is_asked_again_without_merge_checks() {
        use std::sync::Mutex as StdMutex;
        // What GitLab before 16.5 answers, through glab's stderr line.
        let refusal = "Field 'mergeabilityChecks' doesn't exist on type 'MergeRequest'";
        let asked = StdMutex::new(Vec::<String>::new());
        let old = |query: String| {
            let knows = !query.contains("mergeabilityChecks");
            asked.lock().unwrap().push(query);
            async move { if knows { Ok("answer".to_string()) } else { Err(refusal.to_string()) } }
        };
        assert_eq!(with_checks("old.gitlab.test", QUERY, &old).await.as_deref(), Ok("answer"));
        {
            let asked = asked.lock().unwrap();
            assert_eq!(asked.len(), 2);
            assert!(asked[0].contains(MERGE_CHECKS) && !asked[1].contains("mergeabilityChecks"));
            assert!(asked[1].contains("detailedMergeStatus") && !asked[1].contains("$CHECKS"));
        }
        // The host is remembered: the next poll asks once, without them.
        asked.lock().unwrap().clear();
        assert_eq!(with_checks("old.gitlab.test", QUERY_MARKS, &old).await.as_deref(), Ok("answer"));
        assert_eq!(asked.lock().unwrap().len(), 1);

        // A current GitLab is asked once, with them; any other error stands.
        let current = |query: String| async move { Ok::<_, String>(query) };
        let out = with_checks("new.gitlab.test", QUERY, current).await.unwrap();
        assert!(out.contains(MERGE_CHECKS));
        let down = |_: String| async { Err::<String, _>("502 Bad Gateway".to_string()) };
        assert_eq!(with_checks("down.gitlab.test", QUERY, down).await, Err("502 Bad Gateway".to_string()));
        assert!(!NO_MERGE_CHECKS.lock().unwrap().contains("down.gitlab.test"));
    }

    #[test]
    fn without_merge_checks_the_merge_status_still_owes_approvals() {
        let mr: RawMr = serde_json::from_str(r#"{"iid":"1","detailedMergeStatus":"NOT_APPROVED"}"#).unwrap();
        assert_eq!(mr.review_decision().as_deref(), Some("REVIEW_REQUIRED"));
        assert!(lacks_merge_checks("Field 'mergeabilityChecks' doesn't exist on type 'MergeRequest'"));
        assert!(!lacks_merge_checks("Field 'approvalsLeft' doesn't exist on type 'MergeRequest'"));
    }

    #[test]
    fn an_ipv6_host_keeps_its_address() {
        assert!(same_host("[::1]", "[::1]:8929"));
        assert!(same_host("[::1]", "[::1]"));
        assert!(!same_host("[", "[::1]:8929"));
        assert!(same_host("localhost", "localhost:8929"));
    }

    #[test]
    fn a_logged_out_host_is_told_apart() {
        assert_eq!(classify("gitlab.com", "glab: 401 Unauthorized (HTTP 401)".into()), format!("{LOGGED_OUT}gitlab.com"));
        assert_eq!(classify("h", "glab: 404 Project Not Found (HTTP 404)".into()), "404 Project Not Found (HTTP 404)");
    }

    #[test]
    fn merge_status_reads_as_githubs_pair() {
        let read = |s: Option<&str>, conflicts, failed| merge_fields(s, conflicts, failed);
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(read(Some("MERGEABLE"), false, false), pair("MERGEABLE", "CLEAN"));
        assert_eq!(read(Some("MERGEABLE"), false, true), pair("MERGEABLE", "UNSTABLE"));
        assert_eq!(read(Some("MERGEABLE"), true, false), pair("CONFLICTING", "DIRTY"));
        assert_eq!(read(Some("NEED_REBASE"), false, false), pair("MERGEABLE", "BEHIND"));
        assert_eq!(read(Some("UNCHECKED"), false, false), pair("UNKNOWN", "UNKNOWN"));
        assert_eq!(read(None, false, false), pair("UNKNOWN", "UNKNOWN"));
        assert_eq!(read(Some("NOT_APPROVED"), false, false), pair("MERGEABLE", "BLOCKED"));
        assert_eq!(read(Some("CI_STILL_RUNNING"), false, false), pair("MERGEABLE", "BLOCKED"));
        assert_eq!(read(Some("SOMETHING_NEW"), false, false), pair("MERGEABLE", "BLOCKED"));
    }

    #[test]
    fn reads_the_panel_fixture() {
        let prs = read_prs(&project(), include_str!("fixtures/gitlab_mrs.json")).unwrap();
        assert_eq!(prs.len(), 2, "open first, then the newest settled one");
        let open = &prs[0];
        assert_eq!((open.number, open.state.as_str()), (1732, "OPEN"));
        assert_eq!(open.url, "https://gitlab.example.com/acme/platform/app/-/merge_requests/1732");
        assert_eq!((open.base_ref_name.as_str(), open.head_ref_name.as_str()), ("dev", "fix/worker-count"));
        assert!(open.head_ref_exists && !open.is_cross_repository && !open.is_draft);
        assert_eq!((open.mergeable.as_str(), open.merge_state_status.as_str()), ("MERGEABLE", "BEHIND"));
        assert_eq!(open.review_decision, None, "behind, nothing asked of a reviewer");
        assert_eq!((open.additions, open.deletions, open.changed_files), (102, 139, 9));
        assert_eq!(open.checks.len(), 3);
        assert_eq!(open.checks[0].state, CheckState::Neutral, "a manual job stands in nobody's way");
        assert_eq!(open.checks[1].state, CheckState::Success);
        assert_eq!(open.checks[1].workflow.as_deref(), Some("test"));
        assert_eq!(open.checks[1].url.as_deref(), Some("https://gitlab.example.com/acme/platform/app/-/jobs/12"));
        assert_eq!(open.checks[2].state, CheckState::Failure);
        // One row per discussion: the coverage note alone, the diff thread
        // with its reply under it.
        assert_eq!(open.comments.len(), 2);
        assert_eq!(open.comments[0].author, "coverage-bot");
        assert_eq!(open.comments[0].avatar.as_deref(), Some("https://gitlab.example.com/uploads/-/system/user/avatar/9/a.png"));
        let thread = &open.comments[1];
        assert_eq!(thread.path.as_deref(), Some("src/workers.ts:42"));
        assert!(thread.resolved);
        assert_eq!(thread.replies.len(), 1);
        assert_eq!(thread.replies[0].author, "alice");
        let merged = &prs[1];
        assert_eq!((merged.number, merged.state.as_str()), (1700, "MERGED"));
        assert!(!merged.head_ref_exists);
    }

    #[test]
    fn reads_the_search_fixture_once_per_merge_request() {
        // MR 1 is authored by, assigned to and awaiting review from the reader,
        // so it comes back on all three lists; MR 2 is a draft of theirs.
        let out = include_str!("fixtures/gitlab_search.json");
        let found = read_search("gitlab.example.com", out, PrSearchFilter::Involves).unwrap();
        assert_eq!(found.iter().map(|f| f.mark.number).collect::<Vec<_>>(), [1, 2]);
        let ready = &found[0];
        assert_eq!(ready.repo, "gitlab:gitlab.example.com/acme/platform/api");
        assert!(!ready.mark.is_draft && found[1].mark.is_draft);
        assert_eq!(ready.mark.mergeable.as_deref(), Some("MERGEABLE"));
        let listing = ready.mark.listing.as_ref().expect("listing asked for");
        assert_eq!(listing.title, "Add the ready change");
        assert!(listing.viewer_did_author && listing.review_requested && !listing.is_cross_repository);
        assert_eq!((listing.additions, listing.deletions, listing.comment_count), (3, 0, 1));
        assert_eq!(
            listing.author_avatar.as_deref(),
            Some("https://gitlab.example.com/uploads/-/system/user/avatar/24/avatar.png?v=1")
        );

        let mine = read_search("gitlab.example.com", out, PrSearchFilter::Author).unwrap();
        assert_eq!(mine.len(), 2);
        let asked = read_search("gitlab.example.com", out, PrSearchFilter::ReviewRequested).unwrap();
        assert_eq!(asked.iter().map(|f| f.mark.number).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn a_search_asks_only_the_lists_its_filter_wants() {
        let involves = search_query(PrSearchFilter::Involves);
        assert!(["authored", "assigned", "reviewRequested"].iter().all(|l| involves.contains(&format!("{l}MergeRequests("))));
        let mine = search_query(PrSearchFilter::Author);
        assert!(mine.contains("authoredMergeRequests(") && !mine.contains("assignedMergeRequests("));
        assert!(!mine.contains("$LISTS") && !mine.contains("$LISTING") && mine.contains("userNotesCount"));
    }

    #[test]
    fn a_signed_out_reader_is_no_search_answer() {
        let said = read_search("gitlab.example.com", r#"{"data":{"currentUser":null}}"#, PrSearchFilter::Involves);
        assert_eq!(said.err().as_deref(), Some("glab is not logged in to gitlab.example.com"));
    }

    #[test]
    fn reads_the_marks_fixture() {
        let marks = read_marks(&project(), include_str!("fixtures/gitlab_marks.json")).unwrap();
        assert_eq!(marks.len(), 3);
        let ready = &marks[0];
        assert_eq!((ready.number, ready.state), (1676, PrMarkState::Open));
        assert_eq!(ready.head_ref_name, "feat/drawer");
        assert_eq!(ready.head_oid.as_deref(), Some("565ab60dd65afa128c6edbf79e8ec9c4539619be"));
        assert_eq!(ready.checks_state, PrChecksState::Running);
        assert_eq!(ready.check_count, Some(11));
        assert_eq!(ready.mergeable.as_deref(), Some("MERGEABLE"));
        assert_eq!(ready.merge_state_status.as_deref(), Some("CLEAN"));
        let listing = ready.listing.as_ref().expect("listing asked for");
        assert!(listing.viewer_did_author && !listing.review_requested);
        assert_eq!((listing.additions, listing.deletions, listing.comment_count), (118, 63, 3));
        let draft = &marks[1];
        assert!(draft.is_draft);
        assert_eq!(draft.checks_state, PrChecksState::Failing);
        assert_eq!(draft.check_count, Some(0), "no pipeline is no checks");
        assert!(draft.listing.as_ref().unwrap().review_requested);
        let merged = &marks[2];
        assert_eq!((merged.number, merged.state), (1600, PrMarkState::Merged));
        assert_eq!(merged.mergeable, None);
    }

    #[test]
    fn reads_the_detail_fixture() {
        let data = read_graphql(include_str!("fixtures/gitlab_mr_detail.json")).unwrap();
        let detail = read_detail(&project(), data).unwrap();
        assert!(detail.body.starts_with("Moves the drawer"));
        assert_eq!(detail.labels.len(), 2);
        assert_eq!(detail.labels[0].color, "#ECECEF");
        let states: Vec<_> = detail.reviewers.iter().map(|r| (r.name.as_str(), r.state)).collect();
        assert_eq!(states, [("bob", ReviewerState::Approved), ("carol", ReviewerState::Requested)]);
    }

    #[test]
    fn only_a_projects_own_branch_is_its_head() {
        let mr = |a, b| RestMr {
            state: "opened".into(),
            source_branch: "fix".into(),
            sha: None,
            project_id: a,
            source_project_id: b,
            squash_on_merge: None,
            squash: false,
        };
        assert_eq!(own_head(&mr(Some(1), Some(1))), Some("fix"));
        assert_eq!(own_head(&mr(Some(1), Some(2))), None);
        assert_eq!(own_head(&mr(Some(1), None)), None);
    }

    #[test]
    fn developer_access_can_merge() {
        assert_eq!(access_from(r#"{"permissions":{"project_access":null,"group_access":{"access_level":30}}}"#), Some(true));
        assert_eq!(access_from(r#"{"permissions":{"project_access":{"access_level":20},"group_access":null}}"#), Some(false));
        assert_eq!(access_from(r#"{"id":1}"#), None);
    }

    #[test]
    fn a_retried_job_is_no_failing_check() {
        // gitlab.com's gitlab-org/cli pipeline 20974, captured both ways: a
        // SUCCESS pipeline whose two flaky jobs passed on a retry.
        #[derive(Deserialize)]
        struct Pipeline {
            all: Nodes<RawJob>,
            latest: Nodes<RawJob>,
        }
        #[derive(Deserialize)]
        struct Found {
            pipeline: Pipeline,
        }
        let data: ProjectData<Found> = read_graphql(include_str!("fixtures/gitlab_retried_jobs.json")).unwrap();
        let pipeline = data.project.unwrap().pipeline;
        let failed = |jobs: Nodes<RawJob>| {
            let checks = checks_of(&project(), RawPipeline { status: Some("SUCCESS".into()), jobs: Some(jobs) });
            checks.iter().filter(|c| c.state == CheckState::Failure).count()
        };
        assert_eq!(failed(pipeline.all), 2, "every attempt, the retried ones included");
        assert_eq!(failed(pipeline.latest), 0);
        assert!(QUERY.contains("jobs(first:50,retried:false)"));
        assert!(QUERY_MARKS.contains("jobs(retried:false){count}"));
    }

    #[test]
    fn glab_is_pointed_only_at_a_host_it_is_signed_in_to() {
        let signed_in = ["gitlab.example.com".to_string()];
        assert_eq!(trusted("gitlab.example.com", &signed_in), Some("gitlab.example.com"));
        assert_eq!(trusted("GitLab.Example.com", &signed_in), Some("gitlab.example.com"), "glab's spelling goes to glab");
        // Named like GitLab, so read as one, but never handed the token.
        assert_eq!(trusted("gitlab.evil.io", &signed_in), None);
        assert_eq!(trusted("gitlab.com", &[]), None);
    }

    /// Avatars and job links come back host-relative, and a GitLab glab
    /// reaches over plain http is linked over http too, issue rows included.
    #[test]
    fn a_relative_link_takes_the_hosts_own_scheme() {
        let _held = hosts_held();
        let p = Project { host: "gitlab.plain-http.test".into(), path: "a/b".into() };
        assert_eq!(p.absolute("/uploads/1.png"), "https://gitlab.plain-http.test/uploads/1.png");
        let before = HOSTS.held.lock().unwrap().replace((
            Instant::now(),
            Hosts { read: true, http: vec!["gitlab.plain-http.test".into()], ..Default::default() },
        ));
        assert_eq!(p.absolute("/uploads/1.png"), "http://gitlab.plain-http.test/uploads/1.png");
        assert_eq!(p.absolute("https://cdn.test/1.png"), "https://cdn.test/1.png");
        *HOSTS.held.lock().unwrap() = before;
        assert_eq!(encode("acme/my app+x"), "acme%2Fmy%20app%2Bx");
    }

    /// The merge menu starts on the MR's own squash setting, so it travels on
    /// both the panel's read and the marks'.
    #[test]
    fn an_mrs_squash_setting_reaches_its_merge_menu() {
        assert!(QUERY.contains("squashOnMerge") && QUERY_MARKS.contains("squashOnMerge"));
        let mr = |json: &str| serde_json::from_str::<RawMr>(json).unwrap();
        let off = pull_request(&project(), mr(r#"{"iid":"2","squashOnMerge":false}"#));
        assert_eq!(off.squash_on_merge, Some(false));
        let on = pull_request(&project(), mr(r#"{"iid":"1","squashOnMerge":true}"#));
        assert_eq!(on.squash_on_merge, Some(true));
        let marks = read_marks(&project(), include_str!("fixtures/gitlab_marks.json")).unwrap();
        assert_eq!(marks[0].squash_on_merge, None, "a reply without the field reads as unknown");
    }

    #[test]
    fn a_cancelled_pipeline_is_no_green_light() {
        for stopped in ["FAILED", "CANCELED", "CANCELING"] {
            assert_eq!(checks_state(Some(stopped)), PrChecksState::Failing, "{stopped}");
            let (_, state) = merge_fields(Some("MERGEABLE"), false, pipeline_stopped(Some(stopped)));
            assert_eq!(state, "UNSTABLE", "{stopped} must not read as ready to merge");
        }
        assert_eq!(checks_state(Some("SUCCESS")), PrChecksState::Clear);
        assert_eq!(checks_state(Some("RUNNING")), PrChecksState::Running);
        assert!(!pipeline_stopped(Some("SUCCESS")) && !pipeline_stopped(None));
    }

    #[test]
    fn writes_ask_for_what_they_mean() {
        let p = project();
        let strs = |v: Vec<String>| v.join(" ");
        let merge_commit = r#"{"merge_method":"merge","squash_option":"default_off"}"#;
        let linear = r#"{"merge_method":"ff","squash_option":"never"}"#;
        let always = r#"{"merge_method":"merge","squash_option":"always"}"#;
        let calls = |method, settings, ticked| merge_calls(&p, 7, method, settings, ticked).map(|c| c.into_iter().map(strs).collect::<Vec<_>>());
        let merge = "-X PUT projects/acme%2Fplatform%2Fapp/merge_requests/7/merge";
        assert_eq!(calls(MergeMethod::Squash, merge_commit, false).unwrap(), [format!("{merge} -F squash=true")]);
        assert_eq!(calls(MergeMethod::Merge, merge_commit, false).unwrap(), [merge]);
        // A ticked squash wins over a merge that leaves it out, so it is
        // turned off on the MR first.
        assert_eq!(
            calls(MergeMethod::Merge, merge_commit, true).unwrap(),
            ["-X PUT projects/acme%2Fplatform%2Fapp/merge_requests/7 -F squash=false", merge]
        );
        // A merge that fails after that puts the MR's squash back on.
        let before = merge_calls(&p, 7, MergeMethod::Merge, merge_commit, true).unwrap();
        let undo: Vec<String> = undo_calls(&before[..1]).into_iter().map(strs).collect();
        assert_eq!(undo, ["-X PUT projects/acme%2Fplatform%2Fapp/merge_requests/7 -F squash=true"]);
        assert!(undo_calls(&[]).is_empty(), "nothing turned off, nothing to put back");
        assert!(calls(MergeMethod::Merge, always, true).unwrap_err().contains("always squashes"));
        assert!(calls(MergeMethod::Rebase, merge_commit, false).unwrap_err().contains("cannot rebase"));
        assert_eq!(calls(MergeMethod::Rebase, linear, false).unwrap(), [merge]);
        assert!(calls(MergeMethod::Squash, linear, false).unwrap_err().contains("does not allow squashing"));
        let dir = std::path::Path::new("/tmp/x");
        assert_eq!(
            clone_args(&p, dir),
            ["repo", "clone", "acme/platform/app", "/tmp/x", "--", "--progress"].map(std::ffi::OsString::from)
        );
        assert_eq!(branch_route(&p, "feat/a b"), "projects/acme%2Fplatform%2Fapp/repository/branches/feat%2Fa%20b");
        assert_eq!(strs(reopen_args(&p, 7)), "-X PUT projects/acme%2Fplatform%2Fapp/merge_requests/7 -f state_event=reopen");
        assert_eq!(
            graphql_args(MARK_READY, &[("path", "acme/platform/app"), ("iid", "7")])[3..],
            ["-f".to_string(), "path=acme/platform/app".into(), "-f".into(), "iid=7".into()]
        );
        assert!(MARK_READY.contains("draft:false"));
    }

    #[test]
    fn a_created_mr_url_names_its_project_and_number() {
        let url = "https://gitlab.example.com/acme/platform/app/-/merge_requests/1732";
        assert_eq!(mr_of_url(url), Some((project(), 1732)));
        assert_eq!(mr_of_url(&format!("{url}/diffs")), Some((project(), 1732)));
        assert_eq!(mr_of_url("https://gitlab.example.com/acme/app/-/merge_requests/new"), None);
        assert_eq!(mr_of_url("https://github.com/o/r/pull/7"), None);
    }

    /// A checkout's forge is held for the process, but not where nothing could
    /// be read yet: a remote added later must still be found.
    #[tokio::test]
    async fn a_checkout_with_no_remote_is_asked_again() {
        let dir = std::env::temp_dir().join(format!("dray-gitlabtest-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = dir.to_str().unwrap().to_string();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&dir).output().unwrap().status.success());
        // A read of glab's hosts with none listed, so no test runs the real glab:
        // the name alone says GitLab.
        let _held = hosts_held();
        HOSTS.set(Some(Hosts { read: true, ..Hosts::default() }));
        git(&["init", "-q", "."]);
        assert_eq!(project_of(&at).await, None);
        assert!(!FORGES.lock().unwrap().contains_key(&at), "no remote is no answer");
        git(&["remote", "add", "origin", "https://gitlab.example.com/acme/platform/app.git"]);
        assert_eq!(project_of(&at).await, Some(project()));
        assert_eq!(FORGES.lock().unwrap().get(&at).map(|f| f.project.clone()), Some(Some(project())));
        // A github.com remote beside it settles GitHub, and is held as such.
        let other = format!("{at}-gh");
        std::fs::create_dir_all(&other).unwrap();
        let git2 = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&other).output().unwrap().status.success());
        git2(&["init", "-q", "."]);
        git2(&["remote", "add", "origin", "https://gitlab.example.com/acme/app.git"]);
        git2(&["remote", "add", "gh", "https://github.com/acme/app.git"]);
        assert_eq!(project_of(&other).await, None);
        assert_eq!(FORGES.lock().unwrap().get(&other).map(|f| (f.project.clone(), f.until)), Some((None, None)));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    /// A miss on a host glab is not signed in to must not outlive the host
    /// list, or `glab auth login` changes nothing until a restart; and with no
    /// glab at all a miss is kept, or every poll runs `git remote` again.
    #[test]
    fn a_forge_miss_is_held_as_long_as_what_judged_it() {
        assert_eq!(keep(false, true, true), Some(Some(HOSTS_FOR)));
        assert_eq!(keep(true, true, true), Some(None));
        assert_eq!(keep(false, false, false), Some(None));
        assert_eq!(keep(true, false, false), Some(None));
        assert_eq!(keep(false, false, true), None, "a failed read is not kept");
        let stale = Forge { project: None, until: Some(Instant::now() - Duration::from_secs(1)) };
        assert!(!stale.current());
        assert!(Forge { project: None, until: None }.current());
    }

    /// No `approvalsLeft`: GitLab CE has no such field, and asking for it fails
    /// the whole query (measured on CE 19.6). Approvals owed are read off the
    /// merge status instead.
    #[test]
    fn approvals_are_read_without_a_paid_tier_field() {
        assert!(!QUERY.contains("approvalsLeft") && !QUERY_MARKS.contains("approvalsLeft"));
        let decide = |json: &str| serde_json::from_str::<RawMr>(json).unwrap().review_decision();
        assert_eq!(decide(r#"{"iid":"1","detailedMergeStatus":"NOT_APPROVED"}"#).as_deref(), Some("REVIEW_REQUIRED"));
        assert_eq!(decide(r#"{"iid":"1","detailedMergeStatus":"MERGEABLE","approved":true}"#).as_deref(), Some("APPROVED"));
        assert_eq!(decide(r#"{"iid":"1","detailedMergeStatus":"MERGEABLE"}"#), None);
        // A higher-ranked status hides NOT_APPROVED from detailedMergeStatus;
        // the checks still carry it.
        let hidden = r#"{"iid":"1","detailedMergeStatus":"CI_STILL_RUNNING","mergeabilityChecks":[{"identifier":"CI_MUST_PASS","status":"FAILED"},{"identifier":"NOT_APPROVED","status":"FAILED"}]}"#;
        assert_eq!(decide(hidden).as_deref(), Some("REVIEW_REQUIRED"));
        let met = r#"{"iid":"1","detailedMergeStatus":"CI_STILL_RUNNING","approved":true,"mergeabilityChecks":[{"identifier":"NOT_APPROVED","status":"SUCCESS"}]}"#;
        assert_eq!(decide(met).as_deref(), Some("APPROVED"));
        let changes = r#"{"iid":"1","approved":true,"reviewers":{"nodes":[{"mergeRequestInteraction":{"reviewState":"REQUESTED_CHANGES"}}]}}"#;
        assert_eq!(decide(changes).as_deref(), Some("CHANGES_REQUESTED"));
    }
}
