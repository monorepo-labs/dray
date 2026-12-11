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
    PrMarkState, PrReviewer, PullRequest, ReviewerState,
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

/// One GitLab project: the host it lives on and its full path, nested groups
/// and all.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Project {
    pub host: String,
    pub path: String,
}

impl Project {
    /// The `gitlab:` key that names it.
    pub fn key(&self) -> String {
        format!("{KEY_PREFIX}{}/{}", self.host, self.path)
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
    /// Whether `glab auth status` answered. A failed read knows no host, and
    /// is never taken as "this remote is not GitLab".
    read: bool,
}

static HOSTS: Mutex<Option<(Instant, Hosts)>> = Mutex::new(None);
static READING_HOSTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The held reading of `glab auth status`, while it still stands.
fn fresh_hosts() -> Option<Hosts> {
    let held = HOSTS.lock().unwrap();
    let (at, hosts) = held.as_ref()?;
    (at.elapsed() < if hosts.read { HOSTS_FOR } else { FAILED_HOSTS_FOR }).then(|| hosts.clone())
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
    if let Some(hosts) = fresh_hosts() {
        return hosts;
    }
    // One reading at a time: every poll landing on an empty cache would each
    // spawn `glab auth status --all`, which asks every host's API. Whoever
    // waited takes the reading the first one made.
    let _reading = READING_HOSTS.lock().await;
    if let Some(hosts) = fresh_hosts() {
        return hosts;
    }
    let Some(bin) = binpath::glab().await else { return Hosts::default() };
    let mut hosts = Hosts::default();
    // `--all`, or glab lists only the host its context picks: the cwd's
    // remote or an inherited `GITLAB_HOST`. Every other host then read as
    // logged out, and a self-hosted one as not GitLab at all. A glab from
    // before `--all` listed every host plainly, so it is asked that way.
    for all in [true, false] {
        let mut command = auth_status(&bin, all);
        // It reports to stderr, and exits non-zero when any one host fails,
        // which is the ordinary case beside an unused gitlab.com.
        let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(10), command.output()).await else { break };
        let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        if text.contains("unknown flag: --all") {
            continue;
        }
        hosts = Hosts { read: true, ..parse_auth_status(&text) };
        break;
    }
    *HOSTS.lock().unwrap() = Some((Instant::now(), hosts.clone()));
    hosts
}

/// `glab auth status` over every host glab has config for, from home with no
/// `GITLAB_HOST` inherited, either of which narrows it to one.
fn auth_status(bin: &std::path::Path, all: bool) -> Command {
    let mut command = Command::new(bin);
    command.args(["auth", "status"]).stdin(Stdio::null()).kill_on_drop(true);
    if all {
        command.arg("--all");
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
            current = (bare.contains(['.', ':']) && !bare.contains(char::is_whitespace)).then(|| bare.to_lowercase());
            if let Some(host) = &current {
                if !hosts.known.contains(host) {
                    hosts.known.push(host.clone());
                }
            }
            continue;
        }
        if let Some(host) = &current {
            if bare.contains("Logged in to ") && !hosts.signed_in.contains(host) {
                hosts.signed_in.push(host.clone());
            }
            if bare.contains("are made over http protocol") && !hosts.http.contains(host) {
                hosts.http.push(host.clone());
            }
        }
    }
    hosts
}

/// `http` for a host glab calls over plain http, else `https`, off the last
/// reading of `glab auth status`; a link GitLab answers host-relative takes it.
fn scheme(host: &str) -> &'static str {
    let http = HOSTS.lock().unwrap().as_ref().is_some_and(|(_, hosts)| hosts.http.iter().any(|h| h == host));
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
/// dropped: the host itself where glab knows it with no port, else the one
/// signed-in host of that name, else the one known host of that name. Two
/// ports on one name with nothing to choose between them is `None`.
fn glab_name(key_host: &str, hosts: &Hosts) -> Option<String> {
    if let Some(exact) = hosts.known.iter().find(|h| h.eq_ignore_ascii_case(key_host)) {
        return Some(exact.clone());
    }
    let only = |list: &[String]| match list.iter().filter(|h| same_host(key_host, h)).collect::<Vec<_>>()[..] {
        [one] => Some(one.clone()),
        _ => None,
    };
    only(&hosts.signed_in).or_else(|| only(&hosts.known))
}

/// The hosts glab is signed in to, for a GitLab issue named without one.
pub(crate) async fn signed_in_hosts() -> Vec<String> {
    hosts().await.signed_in
}

/// Whether glab may be pointed at `host`: only one it is signed in to.
///
/// A host's name comes from a remote or a prompt's tag, so anyone can write
/// one, and glab sends `GITLAB_TOKEN` to whatever `GITLAB_HOST` names, signed
/// in there or not. Measured against a local listener. So a host glab holds
/// no sign-in for is answered as logged out without glab ever reaching it.
fn trusted(host: &str, signed_in: &[String]) -> bool {
    signed_in.iter().any(|h| h.eq_ignore_ascii_case(host))
}

/// The environment every glab run gets: never a prompt, never an update
/// check. Not `NO_PROMPT`, which glab 1.116 answers with a deprecation line
/// on every call.
fn quiet(command: &mut Command) {
    command.env("GLAB_NO_PROMPT", "1").env("GLAB_CHECK_UPDATE", "false");
}

/// Forgets the hosts and every checkout's forge, for `recheck_gh`: a reader
/// pressing it has usually just installed glab or signed in.
pub fn forget() {
    *HOSTS.lock().unwrap() = None;
    FORGES.lock().unwrap().clear();
    NO_MERGE_CHECKS.lock().unwrap().clear();
    binpath::forget_glab();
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
    let bin = binpath::glab().await.ok_or(NO_CLI)?;
    gate(host).await?;
    let home = std::env::home_dir().ok_or("no home directory")?;
    let mut command = Command::new(bin);
    // The host rides `GITLAB_HOST`, never `--hostname`, which glab 1.116
    // refuses for a host with a port ("invalid hostname"): `localhost:8929`.
    command.args(["api"]).args(args).env("GITLAB_HOST", host).current_dir(home).stdin(Stdio::null()).kill_on_drop(true);
    // glab prompts where it cannot decide, and a prompt on a pipe nobody
    // reads is a call that never returns.
    quiet(&mut command);
    let out = command.output().await.map_err(|e| format!("could not run glab: {e}"))?;
    if !out.status.success() {
        let said = crate::git::stderr_or(&out, || "glab exited with an error".to_string());
        return Err(classify(host, said));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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
/// than telling a reader who is offline to log in.
async fn gate(host: &str) -> Result<(), String> {
    let hosts = hosts().await;
    match () {
        _ if trusted(host, &hosts.signed_in) => Ok(()),
        _ if !hosts.read => Err("Could not reach GitLab: `glab auth status` did not answer.".into()),
        _ => Err(format!("{LOGGED_OUT}{host}")),
    }
}

/// `glab repo clone` of `project` into `dir`, on glab's own protocol and
/// login; refused for a host glab is not signed in to, as [`api`] refuses.
pub(crate) async fn clone_command(project: &Project, dir: &std::path::Path) -> Result<Command, String> {
    let bin = binpath::glab().await.ok_or(NO_CLI)?;
    gate(&project.host).await?;
    let mut command = Command::new(bin);
    command.args(clone_args(project, dir)).env("GITLAB_HOST", &project.host);
    quiet(&mut command);
    Ok(command)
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
    let open = open.into_iter().map(|mr| {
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
    });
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
        assert_eq!(name(&["git.corp:8080", "git.corp:8443"], &["git.corp:8443"]).as_deref(), Some("git.corp:8443"));
        assert_eq!(name(&["git.corp:8443"], &[]).as_deref(), Some("git.corp:8443"), "the only one known");
        assert_eq!(name(&["git.corp:8080", "git.corp:8443"], &[]), None, "nothing to choose by");
        assert_eq!(name(&["git.corp:8080", "git.corp:8443"], &["git.corp:8080", "git.corp:8443"]), None);
        assert_eq!(name(&["other.corp"], &[]), None);
    }

    #[test]
    fn auth_status_asks_for_every_host() {
        let command = auth_status(std::path::Path::new("glab"), true);
        let std = command.as_std();
        assert_eq!(std.get_args().collect::<Vec<_>>(), ["auth", "status", "--all"]);
        let cleared: Vec<_> = std.get_envs().filter(|(_, v)| v.is_none()).map(|(k, _)| k.to_owned()).collect();
        assert!(cleared.iter().any(|k| k == "GITLAB_HOST"), "an inherited GITLAB_HOST narrows it to one host");
        assert!(std.get_current_dir().is_some(), "a cwd in a repo narrows it to that remote's host");
        assert!(!auth_status(std::path::Path::new("glab"), false).as_std().get_args().any(|a| a == "--all"));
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
        assert!(trusted("gitlab.example.com", &signed_in));
        assert!(trusted("GitLab.Example.com", &signed_in));
        // Named like GitLab, so read as one, but never handed the token.
        assert!(!trusted("gitlab.evil.io", &signed_in));
        assert!(!trusted("gitlab.com", &[]));
    }

    /// Avatars and job links come back host-relative, and a GitLab glab
    /// reaches over plain http is linked over http too, issue rows included.
    #[test]
    fn a_relative_link_takes_the_hosts_own_scheme() {
        let p = Project { host: "gitlab.plain-http.test".into(), path: "a/b".into() };
        assert_eq!(p.absolute("/uploads/1.png"), "https://gitlab.plain-http.test/uploads/1.png");
        let before = HOSTS.lock().unwrap().replace((
            Instant::now(),
            Hosts { read: true, http: vec!["gitlab.plain-http.test".into()], ..Default::default() },
        ));
        assert_eq!(p.absolute("/uploads/1.png"), "http://gitlab.plain-http.test/uploads/1.png");
        assert_eq!(p.absolute("https://cdn.test/1.png"), "https://cdn.test/1.png");
        *HOSTS.lock().unwrap() = before;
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
