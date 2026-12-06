//! Bring your own Boat (#1861): every task gets a fresh sandbox on the
//! reader's own Boat account, on their bill. This server makes, wakes, stops
//! and deletes those sandboxes with the reader's API key, which lives here
//! alone, in `credentials.json`: Dray's site never sees it or the machines.
//!
//! A project's base is a sandbox the reader signs in on once — Claude, Codex,
//! GitHub — saved as a snapshot in their account. Each task machine starts as
//! a copy of it, so their logins ride their own provider. The base is driven
//! through Boat's command API, and Dray reads back only a login's link and
//! code: [login.sh] keeps the login itself on the machine.
//!
//! A task machine is a [`machines::Saved`] marked `byo`, reached at its hosted
//! serve port with a token minted here, so forwarding, the sidebar and
//! `--machine` treat it as any server. [`watch`] keeps a busy one awake, stops
//! one idle ten minutes, and deletes one whose every session is settled; a
//! stopped one stays until then. Boat's own auto-stop is the backstop while
//! this server is down.

use crate::machines::{self, Saved};
use crate::store;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use ts_rs::TS;

const API: &str = "https://boat.dev/api/v1";
/// Where the reader's key is kept, beside every other credential here.
const KEY: &str = "boat:api_key";
/// dray-serve's port on Dray's machine image, hosted on a public URL.
const PORT: u16 = 7317;
/// How long Boat keeps a machine up unasked. [`watch`] moves it on while the
/// machine is busy, so this is how long one outlives this server going away.
const AWAKE_TTL: u64 = 1800;
/// Idle this long, a task machine is stopped.
const IDLE_STOP: u64 = 600;
const WATCH_EVERY: Duration = Duration::from_secs(60);
/// A create's wait for the machine and then for dray-serve on it.
const START: Duration = Duration::from_secs(6 * 60);
const BASES_FILE: &str = "boat-bases.json";
const LOGIN_SH: &str = include_str!("login.sh");
const SETUP_SH: &str = include_str!("setup.sh");
const SEAL_SH: &str = include_str!("seal.sh");
/// Clones `DRAY_REPO` to `~/dray/<name>`, where `clone_github_repo` attaches it.
const CLONE_SH: &str = r#"n=${DRAY_REPO#*/}; mkdir -p "$HOME/dray" && cd "$HOME/dray" || exit 1
[ -d "$n/.git" ] || gh repo clone "$DRAY_REPO" "$n" 2>/dev/null || git clone -q "https://github.com/$DRAY_REPO.git" "$n""#;

/// Dray's machine image, shared publicly on Boat (Yogesh's OK, 2026-12-06):
/// any account can start from it. The code follows the `dray-cloud` snapshot
/// in Dray's account, so whatever `cloud-snapshot.sh` saves there is what
/// every reader's machine starts from — sealed, with no login on it.
const SHARED_IMAGE: &str = "bsh_8B0qnkoayfJD9t7f775Q3in02gwliLWhd9iRYC0Dsnp";

/// The image a machine starts from where its project has no base.
/// `DRAY_BOAT_IMAGE` names another, such as a snapshot of the reader's own.
fn image() -> String {
    std::env::var("DRAY_BOAT_IMAGE").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| SHARED_IMAGE.into())
}

fn api_base() -> String {
    std::env::var("DRAY_BOAT_API").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| API.into())
}

async fn key() -> Result<String, String> {
    crate::issues::credential(KEY)
        .await
        .filter(|k| !k.is_empty())
        .ok_or_else(|| "Connect Boat in Settings › Servers first.".into())
}

/// One Boat call. Its refusal comes back in Boat's own words; the key is in a
/// header alone and never in an error.
async fn call(key: &str, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, String> {
    let mut request = crate::http().request(method.clone(), format!("{}{path}", api_base())).bearer_auth(key).timeout(wait);
    if method == Method::DELETE {
        // Boat refuses a delete whose confirm header does not name the sandbox.
        let id = path.rsplit('/').next().unwrap_or_default().to_string();
        request = request.header("X-Ascii-Confirm-Delete", id);
    }
    if let Some(body) = body {
        request = request.json(&body);
    }
    let answer = request.send().await.map_err(|e| {
        if e.is_timeout() { "Boat didn't answer in time.".to_string() } else { "Couldn't reach Boat.".to_string() }
    })?;
    let status = answer.status();
    let body: Value = answer.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    let said = body.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("answered {status}"));
    Err(format!("Boat: {said}"))
}

const QUICK: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Default, Deserialize)]
struct Sandbox {
    id: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    subdomain: Option<String>,
}

impl Sandbox {
    fn running(&self) -> bool {
        matches!(self.state.as_deref(), Some("ready" | "idle" | "running"))
    }

    fn stopped(&self) -> bool {
        matches!(self.state.as_deref(), Some("archiving" | "archived"))
    }

    fn failed(&self) -> bool {
        matches!(self.state.as_deref(), Some("error" | "cancelled"))
    }
}

fn sandbox_of(answer: &Value) -> Result<Sandbox, String> {
    serde_json::from_value(answer.get("sandbox").cloned().unwrap_or(Value::Null))
        .map_err(|_| "Boat answered without the sandbox.".to_string())
}

/// A sandbox id, as Boat spells them. Checked since one lands in a URL path.
pub fn valid_id(id: &str) -> bool {
    id.len() == 11 && id.starts_with("bx_") && id[3..].bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

async fn get(key: &str, id: &str) -> Result<Sandbox, String> {
    sandbox_of(&call(key, Method::GET, &format!("/sandboxes/{id}"), None, QUICK).await?)
}

/// dray-serve's address on a sandbox: its hosted port, by its subdomain.
fn serve_url(subdomain: &str) -> String {
    format!("wss://{subdomain}-{PORT}.on.boat.dev")
}

/// A serve token as dray-serve keeps one: 64 hex characters, or it mints its
/// own over the one written.
fn mint_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// A new sandbox from `from`, its serve port hosted, with `token` as the
/// server's. Answers it with its subdomain. `cloud.json` is written empty:
/// the image waits for both files before it starts the server, and an empty
/// one names no control plane, so the machine heartbeats nowhere.
async fn create(key: &str, from: &str, name: &str, token: &str) -> Result<(Sandbox, String), String> {
    let body = json!({
        "from": from,
        "noEnv": true,
        "name": name,
        "labels": { "dray": "byo" },
        "ttlSeconds": AWAKE_TTL,
        "hostedPorts": [{ "port": PORT, "public": true, "localhost": true }],
        "files": [
            { "path": ".dray/serve-token", "content": token },
            { "path": ".dray/cloud.json", "content": "{}" },
        ],
    });
    let answer = call(key, Method::POST, "/sandboxes", Some(body), Duration::from_secs(120)).await?;
    let sandbox = sandbox_of(&answer)?;
    // A fresh create can answer before its subdomain is set; the hosted
    // port's URL already carries it.
    let from_url = answer
        .pointer("/hostedPorts/0/url")
        .and_then(Value::as_str)
        .and_then(|u| u.strip_prefix("https://"))
        .and_then(|u| u.split_once(&format!("-{PORT}.")))
        .map(|(sub, _)| sub.to_string());
    let subdomain = sandbox.subdomain.clone().or(from_url).ok_or("Boat gave the sandbox no address.")?;
    Ok((sandbox, subdomain))
}

/// Waits for the sandbox to run, then hosts the serve port again: a create's
/// hosted port answers 502 until it is hosted on the running machine.
async fn up(key: &str, id: &str) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + START;
    loop {
        let sandbox = get(key, id).await?;
        if sandbox.running() {
            break;
        }
        if sandbox.failed() {
            return Err(format!("Boat couldn't start {id}."));
        }
        if tokio::time::Instant::now() > deadline {
            return Err(format!("{id} didn't start in time."));
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    let host = json!({ "port": PORT, "public": true, "localhost": true });
    call(key, Method::POST, &format!("/sandboxes/{id}/host"), Some(host), QUICK).await.map(drop)
}

async fn delete_sandbox(key: &str, id: &str) -> Result<(), String> {
    match call(key, Method::DELETE, &format!("/sandboxes/{id}"), None, QUICK).await {
        Ok(_) => Ok(()),
        // Already gone is what a delete asks for.
        Err(e) if e.contains("not found") || e.contains("404") => Ok(()),
        Err(e) => Err(e),
    }
}

/// A command's end. `stdout` is what a script printed on purpose, never a log.
struct Ran {
    exit: i64,
    stdout: String,
}

/// Runs `script` on sandbox `id` through Boat's command API, as the
/// sandbox's user in a login shell. The script and `env` ride stdin and the
/// environment, which Boat keeps out of its command history.
async fn exec(key: &str, id: &str, script: &str, env: Value, wait: u64) -> Result<Ran, String> {
    let body = json!({ "command": "bash -l -s", "stdin": script, "env": env, "timeoutSeconds": wait });
    let answer =
        call(key, Method::POST, &format!("/sandboxes/{id}/commands"), Some(body), Duration::from_secs(wait + 30)).await?;
    Ok(Ran {
        exit: answer.get("exitCode").and_then(Value::as_i64).unwrap_or(-1),
        stdout: answer.get("stdout").and_then(Value::as_str).unwrap_or_default().to_string(),
    })
}

/// Starts `command` on sandbox `id` and returns at once.
async fn exec_detached(key: &str, id: &str, command: &str) -> Result<(), String> {
    let body = json!({ "command": command, "detached": true });
    call(key, Method::POST, &format!("/sandboxes/{id}/commands"), Some(body), QUICK).await.map(drop)
}

/// Writes `text` to `path` under the sandbox user's home, owner-only.
async fn put_file(key: &str, id: &str, path: &str, text: &str) -> Result<(), String> {
    let script = "set -e; mkdir -p \"$(dirname \"$HOME/$DRAY_PATH\")\"; umask 077; cat > \"$HOME/$DRAY_PATH\"";
    let body = json!({ "command": format!("bash -c '{script}'"), "stdin": text, "env": { "DRAY_PATH": path }, "timeoutSeconds": 30 });
    let answer = call(key, Method::POST, &format!("/sandboxes/{id}/commands"), Some(body), Duration::from_secs(60)).await?;
    match answer.get("exitCode").and_then(Value::as_i64) {
        Some(0) => Ok(()),
        _ => Err(format!("Couldn't write {path} on {id}.")),
    }
}

// The account.

/// What Settings shows of this server's Boat connection. Never the key.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatAccount {
    pub connected: bool,
    /// Who Boat says the key belongs to.
    pub login: Option<String>,
    /// Why the saved key no longer works, where it doesn't.
    pub error: Option<String>,
}

/// Checks a key: whose it is, and that it may list sandboxes, which every
/// machine call needs.
async fn check(key: &str) -> Result<Option<String>, String> {
    let me = call(key, Method::GET, "/me", None, QUICK).await.map_err(|_| "Boat didn't accept that key.".to_string())?;
    call(key, Method::GET, "/sandboxes?label=dray%3Dbyo&limit=1", None, QUICK)
        .await
        .map_err(|e| format!("That key can't list sandboxes. {e}"))?;
    Ok(me.pointer("/user/login").and_then(Value::as_str).map(str::to_string))
}

/// This server's Boat connection, checked with Boat.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_account() -> BoatAccount {
    let Ok(key) = key().await else {
        return BoatAccount { connected: false, login: None, error: None };
    };
    match check(&key).await {
        Ok(login) => BoatAccount { connected: true, login, error: None },
        Err(e) => BoatAccount { connected: true, login: None, error: Some(e) },
    }
}

/// Keeps `key` here once Boat accepts it, replacing any before.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_connect(key: String) -> Result<BoatAccount, String> {
    let key = key.trim().to_string();
    if key.is_empty() || key.contains(char::is_whitespace) {
        return Err("That isn't a Boat API key.".into());
    }
    let login = check(&key).await?;
    crate::issues::set_credential(KEY, Some(&key)).await?;
    Ok(BoatAccount { connected: true, login, error: None })
}

/// Forgets the key. Machines and bases already made stay in the account.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_disconnect() -> Result<(), String> {
    crate::issues::set_credential(KEY, None).await
}

// Bases.

/// A project's base as Settings shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatBase {
    /// `owner/name` on GitHub.
    pub repo: String,
    pub status: BaseStatus,
    /// The sandbox being set up, while open or saving.
    #[serde(default)]
    pub sandbox: Option<String>,
    /// The snapshot task machines start from, once one is saved.
    #[serde(default)]
    pub snapshot: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum BaseStatus {
    /// Its sandbox runs, for the reader to sign in and set up.
    Open,
    /// Its disk is being saved.
    Saving,
    /// Saved: new tasks start from it.
    Ready,
    Failed,
}

/// One writer of the bases file at a time, here and across processes.
static BASES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn bases_path() -> Result<std::path::PathBuf, String> {
    Ok(store::config_dir().await.map_err(|e| format!("{e:#}"))?.join(BASES_FILE))
}

async fn read_bases() -> Vec<BoatBase> {
    let Ok(path) = bases_path().await else { return Vec::new() };
    store::read_json(&path).await.unwrap_or_default()
}

/// Reads the bases, lets `change` edit them, and writes them back.
async fn edit_bases<T>(change: impl FnOnce(&mut Vec<BoatBase>) -> T) -> Result<T, String> {
    let _one = BASES.lock().await;
    let _across = store::lock_across_processes(BASES_FILE).await;
    let mut bases = read_bases().await;
    let out = change(&mut bases);
    let body = serde_json::to_string_pretty(&bases).map_err(|e| e.to_string())?;
    store::write_atomic(&bases_path().await?, body).await.map_err(|e| format!("{e:#}"))?;
    Ok(out)
}

fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let ok = |p: Option<&str>| {
        p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))
    };
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

/// The snapshot name a repo's base is saved under in the reader's account.
fn snapshot_name(repo: &str) -> String {
    let flat: String =
        repo.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    format!("dray-base-{flat}")
}

fn base_of<'a>(bases: &'a [BoatBase], repo: &str) -> Option<&'a BoatBase> {
    bases.iter().find(|b| b.repo.eq_ignore_ascii_case(repo))
}

async fn set_base(base: BoatBase) -> Result<BoatBase, String> {
    edit_bases(|bases| {
        bases.retain(|b| !b.repo.eq_ignore_ascii_case(&base.repo));
        bases.push(base.clone());
        bases.sort_by(|a, b| a.repo.cmp(&b.repo));
    })
    .await?;
    Ok(base)
}

/// Every base, with a save that finished since moved on to ready.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_bases() -> Result<Vec<BoatBase>, String> {
    let bases = read_bases().await;
    let saving: Vec<BoatBase> = bases.iter().filter(|b| b.status == BaseStatus::Saving).cloned().collect();
    if saving.is_empty() {
        return Ok(bases);
    }
    let key = key().await?;
    for base in saving {
        let Some(name) = base.snapshot.clone() else { continue };
        let Ok(answer) = call(&key, Method::GET, &format!("/saved-snapshots/{name}"), None, QUICK).await else {
            continue;
        };
        let snapshot = answer.get("snapshot").unwrap_or(&answer);
        match snapshot.get("status").and_then(Value::as_str) {
            Some("ready") => {
                if let Some(id) = &base.sandbox {
                    let _ = delete_sandbox(&key, id).await;
                }
                set_base(BoatBase { status: BaseStatus::Ready, sandbox: None, error: None, ..base }).await?;
            }
            Some("failed") => {
                let why = snapshot.get("error").and_then(Value::as_str).unwrap_or("Boat couldn't save it.").to_string();
                set_base(BoatBase { status: BaseStatus::Open, error: Some(why), ..base }).await?;
            }
            _ => {}
        }
    }
    Ok(read_bases().await)
}

/// Opens a sandbox for `repo`'s base, from its saved base where there is one
/// so earlier sign-ins carry over, else from Dray's image.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_open(repo: String) -> Result<BoatBase, String> {
    if !valid_repo(&repo) {
        return Err("That isn't a GitHub repo.".into());
    }
    let key = key().await?;
    let before = base_of(&read_bases().await, &repo).cloned();
    if let Some(open) = before.as_ref().filter(|b| b.sandbox.is_some() && b.status == BaseStatus::Open) {
        return Ok(open.clone());
    }
    let from = before.as_ref().and_then(|b| b.snapshot.clone()).unwrap_or_else(image);
    // The base serves nothing; its server still needs a token it did not mint.
    let (sandbox, _) = create(&key, &from, &format!("{repo} base"), &mint_token()).await?;
    let base = BoatBase {
        repo: repo.clone(),
        status: BaseStatus::Open,
        sandbox: Some(sandbox.id.clone()),
        snapshot: before.and_then(|b| b.snapshot),
        error: None,
    };
    set_base(base.clone()).await?;
    if let Err(e) = up(&key, &sandbox.id).await {
        let _ = delete_sandbox(&key, &sandbox.id).await;
        set_base(BoatBase { sandbox: None, status: BaseStatus::Failed, error: Some(e.clone()), ..base }).await?;
        return Err(e);
    }
    Ok(base)
}

async fn open_sandbox(repo: &str) -> Result<(String, String), String> {
    let key = key().await?;
    let base = base_of(&read_bases().await, repo).cloned().ok_or("That project has no base.")?;
    let id = base.sandbox.filter(|_| base.status == BaseStatus::Open).ok_or("Open the base first.")?;
    Ok((key, id))
}

/// Who a base is signed in as: each agent's login, and GitHub's.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BaseLogins {
    pub claude: bool,
    pub codex: bool,
    pub github: bool,
    /// The project's clone and install: `running`, `done`, `failed`, or none yet.
    pub setup: Option<String>,
}

/// Reads what the base is signed in to, without reading any login.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_logins(repo: String) -> Result<BaseLogins, String> {
    let (key, id) = open_sandbox(&repo).await?;
    let script = r#"
[ -s "$HOME/.config/dray/claude.env" ] && echo claude
codex login status >/dev/null 2>&1 && echo codex
gh auth status >/dev/null 2>&1 && echo github
s="$HOME/.cache/dray-base"
if [ -s "$s/status" ]; then echo "setup=$(cat "$s/status")"; elif [ -e "$s/log" ]; then echo setup=running; fi
"#;
    let ran = exec(&key, &id, script, json!({}), 60).await?;
    let has = |word: &str| ran.stdout.lines().any(|l| l.trim() == word);
    Ok(BaseLogins {
        claude: has("claude"),
        codex: has("codex"),
        github: has("github"),
        setup: ran.stdout.lines().find_map(|l| l.trim().strip_prefix("setup=").map(str::to_string)),
    })
}

/// A sign-in under way: the page to open, and the code to type there where
/// the login shows one.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BaseSignIn {
    pub url: String,
    pub code: Option<String>,
}

fn valid_agent(agent: &str) -> bool {
    matches!(agent, "claude" | "codex" | "gh")
}

/// Starts `agent`'s own login on the base and answers its link and code. The
/// login is finished in the reader's browser, and for Claude with the code
/// the page shows, sent with [`boat_base_sign_in_code`].
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_sign_in(repo: String, agent: String) -> Result<BaseSignIn, String> {
    if !valid_agent(&agent) {
        return Err("Dray signs in Claude, Codex and GitHub.".into());
    }
    let (key, id) = open_sandbox(&repo).await?;
    put_file(&key, &id, ".cache/dray-login/login.sh", LOGIN_SH).await?;
    exec_detached(&key, &id, &format!("bash -l $HOME/.cache/dray-login/login.sh {agent}")).await?;
    // Only the two files the script writes for this are read.
    let script = r#"
d="$HOME/.cache/dray-login/$DRAY_AGENT"
for _ in $(seq 45); do [ -s "$d/url" ] || [ -s "$d/status" ] && break; sleep 1; done
[ -s "$d/url" ] && printf 'url=%s\n' "$(cat "$d/url")"
[ -s "$d/code" ] && printf 'code=%s\n' "$(cat "$d/code")"
true
"#;
    let ran = exec(&key, &id, script, json!({ "DRAY_AGENT": agent }), 90).await?;
    let field = |name: &str| ran.stdout.lines().find_map(|l| l.strip_prefix(&format!("{name}=")).map(str::to_string));
    let url = field("url").filter(|u| u.starts_with("https://")).ok_or("The sign-in didn't show a link.")?;
    Ok(BaseSignIn { url, code: field("code") })
}

/// Hands Claude's sign-in the code its page showed.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_sign_in_code(repo: String, code: String) -> Result<(), String> {
    let code = code.trim().to_string();
    if code.is_empty() || code.contains('\n') {
        return Err("Paste the code the page showed.".into());
    }
    let (key, id) = open_sandbox(&repo).await?;
    let script = "p=\"$HOME/.cache/dray-login/claude/in\"; [ -p \"$p\" ] || exit 3; printf '%s\\n' \"$DRAY_CODE\" > \"$p\"";
    match exec(&key, &id, script, json!({ "DRAY_CODE": code }), 30).await?.exit {
        0 => Ok(()),
        _ => Err("That sign-in has ended. Start it again.".into()),
    }
}

/// Where `agent`'s sign-in stands: `waiting`, `done` or `failed`.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_sign_in_state(repo: String, agent: String) -> Result<String, String> {
    if !valid_agent(&agent) {
        return Err("Dray signs in Claude, Codex and GitHub.".into());
    }
    let (key, id) = open_sandbox(&repo).await?;
    let script = "cat \"$HOME/.cache/dray-login/$DRAY_AGENT/status\" 2>/dev/null || echo waiting";
    let ran = exec(&key, &id, script, json!({ "DRAY_AGENT": agent }), 30).await?;
    Ok(match ran.stdout.trim() {
        "done" => "done",
        "failed" => "failed",
        _ => "waiting",
    }
    .into())
}

/// Clones the project onto the base and installs what it needs, in the
/// background. [`boat_base_logins`] reads how it went.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_setup(repo: String) -> Result<(), String> {
    let (key, id) = open_sandbox(&repo).await?;
    put_file(&key, &id, ".cache/dray-base/setup.sh", SETUP_SH).await?;
    exec_detached(&key, &id, &format!("bash -l $HOME/.cache/dray-base/setup.sh {repo}")).await
}

/// Seals the base and saves its disk as the project's snapshot. The save runs
/// on at Boat; [`boat_bases`] moves the base on once it is ready.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_save(repo: String) -> Result<BoatBase, String> {
    let (key, id) = open_sandbox(&repo).await?;
    let sealed = exec(&key, &id, SEAL_SH, json!({}), 120).await?;
    if !sealed.stdout.contains("sealed") {
        return Err("Couldn't ready the base to save.".into());
    }
    let name = snapshot_name(&repo);
    call(&key, Method::POST, "/saved-snapshots", Some(json!({ "sandboxId": id, "name": name })), Duration::from_secs(120))
        .await?;
    let base = base_of(&read_bases().await, &repo).cloned().ok_or("That project has no base.")?;
    set_base(BoatBase { status: BaseStatus::Saving, snapshot: Some(name), error: None, ..base }).await
}

/// Closes an open base without saving it. A saved base stays.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_close(repo: String) -> Result<Option<BoatBase>, String> {
    let key = key().await?;
    let Some(base) = base_of(&read_bases().await, &repo).cloned() else { return Ok(None) };
    if let Some(id) = &base.sandbox {
        delete_sandbox(&key, id).await?;
    }
    if base.snapshot.is_none() {
        edit_bases(|bases| bases.retain(|b| !b.repo.eq_ignore_ascii_case(&repo))).await?;
        return Ok(None);
    }
    set_base(BoatBase { status: BaseStatus::Ready, sandbox: None, error: None, ..base }).await.map(Some)
}

/// Deletes a base: its open sandbox and its saved snapshot.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_delete(repo: String) -> Result<(), String> {
    let key = key().await?;
    let Some(base) = base_of(&read_bases().await, &repo).cloned() else { return Ok(()) };
    if let Some(id) = &base.sandbox {
        delete_sandbox(&key, id).await?;
    }
    if let Some(name) = &base.snapshot {
        match call(&key, Method::DELETE, &format!("/saved-snapshots/{name}"), None, QUICK).await {
            Ok(_) => {}
            Err(e) if e.contains("not found") => {}
            Err(e) => return Err(e),
        }
    }
    edit_bases(|bases| bases.retain(|b| !b.repo.eq_ignore_ascii_case(&repo))).await
}

// Task machines.

/// A new machine for one task in `repo`, from the project's base where it
/// has a ready one, else Dray's image. Answers its machine id once its server
/// answers, so the task can clone onto it straight away. A machine that never
/// answers is deleted, so a retry starts clean.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_start_machine(repo: String) -> Result<String, String> {
    if !valid_repo(&repo) {
        return Err("That isn't a GitHub repo.".into());
    }
    let key = key().await?;
    let base = base_of(&read_bases().await, &repo)
        .filter(|b| b.status != BaseStatus::Failed)
        .and_then(|b| b.snapshot.clone());
    let bare = base.is_none();
    let from = base.unwrap_or_else(image);
    let token = mint_token();
    let (sandbox, subdomain) = create(&key, &from, &format!("{repo} task"), &token).await?;
    let started = async {
        up(&key, &sandbox.id).await?;
        // A base holds the clone already. A bare machine has no GitHub login,
        // and a released server clones through `gh` alone, which refuses
        // without one, so a public repo is cloned here over plain git; the
        // caller's clone then attaches it, or says why a private one failed.
        if bare {
            let _ = exec(&key, &sandbox.id, CLONE_SH, json!({ "DRAY_REPO": repo }), 300).await;
        }
        let saved = machines::add_byo(&sandbox.id, &serve_url(&subdomain), &token).await?;
        answers(&saved).await?;
        Ok::<_, String>(saved.id)
    };
    match started.await {
        Ok(id) => {
            crate::analytics::track("feature_used", json!({ "feature": "byo_boat_machine_started" }));
            Ok(id)
        }
        Err(e) => {
            let _ = delete_sandbox(&key, &sandbox.id).await;
            if let Some(saved) = byo_machines().await.into_iter().find(|s| s.byo.as_deref() == Some(&sandbox.id)) {
                let _ = machines::remove(&saved.id).await;
            }
            Err(e)
        }
    }
}

/// Waits for dray-serve on a new or woken machine to take its token. The
/// image's server waits up to a minute for the files a create writes. Asked
/// something every released server knows: the image's is often older than
/// `machine_idle`.
async fn answers(saved: &Saved) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + START;
    loop {
        match machines::call(saved, "list_session_index_items", json!({ "archived": false })).await {
            Ok(_) => return Ok(()),
            Err(e) if tokio::time::Instant::now() > deadline => {
                return Err(format!("The machine started, but Dray never answered on it. Last try: {e}"))
            }
            Err(_) => tokio::time::sleep(Duration::from_secs(3)).await,
        }
    }
}

async fn byo_machines() -> Vec<Saved> {
    machines::load().await.into_iter().filter(|s| s.byo.is_some()).collect()
}

async fn sandbox_for(id: &str) -> Result<String, String> {
    machines::load()
        .await
        .into_iter()
        .find(|s| s.id == id)
        .and_then(|s| s.byo)
        .ok_or_else(|| "That isn't one of your Boat machines.".into())
}

/// Whether a task machine's sandbox is stopped, for a client that could not
/// reach it. `None` where Boat could not say.
pub async fn stopped(sandbox: &str) -> Option<bool> {
    let key = key().await.ok()?;
    get(&key, sandbox).await.ok().map(|s| s.stopped())
}

/// Resumes a stopped task machine and answers once Boat runs it again; its
/// address and token stay. Shared by every caller, so two sends waking one
/// machine ask Boat once.
pub async fn resume(sandbox: &str) -> Result<(), String> {
    static WAKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = WAKING.lock().await;
    let key = key().await?;
    let now = get(&key, sandbox).await?;
    if !now.running() {
        call(&key, Method::POST, &format!("/sandboxes/{sandbox}/resume"), Some(json!({ "ttlSeconds": AWAKE_TTL })), QUICK)
            .await?;
    }
    up(&key, sandbox).await
}

/// Deletes a task machine's sandbox, for the app dropping one whose task settled.
pub async fn delete(sandbox: &str) -> Result<(), String> {
    delete_sandbox(&key().await?, sandbox).await
}

/// Wakes `saved` where it is a Boat task machine Boat says is stopped, and
/// answers whether it is up again, so a request that found it down can retry.
pub async fn wake_if_stopped(saved: &Saved) -> bool {
    let Some(sandbox) = saved.byo.as_deref() else { return false };
    if stopped(sandbox).await != Some(true) {
        return false;
    }
    resume(sandbox).await.is_ok() && answers(saved).await.is_ok()
}

/// Wakes task machine `id` (a machine id), answering once its server does.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_wake(id: String) -> Result<(), String> {
    let sandbox = sandbox_for(&id).await?;
    resume(&sandbox).await?;
    let saved = machines::on(&id).await?;
    answers(&saved).await
}

/// Deletes task machine `id` (a machine id) and forgets it here.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_drop(id: String) -> Result<(), String> {
    let sandbox = sandbox_for(&id).await?;
    delete_sandbox(&key().await?, &sandbox).await?;
    crate::analytics::track("feature_used", json!({ "feature": "byo_boat_machine_dropped" }));
    machines::remove(&id).await.map(drop)
}

/// What [`watch`] does to one machine, read off its idle report and sessions.
#[derive(Debug, PartialEq)]
enum Step {
    /// Busy: Boat's auto-stop moved on.
    KeepAwake,
    Stop,
    /// Every session it held is settled.
    Delete,
    Nothing,
}

/// `live` and `settled` count its sessions; `idle_seconds` is `None` while busy.
/// One that never got a task — its placement failed or was cut off — holds
/// nothing to keep, so it goes at the idle mark rather than stopping for good.
fn step(idle_seconds: Option<u64>, live: usize, settled: usize) -> Step {
    let idle_out = idle_seconds.is_some_and(|s| s >= IDLE_STOP);
    if live == 0 && (settled > 0 || idle_out) {
        return Step::Delete;
    }
    match idle_seconds {
        None => Step::KeepAwake,
        Some(s) if s >= IDLE_STOP => Step::Stop,
        Some(_) => Step::Nothing,
    }
}

async fn rows(saved: &Saved, archived: bool) -> Option<Vec<Value>> {
    match machines::call(saved, "list_session_index_items", json!({ "archived": archived })).await.ok()? {
        Value::Array(rows) => Some(rows),
        _ => None,
    }
}

/// When each machine whose server has no idle report of its own was first
/// seen with no turn running, by sandbox.
static QUIET_SINCE: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

fn quiet() -> std::sync::MutexGuard<'static, Vec<(String, std::time::Instant)>> {
    QUIET_SINCE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Seconds idle, or `None` while busy. The machine's own report where its
/// server has one; a released server has none yet, so it is read off the
/// sessions there — a turn running is busy — and timed here.
async fn idle_seconds(saved: &Saved, sandbox: &str, live: &[Value]) -> Option<u64> {
    if let Ok(report) = machines::call(saved, "machine_idle", Value::Null).await {
        let idle = report.get("idle").and_then(Value::as_bool).unwrap_or(false);
        return idle.then(|| report.get("idleSeconds").and_then(Value::as_u64).unwrap_or(0));
    }
    let busy = live.iter().any(|row| row.get("status").and_then(Value::as_str) == Some("in_progress"));
    let mut quiet = quiet();
    if busy {
        quiet.retain(|(s, _)| s != sandbox);
        return None;
    }
    let since = match quiet.iter().find(|(s, _)| s == sandbox) {
        Some((_, at)) => *at,
        None => {
            quiet.push((sandbox.to_string(), std::time::Instant::now()));
            std::time::Instant::now()
        }
    };
    Some(since.elapsed().as_secs())
}

/// One pass over this server's task machines.
async fn tend(key: &str) {
    for saved in byo_machines().await {
        let Some(sandbox) = saved.byo.clone() else { continue };
        // A stopped one is left alone until a send wakes it or its task
        // settles, and its quiet clock starts again once it is woken.
        if !get(key, &sandbox).await.is_ok_and(|s| s.running()) {
            quiet().retain(|(s, _)| s != &sandbox);
            continue;
        }
        let (Some(live), Some(settled)) = (rows(&saved, false).await, rows(&saved, true).await) else { continue };
        let idle = idle_seconds(&saved, &sandbox, &live).await;
        let result = match step(idle, live.len(), settled.len()) {
            Step::KeepAwake => {
                call(key, Method::PATCH, &format!("/sandboxes/{sandbox}"), Some(json!({ "ttlSeconds": AWAKE_TTL })), QUICK)
                    .await
                    .map(drop)
            }
            Step::Stop => call(key, Method::POST, &format!("/sandboxes/{sandbox}/stop"), None, QUICK).await.map(drop),
            Step::Delete => match delete_sandbox(key, &sandbox).await {
                Ok(()) => machines::remove(&saved.id).await.map(drop),
                Err(e) => Err(e),
            },
            Step::Nothing => Ok(()),
        };
        if let Err(e) = result {
            eprintln!("[byo boat] {}: {e}", saved.name);
        }
    }
}

/// Tends this server's Boat task machines every minute, while a key is here.
pub async fn watch() {
    let mut every = tokio::time::interval(WATCH_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        if let Ok(key) = key().await {
            tend(&key).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_idle_and_settled_sessions() {
        assert_eq!(step(None, 1, 0), Step::KeepAwake);
        assert_eq!(step(Some(30), 1, 0), Step::Nothing);
        assert_eq!(step(Some(IDLE_STOP), 1, 0), Step::Stop);
        // A machine still being set up holds nothing yet, and is no settled one.
        assert_eq!(step(Some(IDLE_STOP - 1), 0, 0), Step::Nothing);
        assert_eq!(step(None, 0, 0), Step::KeepAwake);
        // One that never got a task goes at the idle mark.
        assert_eq!(step(Some(IDLE_STOP), 0, 0), Step::Delete);
        assert_eq!(step(None, 0, 2), Step::Delete);
        assert_eq!(step(Some(5), 0, 1), Step::Delete);
    }

    #[test]
    fn snapshot_names_are_flat() {
        assert_eq!(snapshot_name("Monorepo-Labs/dray.app"), "dray-base-monorepo-labs-dray-app");
    }

    #[test]
    fn repos_and_ids_are_checked() {
        assert!(valid_repo("owner/name"));
        assert!(!valid_repo("owner/name/extra"));
        assert!(!valid_repo("owner/na me"));
        assert!(!valid_repo("/name"));
        assert!(valid_id("bx_78wjsmzd"));
        assert!(!valid_id("bx_78wjsmz/"));
    }

    #[test]
    fn tokens_are_what_dray_serve_keeps() {
        let token = mint_token();
        assert_eq!(token.len(), 64);
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
