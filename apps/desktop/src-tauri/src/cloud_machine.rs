//! Dray Cloud on the machine's side (#857): a `dray-serve` on the machine the
//! control plane started for one task, from any provider. It names its machine
//! and keeps it up while it works, and holds the task's GitHub token (#1792).

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Where the control plane leaves its address and this machine's secret, at
/// create.
const CLOUD_FILE: &str = "cloud.json";

const HEARTBEAT_EVERY: Duration = Duration::from_secs(60);

/// A token with less than this left is minted again rather than handed out,
/// so a push or a `gh` call never starts on one about to die.
const REFRESH_BEFORE: u64 = 10 * 60;

/// Where the `gh` shim goes, under the home.
const SHIM_DIR: &str = "bin";

/// The host every GitHub token is for. The helper answers nothing else.
const GITHUB: &str = "https://github.com";

/// Files a provider leaves its machine's id in, read where `BOAT_ID` is unset.
/// Instabox writes its sandbox's id there, bare, at every boot.
const ID_FILES: &[&str] = &["/etc/instabox/identity"];

/// Written into the home by a provider making a machine for one task, and the
/// opt-in for any provider to come (#1927): that machine's tasks branch in its
/// checkout, which holds the base's install and build a fresh worktree would
/// redo. Its contents are not read.
pub const TASK_MACHINE_FILE: &str = "task-machine.json";

/// Whether this server runs on a machine made for one task.
pub async fn is_task_machine() -> bool {
    let Ok(home) = crate::store::get_home_app_dir().await else {
        return false;
    };
    tokio::fs::try_exists(home.join(TASK_MACHINE_FILE)).await.unwrap_or(false)
}

/// Whether Dray made this machine to be thrown away: a task's, a base's or
/// the sign-ins sandbox, each of which has a [`CLOUD_FILE`] that names no bot.
/// Never the reader's own sandbox added as a server, which has none.
pub async fn is_throwaway() -> bool {
    let Ok(home) = crate::store::get_home_app_dir().await else {
        return false;
    };
    let cloud = tokio::fs::try_exists(home.join(CLOUD_FILE)).await.unwrap_or(false);
    is_task_machine().await || cloud && !is_bot_machine(&home).await
}

/// This machine's id, as its provider names it, or `None` off Dray Cloud.
/// `BOAT_ID` is set for a login alone, and the systemd unit that runs
/// `dray-serve` is not one, so it is read through a login shell, once, at
/// start — after the id files, which cost nothing.
pub async fn machine_id() -> Option<String> {
    if let Some(id) = std::env::var("BOAT_ID").ok().filter(|id| id_shaped(id)) {
        return Some(id);
    }
    if let Some(id) = id_from_files(ID_FILES).await {
        return Some(id);
    }
    // A login shell is how a boat sandbox's unit passes its id here. Windows
    // has no such shell, and waiting ten seconds for one to fail buys nothing.
    #[cfg(not(unix))]
    return None;

    #[cfg(unix)]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        // Behind a marker, since an rc file is free to print on its own.
        let run = tokio::process::Command::new(shell)
            .args(["-l", "-c", "echo __DRAY_BOAT__; printenv BOAT_ID"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .output();
        let out = tokio::time::timeout(Duration::from_secs(10), run).await.ok()?.ok()?;
        let out = String::from_utf8(out.stdout).ok()?;
        let id = out.rsplit_once("__DRAY_BOAT__\n")?.1.trim();
        id_shaped(id).then(|| id.to_string())
    }
}

/// The first of `paths` holding an id alone.
async fn id_from_files(paths: &[impl AsRef<Path>]) -> Option<String> {
    for path in paths {
        if let Ok(text) = tokio::fs::read_to_string(path).await {
            let id = text.trim();
            if id_shaped(id) {
                return Some(id.to_string());
            }
        }
    }
    None
}

/// Any provider's id shape: letters, digits, `_` and `-`, starting with a
/// letter or digit. Checked because the value lands in a request; the control
/// plane's provider checks its own shape again.
fn id_shaped(id: &str) -> bool {
    id.len() <= 64
        && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Deserialize)]
struct CloudFile {
    url: String,
    secret: String,
    /// `task`, one task's machine bound to its repo, or `bot`, a bot's own,
    /// which asks a token per repo. Absent from a control plane before bots.
    #[serde(default)]
    kind: Option<String>,
    /// Present where the control plane bound this machine to a repo, or knows
    /// whom a bot's commits name.
    #[serde(default)]
    github: Option<GithubGrant>,
    /// Dray Cloud's id for this machine's row, named in [`wake_route`].
    /// Absent from a control plane before #1977.
    #[serde(default)]
    machine: Option<String>,
}

impl CloudFile {
    fn is_bot(&self) -> bool {
        self.kind.as_deref() == Some("bot")
    }
}

#[derive(Deserialize)]
struct GithubGrant {
    /// Signed by the control plane; traded for a token, never sent to GitHub.
    /// None on a bot's machine, whose tokens are asked per repo.
    #[serde(default)]
    grant: Option<String>,
    #[serde(default)]
    author: Option<Author>,
}

/// Whom commits made here name: the user, by GitHub's noreply address.
#[derive(Deserialize)]
#[cfg_attr(not(unix), allow(dead_code))]
struct Author {
    name: String,
    email: String,
}

fn read_cloud_file(text: &str) -> Result<CloudFile> {
    serde_json::from_str(text).context("cloud.json is not {url, secret}")
}

/// A token in this process's memory. Never written anywhere: a machine's disk
/// outlives its task, archived whole once it has slept for days.
struct Held {
    token: String,
    expires_at: u64,
}

static HELD: tokio::sync::Mutex<Option<Held>> = tokio::sync::Mutex::const_new(None);

fn now_unix() -> u64 {
    // Wall clock, not `Instant`: a machine asleep for an hour must count it.
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// This machine's GitHub token and its expiry in unix seconds, minted by the
/// control plane where the one held has under ten minutes left. A task's
/// machine has one, for its repo, and `repo` is not read; a bot's asks one
/// per repo, so `repo` names it.
pub async fn github_token(repo: Option<String>) -> Result<(String, u64)> {
    let home = crate::store::get_home_app_dir().await?;
    let bot = is_bot_machine(&home).await;
    if !bot {
        return token_in(&home, &HELD, now_unix()).await;
    }
    let Some(repo) = repo else {
        bail!("a bot's machine has a GitHub token per repo: run this inside the repo's checkout, or name it with --repo");
    };
    let sandbox = machine_id().await.context("this machine doesn't know its own id")?;
    repo_token_in(&home, &REPO_HELD, now_unix(), &sandbox, &repo).await
}

/// A bot machine's tokens, one per repo, in memory alone as a task's is.
static REPO_HELD: tokio::sync::Mutex<std::collections::BTreeMap<String, Held>> =
    tokio::sync::Mutex::const_new(std::collections::BTreeMap::new());

/// A bot machine's token for `repo`, asked of the control plane with the
/// machine's own secret where the one held has under ten minutes left.
async fn repo_token_in(
    home: &Path,
    held: &tokio::sync::Mutex<std::collections::BTreeMap<String, Held>>,
    now: u64,
    sandbox: &str,
    repo: &str,
) -> Result<(String, u64)> {
    let key = repo.to_ascii_lowercase();
    let mut held = held.lock().await;
    if let Some(h) = held.get(&key).filter(|h| h.expires_at > now + REFRESH_BEFORE) {
        return Ok((h.token.clone(), h.expires_at));
    }
    let text = tokio::fs::read_to_string(home.join(CLOUD_FILE)).await.context("this machine is not on Dray Cloud")?;
    let cloud = read_cloud_file(&text)?;
    let url = format!("{}/github/repo-token", cloud.url.trim_end_matches('/'));
    let answer = crate::http()
        .post(&url)
        .bearer_auth(cloud.secret.trim())
        .json(&serde_json::json!({ "sandbox": sandbox, "repo": repo }))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .with_context(|| format!("could not reach {url}"))?;
    let status = answer.status();
    let body: serde_json::Value = answer.json().await.unwrap_or_default();
    if !status.is_success() {
        match body["message"].as_str() {
            Some(message) => bail!("Dray Cloud refused a GitHub token: {message}"),
            None => bail!("Dray Cloud refused a GitHub token ({status})"),
        }
    }
    let (Some(token), Some(expires_at)) = (body["token"].as_str(), body["expiresAt"].as_u64()) else {
        bail!("Dray Cloud answered a GitHub token in a shape this build can't read");
    };
    held.insert(key, Held { token: token.to_string(), expires_at });
    Ok((token.to_string(), expires_at))
}

/// [`github_token`] against a given home and cache. The lock is held across
/// the mint, so callers arriving together share one.
async fn token_in(home: &Path, held: &tokio::sync::Mutex<Option<Held>>, now: u64) -> Result<(String, u64)> {
    let mut held = held.lock().await;
    if let Some(h) = held.as_ref().filter(|h| h.expires_at > now + REFRESH_BEFORE) {
        return Ok((h.token.clone(), h.expires_at));
    }
    let text = tokio::fs::read_to_string(home.join(CLOUD_FILE))
        .await
        .map_err(|_| anyhow::anyhow!("this machine is not on Dray Cloud, so it has no GitHub token"))?;
    let cloud = read_cloud_file(&text)?;
    let Some(grant) = cloud.github.and_then(|g| g.grant) else {
        bail!("Dray Cloud started this machine with no repo, so it has no GitHub token");
    };
    let url = format!("{}/github/token", cloud.url.trim_end_matches('/'));
    let answer = crate::http()
        .post(&url)
        .bearer_auth(grant.trim())
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .with_context(|| format!("could not reach {url}"))?;
    let status = answer.status();
    let body: serde_json::Value = answer.json().await.unwrap_or_default();
    if !status.is_success() {
        // The control plane words a refusal for the user; pass it on whole.
        match body["message"].as_str() {
            Some(message) => bail!("Dray Cloud refused a GitHub token: {message}"),
            None => bail!("Dray Cloud refused a GitHub token ({status})"),
        }
    }
    let (Some(token), Some(expires_at)) = (body["token"].as_str(), body["expiresAt"].as_u64()) else {
        bail!("Dray Cloud answered a GitHub token in a shape this build can't read");
    };
    *held = Some(Held { token: token.to_string(), expires_at });
    Ok((token.to_string(), expires_at))
}

/// Points git and `gh` at this machine's GitHub token, for this process and
/// every child: a git credential helper and a `gh` shim, both asking the
/// server through `dray github`, and the user's name on commits. Nothing
/// written holds the token. Runs before the runtime's threads, which must not
/// see the environment move, and does nothing off Dray Cloud.
#[cfg(unix)]
pub fn prepare_github() {
    let Some(home) = crate::store::home_override().or_else(|| std::env::home_dir().map(|h| h.join(".dray"))) else {
        return;
    };
    // A task's machine whose create wrote no grant: git and `gh` keep their
    // own ways. A bot's machine asks per repo, grant or none.
    let Some(cloud) = std::fs::read_to_string(home.join(CLOUD_FILE)).ok().and_then(|t| read_cloud_file(&t).ok()) else {
        return;
    };
    let author = cloud.github.as_ref().and_then(|g| g.author.as_ref());
    if !cloud.is_bot() && cloud.github.as_ref().is_none_or(|g| g.grant.is_none()) {
        return;
    }
    // The CLI installs beside `dray-serve`; a bare name leans on a PATH a
    // systemd unit may not have.
    let dray = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("dray"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("dray"));
    let bin = home.join(SHIM_DIR);
    if let Err(e) = write_shim(&bin, &dray) {
        eprintln!("[cloud] could not write the gh shim: {e:#}");
    } else {
        // First, so `binpath::gh` and every agent's shell find the shim.
        let path = std::env::var_os("PATH").unwrap_or_default();
        let joined = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&path)));
        if let Ok(joined) = joined {
            std::env::set_var("PATH", joined);
        }
    }
    let existing = std::env::var("GIT_CONFIG_COUNT").ok();
    for (key, value) in git_env(existing.as_deref(), &dray, author, cloud.is_bot()) {
        std::env::set_var(key, value);
    }
}

#[cfg(unix)]
fn write_shim(bin: &Path, dray: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(bin)?;
    let path = bin.join("gh");
    let staged = bin.join(".gh.tmp");
    std::fs::write(&staged, gh_shim(dray))?;
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
    std::fs::rename(&staged, &path)?;
    Ok(())
}

#[cfg(unix)]
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The `gh` on PATH ahead of the real one: it asks the server for the token,
/// hands it to that one run as `GH_TOKEN`, and execs the next `gh` on PATH.
/// A `GH_TOKEN` the caller set wins.
#[cfg(unix)]
fn gh_shim(dray: &Path) -> String {
    format!(
        r#"#!/bin/sh
# Dray Cloud's gh (#1792): the real gh with this machine's GitHub token for
# this run alone. Written by dray-serve; the token is never on disk.
here=$(cd "$(dirname "$0")" && pwd -P)
# The repo, for a bot's machine, whose tokens are per repo: -R/--repo where
# given, else this checkout's origin. A task's machine has one token and
# ignores it.
repo=""
prev=""
for arg in "$@"; do
  case "$prev" in -R|--repo) repo="$arg" ;; esac
  case "$arg" in --repo=*) repo="${{arg#--repo=}}" ;; esac
  prev="$arg"
done
if [ -z "$repo" ]; then
  repo=$(git remote get-url origin 2>/dev/null | sed -n 's#^.*github\.com[:/]\([^/]*/[^/]*\)$#\1#p' | sed 's/\.git$//')
fi
if [ -z "$GH_TOKEN" ] && token=$({dray} github token ${{repo:+--repo "$repo"}}); then
  export GH_TOKEN="$token"
fi
IFS=:
for dir in $PATH; do
  [ -n "$dir" ] && [ -x "$dir/gh" ] || continue
  [ "$(cd "$dir" 2>/dev/null && pwd -P)" = "$here" ] && continue
  unset IFS
  exec "$dir/gh" "$@"
done
echo "gh: not installed" >&2
exit 127
"#,
        dray = sh_quote(&dray.to_string_lossy()),
    )
}

/// Git config as environment (`GIT_CONFIG_COUNT`), after any the caller set:
/// a credential helper for github.com alone, with the list emptied first so a
/// helper from a config file can't answer ahead of it, and the commit author.
/// A bot's machine adds `gh`'s own login after it, for a repo the Dray
/// GitHub App doesn't cover: the user signs `gh` in on the machine.
#[cfg(unix)]
fn git_env(existing: Option<&str>, dray: &Path, author: Option<&Author>, bot: bool) -> Vec<(String, String)> {
    let start: usize = existing.and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    let helper = format!("credential.{GITHUB}.helper");
    let mut entries = vec![
        (helper.clone(), String::new()),
        (helper.clone(), format!("!{} github credential", sh_quote(&dray.to_string_lossy()))),
        // The repo's path reaches the helper too: a bot's machine has a token
        // per repo.
        (format!("credential.{GITHUB}.useHttpPath"), "true".into()),
    ];
    if bot {
        entries.insert(2, (helper, "!gh auth git-credential".into()));
    }
    if let Some(author) = author {
        entries.push(("user.name".into(), author.name.clone()));
        entries.push(("user.email".into(), author.email.clone()));
    }
    let mut env = Vec::new();
    for (i, (key, value)) in entries.iter().enumerate() {
        env.push((format!("GIT_CONFIG_KEY_{}", start + i), key.clone()));
        env.push((format!("GIT_CONFIG_VALUE_{}", start + i), value.clone()));
    }
    env.push(("GIT_CONFIG_COUNT".into(), (start + entries.len()).to_string()));
    env
}

/// [`machine_id`], looked up once per process: the heartbeat and every
/// welcome on a cloud machine share the one answer.
static MACHINE: tokio::sync::OnceCell<Option<String>> = tokio::sync::OnceCell::const_new();

pub async fn this_machine() -> Option<String> {
    MACHINE.get_or_init(machine_id).await.clone()
}

/// How a client holding this server's token wakes the machine once it is
/// paused: a POST to `url` naming `machine` (Dray Cloud's row, which outlives
/// an archive) and `sandbox` (the provider's, for a `cloud.json` from before
/// `machine`), the serve token as bearer. A phone has no Dray sign-in to ask
/// the control plane with, only this token, so it keeps this from a welcome
/// while the machine is up. `None` off Dray Cloud. A welcome on a cloud
/// machine waits for the id rather than going out without it, since a
/// connect right after a wake lands while it is still being read.
pub async fn wake_route(home: &Path) -> Option<serde_json::Value> {
    let cloud = read_cloud_file(&tokio::fs::read_to_string(home.join(CLOUD_FILE)).await.ok()?).ok()?;
    route_for(&cloud, this_machine().await)
}

fn route_for(cloud: &CloudFile, sandbox: Option<String>) -> Option<serde_json::Value> {
    if cloud.machine.is_none() && sandbox.is_none() {
        return None;
    }
    let url = format!("{}/resume", cloud.url.trim_end_matches('/'));
    Some(serde_json::json!({ "url": url, "machine": cloud.machine, "sandbox": sandbox }))
}

/// Opens a login keyring with no password on a sandbox, where nobody is there
/// to answer a keyring's prompt ([keyring.sh]). Every sandbox Dray makes
/// carries `cloud.json`.
#[cfg(target_os = "linux")]
pub async fn open_keyring(home: &Path) {
    if !tokio::fs::try_exists(home.join(CLOUD_FILE)).await.unwrap_or(false) {
        return;
    }
    let run = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(include_str!("keyring.sh"))
        .env("DRAY_KEYRING_PY", include_str!("keyring.py"))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(15), run).await {
        Ok(Ok(out)) if out.status.success() => {}
        Ok(Ok(out)) => eprintln!("[keyring] {}", String::from_utf8_lossy(&out.stderr).trim()),
        Ok(Err(e)) => eprintln!("[keyring] {e}"),
        Err(_) => eprintln!("[keyring] took over 15s"),
    }
}

/// Writes the login keyring to `.config/dray/keyring.json` on a sandbox, which
/// keyring.sh loads at each start: it makes the keyring anew every boot, and
/// omp's store is sealed with a key kept there.
#[cfg(target_os = "linux")]
pub async fn keep_keyring(home: &Path) {
    if !tokio::fs::try_exists(home.join(CLOUD_FILE)).await.unwrap_or(false) {
        return;
    }
    let Some(user) = std::env::home_dir() else { return };
    let run = tokio::process::Command::new("python3")
        .arg("-c")
        .arg(include_str!("keyring.py"))
        .arg("dump")
        .arg(user.join(".config/dray/keyring.json"))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(15), run).await {
        Ok(Ok(out)) if out.status.success() => {}
        Ok(Ok(out)) => eprintln!("[keyring] {}", String::from_utf8_lossy(&out.stderr).trim()),
        Ok(Err(e)) => eprintln!("[keyring] {e}"),
        Err(_) => eprintln!("[keyring] took over 15s"),
    }
}

/// Whether the control plane made this machine for a user's bots, read off
/// `cloud.json` now, since one written after start counts.
pub async fn is_bot_machine(home: &Path) -> bool {
    tokio::fs::read_to_string(home.join(CLOUD_FILE)).await.ok().and_then(|t| read_cloud_file(&t).ok()).is_some_and(|c| c.is_bot())
}

/// Tells the control plane, every minute, whether this machine is working, so
/// a busy one keeps pushing its auto-stop out, with the idle report behind
/// that answer (#1800). An answer naming sessions to archive is the control
/// plane about to pause the machine: each goes to R2, then [`ARCHIVED`] says
/// which made it. Runs for the life of the server; `cloud.json` is read per
/// beat, so one written after start counts.
pub async fn heartbeat(home: PathBuf, sandbox: String) {
    let mut every = tokio::time::interval(HEARTBEAT_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Said once per change, not once a minute.
    let mut last = String::new();
    loop {
        every.tick().await;
        let report = crate::idle::report().await;
        let said = match beat(&home, &sandbox, &report, &live_sessions().await, crate::routines::next_due().await).await {
            Ok(None) => continue,
            Ok(Some(Answer { archive })) if archive.is_empty() => "ok".to_string(),
            Ok(Some(Answer { archive })) => match archive_all(&home, &sandbox, archive).await {
                Ok(()) => "archived".to_string(),
                Err(e) => format!("archive: {e:#}"),
            },
            Err(e) => format!("{e:#}"),
        };
        if said != last {
            eprintln!("[cloud] heartbeat: {said}");
            last = said;
        }
    }
}

/// What a beat can be answered with besides 204.
#[derive(Deserialize, Default, Debug, PartialEq)]
struct Answer {
    /// Session id to a presigned PUT URL for its archive.
    #[serde(default)]
    archive: std::collections::BTreeMap<String, String>,
}

/// Where a machine reports the archives it uploaded, under `cloud.json`'s url.
const ARCHIVED: &str = "archived";

/// The sessions this machine would have to hand on: every one not settled.
async fn live_sessions() -> Vec<String> {
    crate::store::read_index()
        .await
        .map(|items| items.into_iter().filter(|i| !i.archived).map(|i| i.session_id).collect())
        .unwrap_or_default()
}

/// One `POST <url>/heartbeat`. `Ok(None)` where this home has no `cloud.json`.
/// `busy` stays beside the report for a control plane that reads only it.
async fn beat(
    home: &Path,
    sandbox: &str,
    report: &crate::idle::IdleReport,
    sessions: &[String],
    next_routine: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Option<Answer>> {
    let Ok(text) = tokio::fs::read_to_string(home.join(CLOUD_FILE)).await else {
        return Ok(None);
    };
    let cloud = read_cloud_file(&text)?;
    let url = format!("{}/heartbeat", cloud.url.trim_end_matches('/'));
    let answer = crate::http()
        .post(&url)
        .bearer_auth(cloud.secret.trim())
        .json(&serde_json::json!({
            "sandbox": sandbox,
            "busy": !report.idle,
            "idle": report,
            "sessions": sessions,
            "disk": disk(home),
            "nextRoutineAt": next_routine.map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
        }))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .with_context(|| format!("could not reach {url}"))?;
    if !answer.status().is_success() {
        anyhow::bail!("{url} answered {}", answer.status());
    }
    // A 204, or a body this build can't read, is a plain "carry on".
    Ok(Some(answer.json::<Answer>().await.unwrap_or_default()))
}

/// How full the disk holding `home` is, which the control plane grows past
/// 90%: `{usedBytes, totalBytes}`, or null where it can't be read.
fn disk(home: &Path) -> serde_json::Value {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(path) = std::ffi::CString::new(home.as_os_str().as_bytes()) else { return serde_json::Value::Null };
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `path` is a valid C string and `st` a zeroed statvfs to fill.
        if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
            return serde_json::Value::Null;
        }
        let block = st.f_frsize as u64;
        let total = st.f_blocks as u64 * block;
        let free = st.f_bfree as u64 * block;
        serde_json::json!({ "usedBytes": total.saturating_sub(free), "totalBytes": total })
    }
    #[cfg(not(unix))]
    {
        let _ = home;
        serde_json::Value::Null
    }
}

/// Session ids land in file names and URLs.
fn session_shaped(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Archives each session to a file under the home, uploads it to its URL and
/// deletes the file, then tells the control plane which made it and whether the
/// machine is still idle: a message sent meanwhile keeps it awake.
async fn archive_all(home: &Path, sandbox: &str, urls: std::collections::BTreeMap<String, String>) -> Result<()> {
    let dir = home.join("cloud-archive");
    tokio::fs::create_dir_all(&dir).await?;
    let mut archived = Vec::new();
    let mut failed = Vec::new();
    for (session, url) in urls {
        if !session_shaped(&session) {
            continue;
        }
        let path = dir.join(format!("{session}.tar.gz"));
        let done = async {
            crate::archive::archive_session(session.clone(), path.to_string_lossy().into_owned())
                .await
                .map_err(anyhow::Error::from)?;
            upload(&path, &url).await
        }
        .await;
        let _ = tokio::fs::remove_file(&path).await;
        match done {
            Ok(()) => archived.push(session),
            Err(e) => failed.push(serde_json::json!({ "session": session, "error": format!("{e:#}") })),
        }
    }
    let text = tokio::fs::read_to_string(home.join(CLOUD_FILE)).await?;
    let cloud = read_cloud_file(&text)?;
    let url = format!("{}/{ARCHIVED}", cloud.url.trim_end_matches('/'));
    let report = crate::idle::report().await;
    let answer = crate::http()
        .post(&url)
        .bearer_auth(cloud.secret.trim())
        .json(&serde_json::json!({ "sandbox": sandbox, "archived": archived, "failed": failed, "idle": report }))
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .with_context(|| format!("could not reach {url}"))?;
    if !answer.status().is_success() {
        bail!("{url} answered {}", answer.status());
    }
    if let Some(first) = failed.first() {
        bail!("{} of the sessions did not archive: {}", failed.len(), first["error"]);
    }
    Ok(())
}

/// PUTs a file to a presigned URL. S3 wants the length up front, so the file
/// streams with it rather than chunked.
async fn upload(path: &Path, url: &str) -> Result<()> {
    let file = tokio::fs::File::open(path).await?;
    let len = file.metadata().await?.len();
    let answer = crate::http()
        .put(url)
        .header(reqwest::header::CONTENT_LENGTH, len)
        .body(reqwest::Body::from(file))
        .timeout(Duration::from_secs(30 * 60))
        .send()
        .await
        .context("could not reach the archive store")?;
    if !answer.status().is_success() {
        bail!("the archive store answered {}", answer.status());
    }
    Ok(())
}

/// Where the control plane leaves a restore at create: the sessions a new
/// machine takes back from R2 before its server answers anyone.
const RESTORE_FILE: &str = "cloud-restore.json";

#[derive(Deserialize)]
struct RestoreFile {
    sessions: Vec<RestoreOne>,
}

#[derive(Deserialize)]
struct RestoreOne {
    id: String,
    /// A presigned GET for the session's archive.
    url: String,
}

/// Restores what [`RESTORE_FILE`] names, before the server binds, so a client
/// that connects finds the sessions already there. Done or failed, the file
/// goes: a restore that fails at every start would keep the machine from ever
/// answering. A session already here was restored by an earlier start.
pub async fn restore_pending(home: &Path, sink: crate::sink::Sink) {
    let path = home.join(RESTORE_FILE);
    let Ok(text) = tokio::fs::read_to_string(&path).await else { return };
    let restore = match serde_json::from_str::<RestoreFile>(&text) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[cloud] {RESTORE_FILE} is unreadable: {e}");
            let _ = tokio::fs::remove_file(&path).await;
            return;
        }
    };
    let dir = home.join("cloud-archive");
    let _ = tokio::fs::create_dir_all(&dir).await;
    for one in restore.sessions {
        if !session_shaped(&one.id) {
            continue;
        }
        if crate::store::get_session_index_item(&one.id).await.ok().flatten().is_some() {
            continue;
        }
        let file = dir.join(format!("{}.tar.gz", one.id));
        let done = async {
            download(&one.url, &file).await?;
            crate::archive::restore_session(file.to_string_lossy().into_owned(), None, sink.clone())
                .await
                .map_err(anyhow::Error::from)
        };
        match tokio::time::timeout(Duration::from_secs(10 * 60), done).await {
            Ok(Ok(item)) => eprintln!("[cloud] restored {} into {}", item.session_id, item.cwd),
            Ok(Err(e)) => eprintln!("[cloud] could not restore {}: {e:#}", one.id),
            Err(_) => eprintln!("[cloud] restoring {} took over ten minutes", one.id),
        }
        let _ = tokio::fs::remove_file(&file).await;
    }
    let _ = tokio::fs::remove_file(&path).await;
}

async fn download(url: &str, to: &Path) -> Result<()> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;
    let answer = crate::http().get(url).send().await.context("could not reach the archive store")?;
    if !answer.status().is_success() {
        bail!("the archive store answered {}", answer.status());
    }
    let mut out = tokio::fs::File::create(to).await?;
    let mut body = answer.bytes_stream();
    while let Some(chunk) = body.next().await {
        out.write_all(&chunk.context("the archive download broke off")?).await?;
    }
    out.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dray-cloud-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(dir.join("sessions")).unwrap();
        dir
    }

    /// A phone keeps this from a welcome and posts to it once the machine is paused.
    #[tokio::test]
    async fn a_cloud_machine_names_its_wake_route() {
        assert!(wake_route(&temp_home()).await.is_none(), "no cloud.json, no route");
        let file = |machine: &str| {
            read_cloud_file(&format!(r#"{{"url":"https://drayhq.com/api/cloud/","secret":"s","kind":"bot"{machine}}}"#)).unwrap()
        };
        assert_eq!(
            route_for(&file(r#","machine":"row-1""#), Some("ib_rig".into())),
            Some(serde_json::json!({ "url": "https://drayhq.com/api/cloud/resume", "machine": "row-1", "sandbox": "ib_rig" })),
        );
        // A control plane from before `machine` still gets a route, by the provider's id.
        assert_eq!(
            route_for(&file(""), Some("ib_rig".into())),
            Some(serde_json::json!({ "url": "https://drayhq.com/api/cloud/resume", "machine": null, "sandbox": "ib_rig" })),
        );
        assert_eq!(route_for(&file(""), None), None, "nothing to name it by");
    }

    #[test]
    fn only_an_id_shaped_value_is_taken() {
        for good in ["bx_23456789", "m_agrdvgkekef5yxl6jwxwmnvbim", "box-1"] {
            assert!(id_shaped(good), "{good:?}");
        }
        for bad in ["", "_x", "-x", "bx_23 456", "bx_../x", "a/b", "m_x\nm_y", &format!("bx_{}", "a".repeat(80))] {
            assert!(!id_shaped(bad), "{bad:?}");
        }
    }

    /// Instabox's `/etc/instabox/identity` as captured: the id and a newline.
    #[tokio::test]
    async fn an_id_file_names_the_machine() {
        let dir = temp_home();
        let (missing, junk, identity) = (dir.join("none"), dir.join("junk"), dir.join("identity"));
        std::fs::write(&junk, "not an id\n").unwrap();
        std::fs::write(&identity, "m_agrdvgkekef5yxl6jwxwmnvbim\n").unwrap();
        assert_eq!(id_from_files(&[&missing, &junk, &identity]).await.as_deref(), Some("m_agrdvgkekef5yxl6jwxwmnvbim"));
        assert_eq!(id_from_files(&[&missing, &junk]).await, None);
    }

    fn report(busy: bool) -> crate::idle::IdleReport {
        crate::idle::IdleReport {
            idle: !busy,
            idle_seconds: if busy { 0 } else { 120 },
            last_activity_at: "2026-12-03T10:00:00Z".into(),
            busy: if busy {
                vec![crate::idle::Busy::Turn { session_id: Some("s1".into()), waiting: false }]
            } else {
                Vec::new()
            },
            last: Default::default(),
            pause_after: None,
        }
    }

    /// The heartbeat as a control plane receives it, off a local listener.
    #[tokio::test]
    async fn a_beat_posts_the_sandbox_and_whether_it_is_busy() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let home = temp_home();
        assert!(beat(&home, "bx_23456789", &report(true), &[], None).await.unwrap().is_none(), "no cloud.json, no beat");

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        std::fs::write(
            home.join(CLOUD_FILE),
            format!(r#"{{"url":"http://127.0.0.1:{port}/api/cloud/","secret":"machine-secret"}}"#),
        )
        .unwrap();
        let received = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buf = [0; 4096];
            // Head, then as much body as it says: the report nests objects,
            // so a chunk ending in `}` is not the end.
            let whole = |r: &[u8]| {
                let text = String::from_utf8_lossy(r);
                let Some((head, body)) = text.split_once("\r\n\r\n") else { return false };
                let len = head
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_string()))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                body.len() >= len
            };
            while !whole(&request) {
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0, "closed early");
                request.extend_from_slice(&buf[..n]);
            }
            socket.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").await.unwrap();
            String::from_utf8(request).unwrap()
        });

        let sessions = vec!["s1".to_string()];
        let next = "2026-12-03T10:05:00Z".parse().unwrap();
        assert_eq!(beat(&home, "bx_23456789", &report(true), &sessions, Some(next)).await.unwrap(), Some(Answer::default()));
        let request = received.await.unwrap();
        let (head, body) = request.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("POST /api/cloud/heartbeat HTTP/1.1\r\n"), "{head}");
        assert!(head.to_ascii_lowercase().contains("authorization: bearer machine-secret\r\n"), "{head}");
        let mut body = serde_json::from_str::<serde_json::Value>(body).unwrap();
        // The home's own disk, whatever it holds: read, never null on unix.
        let disk = body.as_object_mut().unwrap().remove("disk").unwrap();
        assert!(disk["totalBytes"].as_u64().unwrap() > 0 && disk["usedBytes"].as_u64().unwrap() <= disk["totalBytes"].as_u64().unwrap(), "{disk}");
        assert_eq!(
            body,
            serde_json::json!({
                "sandbox": "bx_23456789",
                "busy": true,
                "idle": {
                    "idle": false,
                    "idleSeconds": 0,
                    "lastActivityAt": "2026-12-03T10:00:00Z",
                    "busy": [{ "kind": "turn", "sessionId": "s1", "waiting": false }],
                    "last": { "agent": null, "terminal": null, "browser": null, "typing": null, "woken": null },
                },
                "sessions": ["s1"],
                "nextRoutineAt": "2026-12-03T10:05:00Z",
            })
        );
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[tokio::test]
    async fn a_refused_beat_says_so() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let home = temp_home();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        std::fs::write(home.join(CLOUD_FILE), format!(r#"{{"url":"http://127.0.0.1:{port}","secret":"wrong"}}"#)).unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.read(&mut [0; 4096]).await;
            socket.write_all(b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\n\r\n").await.unwrap();
        });
        let err = beat(&home, "bx_23456789", &report(false), &[], None).await.unwrap_err();
        assert!(err.to_string().contains("401"), "{err:#}");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// A control plane answering each request with the next of `answers`,
    /// recording the bearer and path of each.
    async fn fake_plane(answers: Vec<(u16, &'static str)>) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            for (status, body) in answers {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut head = Vec::new();
                let mut buf = [0; 4096];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = socket.read(&mut buf).await.unwrap();
                    head.extend_from_slice(&buf[..n]);
                }
                let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
                let line = head.lines().next().unwrap_or_default().to_string();
                let auth = head.lines().find_map(|l| l.strip_prefix("authorization: ")).unwrap_or_default().to_string();
                log.lock().unwrap().push(format!("{line} | {auth}"));
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        (port, seen)
    }

    fn cloud_file(home: &Path, port: u16, github: bool) {
        let grant = if github { r#","github":{"grant":"dgg1.abc.def","author":{"name":"octo","email":"42+octo@users.noreply.github.com"}}"# } else { "" };
        std::fs::write(
            home.join(CLOUD_FILE),
            format!(r#"{{"url":"http://127.0.0.1:{port}/api/cloud","secret":"machine-secret"{grant}}}"#),
        )
        .unwrap();
    }

    /// A bot's machine: no grant, a token asked per repo with the machine's
    /// own secret, and one held per repo.
    #[tokio::test]
    async fn a_bot_machine_asks_a_token_per_repo() {
        let home = temp_home();
        let (port, seen) = fake_plane(vec![
            (200, r#"{"token":"ghs_app","expiresAt":10000,"repo":"acme/app"}"#),
            (200, r#"{"token":"ghs_web","expiresAt":10000,"repo":"acme/web"}"#),
        ])
        .await;
        std::fs::write(
            home.join(CLOUD_FILE),
            format!(r#"{{"url":"http://127.0.0.1:{port}/api/cloud","secret":"machine-secret","kind":"bot"}}"#),
        )
        .unwrap();
        let held = tokio::sync::Mutex::const_new(std::collections::BTreeMap::new());
        assert_eq!(repo_token_in(&home, &held, 1000, "m_x", "acme/app").await.unwrap().0, "ghs_app");
        assert_eq!(repo_token_in(&home, &held, 1000, "m_x", "Acme/App").await.unwrap().0, "ghs_app", "held, by repo");
        assert_eq!(repo_token_in(&home, &held, 1000, "m_x", "acme/web").await.unwrap().0, "ghs_web");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].starts_with("post /api/cloud/github/repo-token http/1.1 | bearer machine-secret"), "{}", seen[0]);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[tokio::test]
    async fn a_token_is_held_until_ten_minutes_before_it_dies() {
        let home = temp_home();
        let (port, seen) = fake_plane(vec![
            (200, r#"{"token":"ghs_one","expiresAt":10000,"repo":"acme/app"}"#),
            (200, r#"{"token":"ghs_two","expiresAt":20000,"repo":"acme/app"}"#),
        ])
        .await;
        cloud_file(&home, port, true);
        let held = tokio::sync::Mutex::const_new(None);
        assert_eq!(token_in(&home, &held, 1000).await.unwrap(), ("ghs_one".into(), 10000));
        // Held: 9399 is still more than ten minutes before 10000.
        assert_eq!(token_in(&home, &held, 9399).await.unwrap().0, "ghs_one");
        assert_eq!(seen.lock().unwrap().len(), 1);
        // A wall clock past the margin, as after a long sleep, mints again.
        assert_eq!(token_in(&home, &held, 9400).await.unwrap(), ("ghs_two".into(), 20000));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        for request in seen.iter() {
            assert_eq!(request, "post /api/cloud/github/token http/1.1 | bearer dgg1.abc.def");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[tokio::test]
    async fn a_refusal_names_the_control_planes_reason() {
        let home = temp_home();
        let (port, _) = fake_plane(vec![
            (409, r#"{"error":"github","message":"octo can no longer push to acme/app."}"#),
            (502, r#"{}"#),
        ])
        .await;
        cloud_file(&home, port, true);
        let held = tokio::sync::Mutex::const_new(None);
        let err = token_in(&home, &held, 0).await.unwrap_err().to_string();
        assert_eq!(err, "Dray Cloud refused a GitHub token: octo can no longer push to acme/app.");
        let err = token_in(&home, &held, 0).await.unwrap_err().to_string();
        assert!(err.contains("502"), "{err}");
        assert!(held.lock().await.is_none());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[tokio::test]
    async fn no_grant_no_token_and_no_call() {
        let home = temp_home();
        let held = tokio::sync::Mutex::const_new(None);
        let err = token_in(&home, &held, 0).await.unwrap_err().to_string();
        assert!(err.contains("not on Dray Cloud"), "{err}");
        // A port nothing listens on: reaching for it would fail differently.
        cloud_file(&home, 9, false);
        let err = token_in(&home, &held, 0).await.unwrap_err().to_string();
        assert!(err.contains("with no repo"), "{err}");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn git_config_rides_after_what_the_caller_set() {
        let author = Author { name: "octo".into(), email: "42+octo@users.noreply.github.com".into() };
        let env = git_env(Some("2"), Path::new("/home/u/.local/bin/dray"), Some(&author), false);
        let get = |k: &str| env.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
        assert_eq!(get("GIT_CONFIG_COUNT"), Some("7"));
        assert_eq!(get("GIT_CONFIG_KEY_2"), Some("credential.https://github.com.helper"));
        assert_eq!(get("GIT_CONFIG_VALUE_2"), Some(""));
        assert_eq!(get("GIT_CONFIG_VALUE_3"), Some("!'/home/u/.local/bin/dray' github credential"));
        assert_eq!(get("GIT_CONFIG_KEY_4"), Some("credential.https://github.com.useHttpPath"));
        assert_eq!(get("GIT_CONFIG_KEY_6"), Some("user.email"));
        assert_eq!(git_env(None, Path::new("dray"), None, false).last().unwrap().1, "3");
        // A bot's machine falls back to gh's own login, after Dray's.
        let bot = git_env(None, Path::new("dray"), None, true);
        let get = |k: &str| bot.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
        assert_eq!(get("GIT_CONFIG_VALUE_1"), Some("!'dray' github credential"));
        assert_eq!(get("GIT_CONFIG_VALUE_2"), Some("!gh auth git-credential"));
        assert_eq!(get("GIT_CONFIG_COUNT"), Some("4"));
    }

    /// A `dray` standing in for the CLI: prints a token, or answers git's
    /// helper protocol as the real one does.
    #[cfg(unix)]
    fn fake_dray(dir: &Path) -> PathBuf {
        let path = dir.join("it's dray");
        crate::test_script::script(
            &path,
            "#!/bin/sh\ncat >/dev/null\ncase \"$2\" in\n  token) echo ghs_live ;;\n  credential) [ \"$3\" = get ] && printf 'username=x-access-token\\npassword=ghs_live\\n' ;;\nesac\n",
        );
        path
    }

    #[cfg(unix)]
    #[test]
    fn the_gh_shim_hands_the_real_gh_its_token_for_one_run() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_home();
        let dray = fake_dray(&root);
        let bin = root.join(SHIM_DIR);
        write_shim(&bin, &dray).unwrap();
        assert_eq!(std::fs::metadata(bin.join("gh")).unwrap().permissions().mode() & 0o777, 0o755);
        let real = root.join("real");
        std::fs::create_dir_all(&real).unwrap();
        crate::test_script::script(&real.join("gh"), "#!/bin/sh\necho \"token=$GH_TOKEN args=$*\"\n");
        let path = format!("{}:{}:/usr/bin:/bin", bin.display(), real.display());
        let run = |token: Option<&str>| {
            // Read by `sh`, not run: this process wrote it, and another test's
            // spawn may hold it open still, which makes it "Text file busy".
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.arg(bin.join("gh")).args(["pr", "view", "1"]).env("PATH", &path).env_remove("GH_TOKEN");
            if let Some(token) = token {
                cmd.env("GH_TOKEN", token);
            }
            let out = cmd.output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap()
        };
        assert_eq!(run(None), "token=ghs_live args=pr view 1\n");
        assert_eq!(run(Some("mine")), "token=mine args=pr view 1\n");
        // No token is ever written beside the shim.
        let files: Vec<_> = std::fs::read_dir(&bin).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(files, ["gh"]);
        assert!(!std::fs::read_to_string(bin.join("gh")).unwrap().contains("ghs_"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Real git, reading the helper out of the environment alone, over a
    /// global config whose own helper must not answer first.
    #[cfg(unix)]
    #[test]
    fn git_asks_the_helper_for_github_and_nothing_else() {
        use std::io::Write;
        let root = temp_home();
        let dray = fake_dray(&root);
        let global = root.join("gitconfig");
        std::fs::write(&global, "[credential]\n\thelper = \"!f() { echo username=me; echo password=from_the_file; }; f\"\n").unwrap();
        let fill = |url: &str| {
            let mut cmd = std::process::Command::new("git");
            cmd.args(["credential", "fill"])
                .env("GIT_CONFIG_GLOBAL", &global)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_TERMINAL_PROMPT", "0")
                .env_remove("GIT_CONFIG_COUNT");
            for (key, value) in git_env(None, &dray, None, false) {
                cmd.env(key, value);
            }
            let mut child = cmd
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(child.stdin.take().unwrap(), "url={url}\n").unwrap();
            let out = child.wait_with_output().unwrap();
            format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
        };
        let github = fill("https://github.com/acme/app.git");
        assert!(github.contains("username=x-access-token\npassword=ghs_live\n"), "{github}");
        let other = fill("https://gitlab.com/acme/app.git");
        assert!(other.contains("password=from_the_file"), "{other}");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
