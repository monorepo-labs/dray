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

use crate::analytics::{ConnectFailure, SandboxStep};
use crate::harness::Harness;
use crate::machines::{self, Saved};
use crate::store;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use ts_rs::TS;

#[path = "assist.rs"]
pub mod assist;
#[path = "sandbox_cli.rs"]
pub mod sandbox_cli;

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
const RUN_SH: &str = include_str!("run.sh");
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
        .ok_or_else(|| "Connect Boat in Settings › Sandboxes first.".into())
}

/// Boat saying no: its code, for a caller that acts on one, and its own words.
#[derive(Debug)]
struct Refusal {
    code: String,
    said: String,
    /// The request never got an answer: offline, or no answer in time.
    unreached: bool,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Boat: {}", self.said)
    }
}

impl From<Refusal> for String {
    fn from(r: Refusal) -> String {
        r.to_string()
    }
}

fn refused(said: &str) -> Refusal {
    Refusal { code: String::new(), said: said.into(), unreached: false }
}

/// One Boat call. Its refusal comes back in Boat's own words; the key is in a
/// header alone and never in an error.
async fn call(key: &str, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, Refusal> {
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
        let said = if e.is_timeout() { "didn't answer in time." } else { "couldn't be reached." };
        Refusal { unreached: true, ..refused(said) }
    })?;
    let status = answer.status();
    let body: Value = answer.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    // Boat puts its code at the top and again under `error`.
    let code = body
        .get("code")
        .or_else(|| body.pointer("/error/code"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let said = body.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("answered {status}"));
    Err(Refusal { code, said, unreached: false })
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

/// The size Dray asks for where the reader picked none. Every create and fork
/// names one: omitted, a fork takes its source's size.
const SIZE: &str = "default";

/// Boat's sizes, smallest first: its name, vCPUs and GB of memory.
const SIZES: &[(&str, u32, u32)] = &[("small", 2, 4), ("default", 4, 8), ("large", 8, 16), ("xlarge", 16, 32)];

/// Sizes every plan starts, for when Boat's limits can't be read.
const BASIC_SIZES: &[&str] = &["small", "default"];

fn rank(size: &str) -> Option<usize> {
    SIZES.iter().position(|(id, ..)| *id == size)
}

/// A size as the composer and Settings draw it, named by spec as Cloud's are.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatSize {
    pub id: String,
    pub name: String,
    pub vcpu: u32,
    pub memory_gb: u32,
}

/// The sizes the reader's Boat plan starts, and the one new tasks get.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatSizes {
    pub sizes: Vec<BoatSize>,
    pub picked: String,
}

fn boat_size(id: &str) -> Option<BoatSize> {
    SIZES.iter().find(|(s, ..)| *s == id).map(|&(id, vcpu, memory_gb)| BoatSize {
        id: id.into(),
        name: format!("{vcpu} vCPU · {memory_gb} GB"),
        vcpu,
        memory_gb,
    })
}

/// The sizes `machineTypes` in `GET /limits` says the plan starts now,
/// smallest first. Unreadable, the two every plan has.
async fn allowed_sizes(key: &str) -> Vec<&'static str> {
    let types = call(key, Method::GET, "/limits", None, QUICK)
        .await
        .ok()
        .and_then(|limits| limits.get("machineTypes").and_then(Value::as_array).cloned());
    let Some(types) = types else { return BASIC_SIZES.to_vec() };
    allowed_of(&types)
}

fn allowed_of(types: &[Value]) -> Vec<&'static str> {
    SIZES
        .iter()
        .map(|(id, ..)| *id)
        .filter(|id| {
            types.iter().any(|t| {
                t.get("type").and_then(Value::as_str) == Some(id) && t.get("available").and_then(Value::as_bool) == Some(true)
            })
        })
        .collect()
}

/// The size new tasks get, as Settings or the composer last picked it.
async fn saved_size() -> String {
    crate::settings::read().await.boat_size.filter(|s| rank(s).is_some()).unwrap_or_else(|| SIZE.into())
}

/// What a base is built at: `default`, or the reader's size where that is
/// larger, since its install runs the same build the tasks will.
async fn base_size() -> String {
    let picked = saved_size().await;
    if rank(&picked) > rank(SIZE) { picked } else { SIZE.into() }
}

/// Boat refusing a size the plan doesn't start: `machine_class_plan_required`,
/// or the general `plan_required`.
fn plan_refused(e: &Refusal) -> bool {
    matches!(e.code.as_str(), "machine_class_plan_required" | "plan_required")
}

/// Turns a refusal into the reader's sentence. A size the plan doesn't start
/// moves the saved size to the largest one it does, so trying again works.
async fn size_refusal(key: &str, size: &str, e: Refusal) -> String {
    if !plan_refused(&e) {
        return e.into();
    }
    let largest = allowed_sizes(key).await.last().copied().unwrap_or(SIZE);
    let _ = crate::settings::update(|s| s.boat_size = Some(largest.into())).await;
    let name = |id: &str| boat_size(id).map_or_else(|| id.to_string(), |z| z.name);
    format!("Your Boat plan doesn't start {}. Switched to {}; try again.", name(size), name(largest))
}

/// The sizes the plan starts and the one new tasks get. A saved size the
/// plan no longer starts reads as the largest it does.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sizes() -> Result<BoatSizes, String> {
    let key = key().await?;
    let allowed = allowed_sizes(&key).await;
    let saved = saved_size().await;
    let picked = if allowed.contains(&saved.as_str()) { saved } else { allowed.last().copied().unwrap_or(SIZE).into() };
    Ok(BoatSizes { sizes: allowed.iter().filter_map(|id| boat_size(id)).collect(), picked })
}

/// Saves the size new tasks get, from Settings or a pick in the composer.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_set_size(size: String) -> Result<(), String> {
    if rank(&size).is_none() {
        return Err(format!("{size} isn't a Boat size"));
    }
    crate::settings::update(|s| s.boat_size = Some(size)).await.map(drop).map_err(|e| format!("{e:#}"))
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

/// [`crate::cloud_machine::TASK_MACHINE_FILE`] under the sandbox's home.
const TASK_MARK: &str = ".dray/task-machine.json";
const TASK_MARK_BODY: &str = r#"{"provider":"boat"}"#;

/// A new sandbox from `from`, its serve port hosted, with `token` as the
/// server's. Answers it with its subdomain. `cloud.json` is written empty:
/// the image waits for both files before it starts the server, and an empty
/// one names no control plane, so the machine heartbeats nowhere. A `task`
/// machine is marked one, so its tasks branch in its checkout.
async fn create(
    key: &str,
    from: &str,
    name: &str,
    token: &str,
    size: &str,
    task: bool,
) -> Result<(Sandbox, String), Refusal> {
    let mut files = vec![
        json!({ "path": ".dray/serve-token", "content": token }),
        json!({ "path": ".dray/cloud.json", "content": "{}" }),
    ];
    if task {
        files.push(json!({ "path": TASK_MARK, "content": TASK_MARK_BODY }));
    }
    let body = json!({
        "from": from,
        "noEnv": true,
        // A base's own logins are what it is for: without this Boat strips
        // credential files a saved snapshot holds. Ignored for a share code.
        "keepFiles": true,
        "type": size,
        "name": name,
        "labels": { "dray": "byo" },
        "ttlSeconds": AWAKE_TTL,
        "hostedPorts": [{ "port": PORT, "public": true, "localhost": true }],
        "files": files,
    });
    let answer = call(key, Method::POST, "/sandboxes", Some(body), Duration::from_secs(120)).await?;
    let sandbox = sandbox_of(&answer).map_err(|_| refused("answered without the sandbox."))?;
    // A fresh create can answer before its subdomain is set; the hosted
    // port's URL already carries it.
    let from_url = answer
        .pointer("/hostedPorts/0/url")
        .and_then(Value::as_str)
        .and_then(|u| u.strip_prefix("https://"))
        .and_then(|u| u.split_once(&format!("-{PORT}.")))
        .map(|(sub, _)| sub.to_string());
    let subdomain = sandbox.subdomain.clone().or(from_url).ok_or_else(|| refused("gave the sandbox no address."))?;
    Ok((sandbox, subdomain))
}

/// Waits for the sandbox to run.
async fn wait_running(key: &str, id: &str) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + START;
    loop {
        let sandbox = get(key, id).await?;
        if sandbox.running() {
            return Ok(());
        }
        if sandbox.failed() {
            return Err(format!("Boat couldn't start {id}."));
        }
        if tokio::time::Instant::now() > deadline {
            return Err(format!("{id} didn't start in time."));
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// Waits for the sandbox to run, then hosts the serve port again: a create's
/// hosted port answers 502 until it is hosted on the running machine.
async fn up(key: &str, id: &str) -> Result<(), String> {
    wait_running(key, id).await?;
    let host = json!({ "port": PORT, "public": true, "localhost": true });
    Ok(call(key, Method::POST, &format!("/sandboxes/{id}/host"), Some(host), QUICK).await.map(drop)?)
}

async fn delete_sandbox(key: &str, id: &str) -> Result<(), String> {
    match call(key, Method::DELETE, &format!("/sandboxes/{id}"), None, QUICK).await {
        Ok(_) => Ok(()),
        // Already gone is what a delete asks for.
        Err(e) if e.code == "not_found" => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Deletes a sandbox a build leaves behind, trying again a little later
/// where Boat refuses: one left on the reader's bill is never seen again.
async fn delete_soon(key: &str, id: &str) {
    for attempt in 0..4 {
        match delete_sandbox(key, id).await {
            Ok(()) => return,
            Err(e) => {
                eprintln!("[byo boat] could not delete {id} (try {}): {e}", attempt + 1);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

/// Stops a sandbox, keeping its disk.
async fn stop_sandbox(key: &str, id: &str) -> Result<(), String> {
    Ok(call(key, Method::POST, &format!("/sandboxes/{id}/stop"), None, QUICK).await.map(drop)?)
}

/// Resumes a stopped sandbox at the size it was stopped at.
async fn resume_sandbox(key: &str, id: &str) -> Result<(), String> {
    let body = json!({ "ttlSeconds": AWAKE_TTL });
    Ok(call(key, Method::POST, &format!("/sandboxes/{id}/resume"), Some(body), QUICK).await.map(drop)?)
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

/// Starts `command` on sandbox `id` and returns at once. `env` rides the
/// command's environment, which Boat keeps out of its history.
async fn exec_detached(key: &str, id: &str, command: &str, env: Value) -> Result<(), String> {
    let body = json!({ "command": command, "detached": true, "env": env });
    Ok(call(key, Method::POST, &format!("/sandboxes/{id}/commands"), Some(body), QUICK).await.map(drop)?)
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
    verify(key).await.map_err(|(_, e)| e)
}

const NOT_A_KEY: &str = "That isn't a Boat API key.";
const KEY_REFUSED: &str = "Boat didn't accept that key.";
const CANT_LIST: &str = "That key can't list sandboxes.";

/// [`check`], saying why it failed as analytics counts it.
async fn verify(key: &str) -> Result<Option<String>, (ConnectFailure, String)> {
    let unless_unreached = |r: &Refusal, why| if r.unreached { ConnectFailure::Unreachable } else { why };
    let me = call(key, Method::GET, "/me", None, QUICK)
        .await
        .map_err(|r| (unless_unreached(&r, ConnectFailure::Rejected), KEY_REFUSED.to_string()))?;
    call(key, Method::GET, "/sandboxes?label=dray%3Dbyo&limit=1", None, QUICK)
        .await
        .map_err(|r| (unless_unreached(&r, ConnectFailure::NoAccess), format!("{CANT_LIST} {r}")))?;
    Ok(me.pointer("/user/login").and_then(Value::as_str).map(str::to_string))
}

/// The provider analytics names Bring your own Boat by.
const PROVIDER: &str = "boat";

/// Counts a connect or disconnect `cmd` the app asked another server for,
/// whose refusal reaches it as text alone; that server leaves the count to
/// the app. A failed disconnect is no event.
pub fn count_connection(cmd: &str, answer: Result<(), &str>) {
    let step = match (cmd, answer) {
        ("boat_disconnect", Ok(())) => SandboxStep::Disconnected,
        ("boat_disconnect", Err(_)) => return,
        (_, Ok(())) => SandboxStep::Connected,
        (_, Err(e)) => SandboxStep::Failed(failure_of(e)),
    };
    crate::analytics::sandbox(step, PROVIDER);
}

/// A connect's refusal, read back off [`boat_connect`]'s own sentences.
fn failure_of(message: &str) -> ConnectFailure {
    if message.ends_with("couldn't be reached.") || message.ends_with("didn't answer in time.") {
        ConnectFailure::Unreachable
    } else if message == NOT_A_KEY {
        ConnectFailure::Malformed
    } else if message == KEY_REFUSED {
        ConnectFailure::Rejected
    } else if message.starts_with(CANT_LIST) {
        ConnectFailure::NoAccess
    } else {
        ConnectFailure::Other
    }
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
    let connected = connect(key).await;
    // A remote reader's app counts it instead, as it does a session.
    if !crate::analytics::client_counts() {
        let step = match &connected {
            Ok(_) => SandboxStep::Connected,
            Err((why, _)) => SandboxStep::Failed(*why),
        };
        crate::analytics::sandbox(step, PROVIDER);
    }
    connected.map_err(|(_, e)| e)
}

async fn connect(key: String) -> Result<BoatAccount, (ConnectFailure, String)> {
    let key = key.trim().to_string();
    if key.is_empty() || key.contains(char::is_whitespace) {
        return Err((ConnectFailure::Malformed, NOT_A_KEY.into()));
    }
    let login = verify(&key).await?;
    crate::issues::set_credential(KEY, Some(&key)).await.map_err(|e| (ConnectFailure::Save, e))?;
    Ok(BoatAccount { connected: true, login, error: None })
}

/// Forgets the key. Machines and bases already made stay in the account.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_disconnect() -> Result<(), String> {
    crate::issues::set_credential(KEY, None).await?;
    if !crate::analytics::client_counts() {
        crate::analytics::sandbox(SandboxStep::Disconnected, PROVIDER);
    }
    Ok(())
}

// Sign-ins.

/// The reader's one sandbox for sign-ins: Claude, Codex and GitHub are signed
/// in on it once and it is kept stopped. Every base starts as a fork of it,
/// so the logins ride the reader's own Boat, from one of their sandboxes to
/// the next, and Dray never reads or copies one.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Home {
    #[serde(default)]
    sandbox: Option<String>,
    /// When it was last stopped, for [`watch`]'s wake inside Boat's 14 days.
    #[serde(default)]
    kept_at: Option<String>,
    #[serde(default)]
    signed_in: SignIns,
    /// The Dray release on it, read when it was made or last updated.
    #[serde(default)]
    dray: Option<String>,
}

/// What the home sandbox is signed in to, as each sign-in last finished there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SignIns {
    #[serde(default)]
    pub claude: Option<SignedIn>,
    #[serde(default)]
    pub codex: Option<SignedIn>,
    #[serde(default)]
    pub github: Option<SignedIn>,
    #[serde(default)]
    pub grok: Option<SignedIn>,
    #[serde(default)]
    pub fx: Option<SignedIn>,
    #[serde(default)]
    pub pi: Option<SignedIn>,
    #[serde(default)]
    pub opencode: Option<SignedIn>,
    #[serde(default)]
    pub antigravity: Option<SignedIn>,
    /// The agents beyond Claude, Codex and GitHub the reader added, by
    /// [`login.sh`]'s name for each, in the order added. Each is on the
    /// sandbox, installed there where Dray's image lacked it.
    #[serde(default)]
    pub added: Vec<String>,
}

impl SignIns {
    fn slot(&mut self, agent: &str) -> &mut Option<SignedIn> {
        match agent {
            "claude" => &mut self.claude,
            "codex" => &mut self.codex,
            "grok" => &mut self.grok,
            "fx" => &mut self.fx,
            "pi" => &mut self.pi,
            "opencode" => &mut self.opencode,
            "antigravity" => &mut self.antigravity,
            _ => &mut self.github,
        }
    }

    /// Whether a base can be set up: GitHub to clone with, and an agent to
    /// run its tasks (Yogesh: "connect gh and at least one agent").
    fn ready_for_bases(&self) -> bool {
        let agent = [&self.claude, &self.codex, &self.grok, &self.fx, &self.pi, &self.opencode, &self.antigravity];
        self.github.is_some() && agent.iter().any(|a| a.is_some())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SignedIn {
    /// Who, as the agent's own CLI reports it: GitHub's user name, Codex's
    /// email. Claude's setup token carries no profile scope, so its CLI
    /// cannot say and this is none.
    #[serde(default)]
    pub who: Option<String>,
    /// The plan, as the CLI names it (`plus`, `pro`…). Codex's alone.
    #[serde(default)]
    pub plan: Option<String>,
    pub at: String,
}

/// Codex's account as its own app-server reports it, `account/read` without
/// a refresh, so no token moves and none is read.
/// The server is held open until it answers, then killed; nothing of it may
/// keep Boat's output open, or the command waits out the `sleep`.
const CODEX_ACCOUNT_SH: &str = r#"f=$(mktemp)
{ printf '%s\n' '{"id":0,"method":"initialize","params":{"clientInfo":{"name":"dray","version":"0"}}}' '{"method":"initialized"}' '{"id":1,"method":"account/read","params":{"refreshToken":false}}'; sleep 30; } 2>/dev/null </dev/null | codex app-server >"$f" 2>/dev/null &
p=$!
for _ in $(seq 60); do grep -m1 '"id":1' "$f" && break; sleep 0.5; done
kill $p 2>/dev/null; rm -f "$f"; true"#;

/// Email and plan out of Codex's `account/read` answer, where it has them.
fn codex_account(line: &str) -> (Option<String>, Option<String>) {
    let account = serde_json::from_str::<Value>(line.trim()).ok().and_then(|v| v.pointer("/result/account").cloned());
    let field = |name: &str| {
        account.as_ref().and_then(|a| a.get(name)).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
    };
    (field("email"), field("planType").filter(|p| p != "unknown"))
}

/// Who `agent` is signed in as on sandbox `id`, asked of its own CLI.
async fn signed_in_as(key: &str, id: &str, agent: &str) -> (Option<String>, Option<String>) {
    let ask = |script: &'static str| async move { exec(key, id, script, json!({}), 40).await.ok().map(|r| r.stdout) };
    match agent {
        "gh" => {
            let who = ask("gh api user --jq .login 2>/dev/null").await.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            (who, None)
        }
        "codex" => ask(CODEX_ACCOUNT_SH).await.map(|s| codex_account(&s)).unwrap_or_default(),
        // The Google account agy's own sign-in file names, and nothing else
        // of the file.
        "antigravity" => {
            let script = "python3 -c 'import json,os; print(json.load(open(os.path.expanduser(\"~/.gemini/antigravity-cli/antigravity-oauth-token\"))).get(\"id_token_email\") or \"\")' 2>/dev/null";
            let who = ask(script).await.map(|s| s.trim().to_string()).filter(|s| s.contains('@'));
            (who, None)
        }
        _ => (None, None),
    }
}

const HOME_FILE: &str = "boat-home.json";
static HOME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn home_path() -> Result<std::path::PathBuf, String> {
    Ok(store::config_dir().await.map_err(|e| format!("{e:#}"))?.join(HOME_FILE))
}

async fn read_home() -> Home {
    let Ok(path) = home_path().await else { return Home::default() };
    store::read_json(&path).await.unwrap_or_default()
}

async fn edit_home<T>(change: impl FnOnce(&mut Home) -> T) -> Result<T, String> {
    let _one = HOME.lock().await;
    let _across = store::lock_across_processes(HOME_FILE).await;
    let mut home = read_home().await;
    let out = change(&mut home);
    let body = serde_json::to_string_pretty(&home).map_err(|e| e.to_string())?;
    store::write_atomic(&home_path().await?, body).await.map_err(|e| format!("{e:#}"))?;
    Ok(out)
}

/// What the home sandbox is signed in to. Read off what Dray kept, so the
/// page never wakes a sandbox to draw itself.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_ins() -> SignIns {
    read_home().await.signed_in
}

/// The home sandbox, running: woken where it sleeps, made from Dray's image
/// where there is none or Boat has dropped it. `step` hears which it is
/// doing, for a sign-in to say so.
async fn home_up(key: &str, step: &(impl Fn(&str) + Sync)) -> Result<String, String> {
    if let Some(id) = read_home().await.sandbox {
        match call(key, Method::GET, &format!("/sandboxes/{id}"), None, QUICK).await {
            Ok(answer) => {
                if !sandbox_of(&answer)?.running() {
                    step("Starting sandbox");
                    resume_sandbox(key, &id).await?;
                }
                wait_running(key, &id).await?;
                return Ok(id);
            }
            Err(e) if e.code != "not_found" => return Err(e.into()),
            // Gone, and its sign-ins with it.
            Err(_) => {}
        }
    }
    step("Creating sandbox");
    let (sandbox, _) = create(key, &image(), "Dray sign-ins", &mint_token(), SIZE, false).await?;
    edit_home(|h| *h = Home { sandbox: Some(sandbox.id.clone()), ..Default::default() }).await?;
    wait_running(key, &sandbox.id).await?;
    let dray = dray_on(key, &sandbox.id).await;
    edit_home(|h| h.dray = dray).await?;
    Ok(sandbox.id)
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

/// An agent Settings › Sandboxes signs in on Boat, as [login.sh] names it.
struct Agent {
    id: &'static str,
    label: &'static str,
    bin: &'static str,
    /// What installs it where the sandbox lacks it. GitHub's CLI has no
    /// installer here: Dray's image always carries it.
    harness: Option<Harness>,
    /// Whether its page hands back a code to paste into Dray: Claude's.
    paste: bool,
    /// Its login's command line as [login.sh] runs it, to end that one alone.
    login: &'static str,
}

const AGENTS: [Agent; 8] = [
    Agent { id: "claude", label: "Claude", bin: "claude", harness: Some(Harness::ClaudeCode), paste: true, login: "claude setup-token" },
    Agent { id: "codex", label: "Codex", bin: "codex", harness: Some(Harness::Codex), paste: false, login: "codex login --device-auth" },
    Agent { id: "gh", label: "GitHub", bin: "gh", harness: None, paste: false, login: "gh auth login" },
    Agent { id: "grok", label: "Grok", bin: "grok", harness: Some(Harness::Grok), paste: false, login: "grok login --device-auth" },
    Agent { id: "fx", label: "fx", bin: "fx", harness: Some(Harness::Fx), paste: false, login: "fx login vercel" },
    Agent { id: "pi", label: "pi", bin: "pi", harness: Some(Harness::Pi), paste: false, login: "pi auth login openai-codex" },
    Agent { id: "opencode", label: "OpenCode", bin: "opencode", harness: Some(Harness::OpenCode), paste: false, login: "opencode auth login openai" },
    // Google's page hands back a code, as Claude's does. `agy` has no login
    // subcommand: run bare, it signs in first.
    Agent { id: "antigravity", label: "Antigravity", bin: "agy", harness: Some(Harness::Antigravity), paste: true, login: "agy" },
];

fn agent_of(id: &str) -> Result<&'static Agent, String> {
    AGENTS.iter().find(|a| a.id == id).ok_or_else(|| format!("Dray can't sign in {id} on Boat."))
}

/// Where each vendor's installer puts its binary, for a shell whose `PATH`
/// was read before the install.
const AGENT_DIRS: &str = "$HOME/.local/bin:$HOME/.opencode/bin:$HOME/.grok/bin:$HOME/.fx/bin:$HOME/.pi/bin";

/// Puts `agent` on the sandbox where it is missing, with the vendor's own
/// installer, and notes it added.
async fn ensure_installed(key: &str, id: &str, agent: &Agent, step: &(impl Fn(&str) + Sync)) -> Result<(), String> {
    let find = format!("PATH=\"{AGENT_DIRS}:$PATH\"; command -v \"$DRAY_BIN\" >/dev/null && echo found; true");
    let env = json!({ "DRAY_BIN": agent.bin });
    let found = exec(key, id, &find, env.clone(), 30).await?.stdout.contains("found");
    if !found {
        let harness = agent.harness.ok_or_else(|| format!("{} isn't on the sandbox.", agent.label))?;
        step(&format!("Installing {}", agent.label));
        // Its last line is the installer's reason, where it failed.
        let install = format!(
            "{} >/tmp/dray-install.log 2>&1\n{find}\ngrep -v '^\\s*$' /tmp/dray-install.log | tail -n1 | cut -c1-300",
            harness.unix_install_command()
        );
        let ran = exec(key, id, &install, env, 600).await?;
        if !ran.stdout.lines().any(|l| l == "found") {
            let said = ran.stdout.lines().filter(|l| *l != "found").next_back().unwrap_or_default().trim().to_string();
            return Err(if said.is_empty() { format!("Couldn't install {}.", agent.label) } else { said });
        }
    }
    if !matches!(agent.id, "claude" | "codex" | "gh") {
        edit_home(|h| {
            if !h.signed_in.added.iter().any(|a| a == agent.id) {
                h.signed_in.added.push(agent.id.to_string());
            }
        })
        .await?;
    }
    Ok(())
}

/// Held while a sign-in readies the home sandbox and starts its login, so two
/// at once never make two sandboxes, and a cancelled one has ended before the
/// next begins.
static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What [`open_sign_in`] answers for a sign-in cancelled before its login.
const CANCELLED: &str = "Cancelled.";

/// Starts `agent`'s login on the home sandbox, making, waking and installing
/// as needed, and answers its link and code. `live` is asked once the sandbox
/// is ready: false, and no login starts. Hold [`OPENING`] around it.
async fn open_sign_in(
    key: &str,
    agent: &Agent,
    step: &(impl Fn(&str) + Sync),
    live: &(impl Fn() -> bool + Sync),
) -> Result<(String, BaseSignIn), String> {
    let id = home_up(key, step).await?;
    ensure_installed(key, &id, agent, step).await?;
    if !live() {
        return Err(CANCELLED.into());
    }
    step("Starting sign-in");
    put_file(key, &id, ".cache/dray-login/login.sh", LOGIN_SH).await?;
    exec_detached(key, &id, &format!("bash -l $HOME/.cache/dray-login/login.sh {}", agent.id), json!({})).await?;
    // Only the files the script writes for this are read.
    let script = r#"
d="$HOME/.cache/dray-login/$DRAY_AGENT"
for _ in $(seq 100); do [ -s "$d/url" ] || [ -s "$d/status" ] && break; sleep 1; done
[ -s "$d/url" ] && printf 'url=%s\n' "$(cat "$d/url")"
[ -s "$d/code" ] && printf 'code=%s\n' "$(cat "$d/code")"
[ -s "$d/error" ] && printf 'error=%s\n' "$(head -c 300 "$d/error")"
true
"#;
    let ran = exec(key, &id, script, json!({ "DRAY_AGENT": agent.id }), 130).await?;
    let field = |name: &str| ran.stdout.lines().find_map(|l| l.strip_prefix(&format!("{name}=")).map(str::to_string));
    let Some(url) = field("url").filter(|u| u.starts_with("https://")) else {
        return Err(field("error").unwrap_or_else(|| "The sign-in didn't show a link.".into()));
    };
    Ok((id, BaseSignIn { url, code: field("code") }))
}

/// Starts `agent`'s own login on the home sandbox and answers its link and
/// code. The app since #1906 uses [`boat_sign_in_start`], which says each
/// step as it goes; this stays for an app before it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in(agent: String) -> Result<BaseSignIn, String> {
    let agent = agent_of(&agent)?;
    let key = key().await?;
    let _one = OPENING.lock().await;
    Ok(open_sign_in(&key, agent, &|_: &str| {}, &|| true).await?.1)
}

async fn home_sandbox() -> Result<String, String> {
    read_home().await.sandbox.ok_or_else(|| "Start the sign-in again.".into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum SignInState {
    /// Making the sandbox ready and starting the login.
    Working,
    /// On the reader, at the login's page.
    Waiting,
    /// A pasted code on its way to the login.
    Checking,
    Done,
    Failed,
}

/// One sign-in as its dialog draws it, read with [`boat_sign_in_progress`].
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SignInProgress {
    pub agent: String,
    /// The step it is on, labelled for the dialog: "Creating sandbox".
    pub step: String,
    pub state: SignInState,
    pub url: Option<String>,
    pub code: Option<String>,
    /// Whether the page gives back a code to paste here.
    pub paste: bool,
    /// Why it failed: Boat's words, or the login's own.
    pub error: Option<String>,
}

/// The sign-in under way here, one at a time, and its generation: a new
/// start or a cancel moves it on, and a step from an older one is dropped.
static PROGRESS: std::sync::Mutex<(u64, Option<SignInProgress>)> = std::sync::Mutex::new((0, None));
/// When a waiting sign-in last asked the sandbox, so polling stays cheap.
static ASKED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

fn progress() -> Option<SignInProgress> {
    PROGRESS.lock().unwrap().1.clone()
}

/// Changes sign-in `generation`'s progress; false once a newer one took over.
fn advance(generation: u64, change: impl FnOnce(&mut SignInProgress)) -> bool {
    let mut held = PROGRESS.lock().unwrap();
    match (held.0 == generation, held.1.as_mut()) {
        (true, Some(p)) => {
            change(p);
            true
        }
        _ => false,
    }
}

fn live_generation() -> u64 {
    PROGRESS.lock().unwrap().0
}

/// Starts `agent`'s sign-in and answers at once; the dialog follows it with
/// [`boat_sign_in_progress`]. One already under way for `agent` is answered
/// rather than started twice; one for another agent is left to the reader.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_start(agent: String) -> Result<SignInProgress, String> {
    let found = agent_of(&agent)?;
    let key = key().await?;
    if let Some(now) = progress().filter(|p| p.agent == agent && !matches!(p.state, SignInState::Done | SignInState::Failed)) {
        return Ok(now);
    }
    let first = SignInProgress {
        agent: agent.clone(),
        step: "Starting sign-in".into(),
        state: SignInState::Working,
        url: None,
        code: None,
        paste: found.paste,
        error: None,
    };
    let generation = {
        let mut held = PROGRESS.lock().unwrap();
        held.0 += 1;
        held.1 = Some(first.clone());
        held.0
    };
    *ASKED.lock().unwrap() = None;
    tokio::spawn(async move {
        let _one = OPENING.lock().await;
        let step = |label: &str| {
            advance(generation, |p| p.step = label.to_string());
        };
        let live = || live_generation() == generation;
        let opened = open_sign_in(&key, found, &step, &live).await;
        let waiting = if found.paste { "Waiting for the code".to_string() } else { format!("Waiting for {}", found.label) };
        let rest = match opened {
            Ok((id, start)) => {
                let kept = advance(generation, |p| {
                    p.step = waiting;
                    p.state = SignInState::Waiting;
                    p.url = Some(start.url);
                    p.code = start.code;
                });
                // Cancelled while its login started: ended here instead.
                if !kept {
                    stop_login(&key, &id, found).await;
                }
                !kept
            }
            // A newer sign-in, waiting on the lock, wants the sandbox up.
            Err(e) if e == CANCELLED => progress().is_none(),
            Err(e) => advance(generation, |p| {
                p.state = SignInState::Failed;
                p.error = Some(e);
            }),
        };
        if rest {
            if let Some(id) = read_home().await.sandbox {
                rest_home(&key, &id).await;
            }
        }
    });
    Ok(first)
}

/// The sign-in under way here, none where there is none. While it waits on
/// the reader, the sandbox is asked how it stands at most every 3 seconds.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_progress() -> Result<Option<SignInProgress>, String> {
    let Some(now) = progress() else { return Ok(None) };
    if now.state != SignInState::Waiting {
        return Ok(Some(now));
    }
    {
        let mut asked = ASKED.lock().unwrap();
        if asked.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
            return Ok(Some(now));
        }
        *asked = Some(std::time::Instant::now());
    }
    let generation = live_generation();
    let (key, id) = (key().await?, home_sandbox().await?);
    match settle(&key, &id, &now.agent).await? {
        Settled::Waiting => {}
        Settled::Done => {
            advance(generation, |p| {
                p.state = SignInState::Done;
                p.step = "Signed in".into();
            });
        }
        Settled::Failed(why) => {
            advance(generation, |p| {
                p.state = SignInState::Failed;
                p.error = Some(why);
            });
        }
    }
    Ok(progress())
}

enum Settled {
    Waiting,
    Done,
    Failed(String),
}

/// Where `agent`'s login on the home sandbox stands. A finished one is
/// noted, and the sandbox stopped once no sign-in is left running on it.
async fn settle(key: &str, id: &str, agent: &str) -> Result<Settled, String> {
    let script = "d=\"$HOME/.cache/dray-login/$DRAY_AGENT\"; cat \"$d/status\" 2>/dev/null || echo waiting; echo; head -c 300 \"$d/error\" 2>/dev/null; true";
    let ran = exec(key, id, script, json!({ "DRAY_AGENT": agent }), 30).await?;
    let mut lines = ran.stdout.lines();
    let settled = match lines.next().unwrap_or_default().trim() {
        "done" => Settled::Done,
        "failed" => {
            let why = lines.map(str::trim).find(|l| !l.is_empty()).unwrap_or("The sign-in didn't finish.");
            Settled::Failed(why.to_string())
        }
        _ => return Ok(Settled::Waiting),
    };
    if matches!(settled, Settled::Done) {
        let (who, plan) = signed_in_as(key, id, agent).await;
        let signed = Some(SignedIn { who, plan, at: now_rfc3339() });
        edit_home(|h| *h.signed_in.slot(agent) = signed).await?;
    }
    rest_home(key, id).await;
    Ok(settled)
}

/// Types the pasted code into the login whose page gave it — Claude's or
/// Antigravity's — through the login's own open pipe, `/proc/<pid>/fd/3`:
/// Boat can retire a new sandbox's home while the login runs, and the path
/// then names a copy nothing reads, so the write timed out. Then Enter on its
/// own: Claude's terminal reads a run with
/// a newline inside as text, and a newline is never Enter there, which left
/// every sign-in waiting out its 15 minutes (#1906).
/// Waits up to a minute for the login's verdict.
/// Every write is bounded, so a login that stopped reading fails here at
/// once (exit 4) rather than holding the command open, and one that drew
/// nothing after the code fails as exit 5: both read as Claude not answering
/// otherwise, a minute on.
const CODE_SH: &str = r#"d="$HOME/.cache/dray-login/$DRAY_AGENT"
pid=$(cat "$d/pid" 2>/dev/null) || exit 3
p=/proc/$pid/fd/3; log=/proc/$pid/fd/4
[ -p "$p" ] || exit 3
before=$(stat -L -c %s "$log" 2>/dev/null || echo 0)
timeout 5 sh -c 'printf "%s" "$DRAY_CODE" > "$1"' _ "$p" || exit 4
sleep 0.3
timeout 5 sh -c 'printf "\r" > "$1"' _ "$p" || exit 4
for _ in $(seq 60); do [ -s "$d/status" ] && break; sleep 1; done
[ -s "$d/status" ] || [ "$(stat -L -c %s "$log" 2>/dev/null || echo 0)" -gt "$before" ] || exit 5
true"#;

/// Hands Claude's sign-in the code its page showed, and waits for Claude's
/// answer: its refusal comes back in its own words.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_code(code: String) -> Result<(), String> {
    let code = code.trim().to_string();
    if code.is_empty() || code.len() > 2000 || code.chars().any(char::is_control) {
        return Err("Paste the code the page showed.".into());
    }
    let (key, id) = (key().await?, home_sandbox().await?);
    // The sign-in under way names whose page gave the code; Claude's where an
    // older app sent one with none recorded.
    let agent = progress()
        .and_then(|p| AGENTS.iter().find(|a| a.id == p.agent && a.paste))
        .unwrap_or(&AGENTS[0]);
    let generation = live_generation();
    advance(generation, |p| {
        p.state = SignInState::Checking;
        p.step = "Checking code".into();
        p.error = None;
    });
    let sent = exec(&key, &id, CODE_SH, json!({ "DRAY_CODE": code, "DRAY_AGENT": agent.id }), 90).await;
    let outcome = match sent {
        Ok(ran) if ran.exit == 3 => Settled::Failed("That sign-in has ended. Start it again.".into()),
        Ok(ran) if ran.exit == 4 || ran.exit == 5 => {
            Settled::Failed(format!("{}'s sign-in didn't take the code. Start it again.", agent.label))
        }
        Ok(_) => settle(&key, &id, agent.id).await?,
        Err(e) => Settled::Failed(e),
    };
    match outcome {
        Settled::Done => {
            advance(generation, |p| {
                p.state = SignInState::Done;
                p.step = "Signed in".into();
            });
            Ok(())
        }
        Settled::Waiting => {
            let why = format!("{} didn't answer. Start the sign-in again.", agent.label);
            stop_login(&key, &id, agent).await;
            rest_home(&key, &id).await;
            advance(generation, |p| {
                p.state = SignInState::Failed;
                p.error = Some(why.clone());
            });
            Err(why)
        }
        Settled::Failed(why) => {
            advance(generation, |p| {
                p.state = SignInState::Failed;
                p.error = Some(why.clone());
            });
            Err(why)
        }
    }
}

/// Where `agent`'s sign-in stands: `waiting`, `done` or `failed`. The app
/// since #1906 reads [`boat_sign_in_progress`]; this stays for one before it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_state(agent: String) -> Result<String, String> {
    agent_of(&agent)?;
    let (key, id) = (key().await?, home_sandbox().await?);
    Ok(match settle(&key, &id, &agent).await? {
        Settled::Waiting => "waiting",
        Settled::Done => "done",
        Settled::Failed(_) => "failed",
    }
    .into())
}

/// Stops the home sandbox once no sign-in runs on it. Best effort: Boat's
/// own auto-stop catches one left running.
async fn rest_home(key: &str, id: &str) {
    let busy = exec(key, id, "pgrep -f dray-login/login.sh >/dev/null && echo busy || true", json!({}), 30).await;
    if busy.is_ok_and(|r| r.stdout.trim() == "busy") {
        return;
    }
    if stop_sandbox(key, id).await.is_ok() {
        let _ = edit_home(|h| h.kept_at = Some(now_rfc3339())).await;
    }
}

/// Ends `agent`'s login on the home sandbox, leaving any other running.
async fn stop_login(key: &str, id: &str, agent: &Agent) {
    let kill = "pkill -f \"dray-login/login.sh $DRAY_AGENT\"; pkill -f \"$DRAY_LOGIN\"; true";
    let _ = exec(key, id, kill, json!({ "DRAY_AGENT": agent.id, "DRAY_LOGIN": agent.login }), 30).await;
}

/// Ends a sign-in the reader closed before it finished. One still making
/// its sandbox is left to finish that, and ends itself before its login.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_cancel() -> Result<(), String> {
    let was = {
        let mut held = PROGRESS.lock().unwrap();
        held.0 += 1;
        held.1.take()
    };
    // One still opening ends itself, holding the lock the next one waits on.
    let Some(was) = was.filter(|p| p.state != SignInState::Working) else { return Ok(()) };
    let (key, id) = (key().await?, home_sandbox().await?);
    if let Ok(agent) = agent_of(&was.agent) {
        stop_login(&key, &id, agent).await;
    }
    rest_home(&key, &id).await;
    Ok(())
}

/// Every repository the GitHub account signed in on the sign-ins sandbox can
/// reach, newest push first: the account a base clones with. Read there,
/// waking the sandbox, and kept ten minutes.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_github_repos() -> Result<Vec<crate::projects::GithubRepo>, String> {
    static READ: std::sync::Mutex<Option<(std::time::Instant, Vec<crate::projects::GithubRepo>)>> = std::sync::Mutex::new(None);
    if read_home().await.signed_in.github.is_none() {
        return Err("Sign in to GitHub first.".into());
    }
    if let Some((at, repos)) = READ.lock().unwrap().as_ref() {
        if at.elapsed() < Duration::from_secs(600) {
            return Ok(repos.clone());
        }
    }
    let key = key().await?;
    let id = {
        let _one = OPENING.lock().await;
        home_up(&key, &|_: &str| {}).await?
    };
    let list = "gh api --paginate 'user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member' --jq '.[] | {slug: .full_name, description}'";
    let ran = exec(&key, &id, list, json!({}), 120).await;
    rest_home(&key, &id).await;
    let ran = ran?;
    if ran.exit != 0 {
        return Err("GitHub didn't list the repos. Sign in to GitHub again.".into());
    }
    let repos: Vec<crate::projects::GithubRepo> =
        ran.stdout.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect();
    *READ.lock().unwrap() = Some((std::time::Instant::now(), repos.clone()));
    Ok(repos)
}

/// The sign-ins sandbox's Dray, for Settings to offer an update: every new
/// base starts as a fork of it, so a base is born on whatever it runs.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatHome {
    /// None where there is no sandbox yet, or one from before Dray read it.
    pub dray: Option<String>,
    pub exists: bool,
    pub updating: bool,
    /// Why the last update failed.
    pub error: Option<String>,
}

/// Whether an update of the sign-ins sandbox runs, and how the last one ended.
static HOME_UPDATE: std::sync::Mutex<(bool, Option<String>)> = std::sync::Mutex::new((false, None));

/// The sign-ins sandbox's Dray release and how its last update ended.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home() -> BoatHome {
    let home = read_home().await;
    let (updating, error) = HOME_UPDATE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    BoatHome { dray: home.dray, exists: home.sandbox.is_some(), updating, error }
}

/// Updates Dray on the sign-ins sandbox in the background, as on a base:
/// woken, `dray update`, its server restarted and checked, stopped again.
/// Its logins stay where they are.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home_update_dray(channel: String, at_least: Option<String>) -> Result<BoatHome, String> {
    let key = key().await?;
    let channel = valid_channel(channel)?;
    if read_home().await.sandbox.is_none() {
        return Err("Sign in on Boat first.".into());
    }
    let running = {
        let mut held = HOME_UPDATE.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *held, (true, None)).0
    };
    if running {
        return Ok(boat_home().await);
    }
    tokio::spawn(async move {
        let done = async {
            let id = {
                let _one = OPENING.lock().await;
                home_up(&key, &|_: &str| {}).await?
            };
            let ran = update_dray_on(&key, &id, &channel, at_least.as_deref()).await;
            rest_home(&key, &id).await;
            let version = ran?;
            edit_home(|h| h.dray = Some(version)).await
        }
        .await;
        *HOME_UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = (false, done.err());
    });
    Ok(boat_home().await)
}

// Bases.

/// One app of a project, as the setup page lists it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BaseApp {
    pub name: String,
    pub path: String,
    pub enabled: bool,
    #[serde(default)]
    pub build: String,
    #[serde(default)]
    pub test: String,
}

/// A project's base setup as saved: the fields of Cloud's, env by name alone.
/// The values live in this server's credentials, never beside the setup.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BaseSetup {
    pub branch: String,
    pub runtime: String,
    pub install: String,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub apps: Vec<BaseApp>,
    #[serde(default)]
    pub env: Vec<String>,
}

/// One env var as the setup page saves it: `value` none keeps what is saved.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct EnvSave {
    pub name: String,
    #[serde(default)]
    pub value: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SetupSave {
    pub branch: String,
    pub runtime: String,
    pub install: String,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub apps: Vec<BaseApp>,
    #[serde(default)]
    pub env: Vec<EnvSave>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum StepState {
    Waiting,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BuildStep {
    pub name: String,
    #[serde(default)]
    pub detail: Option<String>,
    pub state: StepState,
}

/// A project's base as Settings shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatBase {
    /// `owner/name` on GitHub.
    pub repo: String,
    pub status: BaseStatus,
    #[serde(default)]
    pub setup: Option<BaseSetup>,
    /// The build's steps, the latest build's once it has ended.
    #[serde(default)]
    pub steps: Vec<BuildStep>,
    /// The sandbox a build runs on, while it does.
    #[serde(default)]
    pub sandbox: Option<String>,
    /// The saved snapshot task machines start from, where the plan keeps them.
    #[serde(default)]
    pub snapshot: Option<String>,
    /// The stopped sandbox each task is forked from, where the reader's plan
    /// keeps no saved snapshots ($100 and up since December 2026).
    #[serde(default)]
    pub kept: Option<String>,
    /// When [`Self::kept`] was last stopped. Boat may drop a stopped
    /// sandbox's disk after 14 days, so [`watch`] wakes it well before.
    #[serde(default)]
    pub kept_at: Option<String>,
    /// When the base task machines start from was saved.
    #[serde(default)]
    pub built_at: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// The Dray release on the saved base, read at its save. None for a base
    /// saved before Dray read it, which the app takes for behind.
    #[serde(default)]
    pub dray: Option<String>,
    /// What runs on it now, while `status` is building.
    #[serde(default)]
    pub job: Option<BaseJob>,
    /// When [`watch`] rebuilds it on its own, none for never (Yogesh: "I
    /// might even want to rebuild it every day. At a certain time").
    #[serde(default)]
    pub auto: Option<AutoRebuild>,
    /// When an auto rebuild last started, or the schedule was set: only a
    /// slot after it is due, so setting one never rebuilds at once.
    #[serde(default)]
    pub auto_from: Option<String>,
    /// Apps whose build failed in the last build. One app failing leaves the
    /// rest of the base worth saving, so it is marked here, not the build.
    #[serde(default)]
    pub failed_apps: Vec<AppFailure>,
}

/// An app whose build failed, by its path in the setup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AppFailure {
    pub path: String,
    /// The command and the last lines it printed.
    pub error: String,
}

/// What a base's sandbox is doing: a build, or Dray alone updated on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum BaseJob {
    Build,
    Auto,
    UpdateDray,
}

/// A base's rebuild schedule, in UTC: the app turns the reader's local day
/// and time into these and back, since the server may sit in any zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AutoRebuild {
    pub every: Every,
    /// Monday 0 to Sunday 6, read for a weekly one alone.
    pub day: u8,
    /// Minutes after midnight.
    pub minute: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum Every {
    Daily,
    Weekly,
}

impl AutoRebuild {
    /// The newest slot at or before `now`.
    fn last_slot(&self, now: chrono::DateTime<chrono::Utc>) -> chrono::DateTime<chrono::Utc> {
        use chrono::{Datelike, Duration as D, Timelike};
        let midnight = now - D::seconds(i64::from(now.num_seconds_from_midnight())) - D::nanoseconds(i64::from(now.nanosecond()));
        let mut slot = midnight + D::minutes(i64::from(self.minute));
        let period = match self.every {
            Every::Daily => D::days(1),
            Every::Weekly => {
                slot -= D::days(i64::from(now.weekday().num_days_from_monday()) - i64::from(self.day));
                D::days(7)
            }
        };
        while slot > now {
            slot -= period;
        }
        while slot + period <= now {
            slot += period;
        }
        slot
    }
}

impl BoatBase {
    /// Whether there is a base for tasks to start from, whatever a later build did.
    fn ready(&self) -> bool {
        self.snapshot.is_some() || self.kept.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum BaseStatus {
    /// A setup is saved and no base built from it yet.
    Setup,
    Building,
    /// Built: new tasks start from it.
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
    if let Some(sink) = SINK.get() {
        let _ = sink.emit(BASES_CHANGED, ());
    }
    Ok(out)
}

/// Said on every write of the bases file, so a Sandboxes page follows a build
/// it did not start: one from the CLI, an agent's, an auto rebuild. The page
/// polled only a build it had already seen running.
pub const BASES_CHANGED: &str = "boat_bases_changed";
/// Where [`BASES_CHANGED`] goes: this server's clients, set by [`watch`].
static SINK: std::sync::OnceLock<crate::sink::Sink> = std::sync::OnceLock::new();

/// Edits `repo`'s base in place, making one where there is none.
async fn edit_base(repo: &str, change: impl FnOnce(&mut BoatBase)) -> Result<BoatBase, String> {
    edit_bases(|bases| {
        let at = match bases.iter().position(|b| b.repo.eq_ignore_ascii_case(repo)) {
            Some(at) => at,
            None => {
                bases.push(BoatBase {
                    repo: repo.to_string(),
                    status: BaseStatus::Setup,
                    setup: None,
                    steps: Vec::new(),
                    sandbox: None,
                    snapshot: None,
                    kept: None,
                    kept_at: None,
                    built_at: None,
                    error: None,
                    dray: None,
                    job: None,
                    auto: None,
                    auto_from: None,
                    failed_apps: Vec::new(),
                });
                bases.sort_by(|a, b| a.repo.cmp(&b.repo));
                bases.iter().position(|b| b.repo.eq_ignore_ascii_case(repo)).unwrap_or_default()
            }
        };
        change(&mut bases[at]);
        bases[at].clone()
    })
    .await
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

/// Builds running in this server, by repo, so one can be cancelled and a
/// build this server no longer runs, cut off by a restart, read as failed.
static BUILDS: std::sync::Mutex<Vec<(String, tokio::task::AbortHandle)>> = std::sync::Mutex::new(Vec::new());

fn builds() -> std::sync::MutexGuard<'static, Vec<(String, tokio::task::AbortHandle)>> {
    BUILDS.lock().unwrap_or_else(|e| e.into_inner())
}

fn building_here(repo: &str) -> bool {
    builds().iter().any(|(r, h)| r.eq_ignore_ascii_case(repo) && !h.is_finished())
}

/// Every base. A build this server no longer runs reads as failed.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_bases() -> Result<Vec<BoatBase>, String> {
    let orphans: Vec<String> = read_bases()
        .await
        .into_iter()
        .filter(|b| b.status == BaseStatus::Building && !building_here(&b.repo))
        .map(|b| b.repo)
        .collect();
    for repo in orphans {
        edit_base(&repo, |b| {
            b.status = BaseStatus::Failed;
            b.job = None;
            b.error = Some("The build stopped with its server.".into());
            for step in &mut b.steps {
                if step.state == StepState::Running {
                    step.state = StepState::Failed;
                }
            }
        })
        .await?;
    }
    Ok(read_bases().await)
}

fn env_key(repo: &str) -> String {
    format!("boat:env:{}", repo.to_ascii_lowercase())
}

async fn read_env(repo: &str) -> std::collections::BTreeMap<String, String> {
    crate::issues::credential(&env_key(repo)).await.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Saves `repo`'s setup. Env values go to this server's credentials, owner
/// only; a variable sent with no value keeps the one saved.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_save_setup(repo: String, setup: SetupSave) -> Result<BoatBase, String> {
    if !valid_repo(&repo) {
        return Err("That isn't a GitHub repo.".into());
    }
    let saved = read_env(&repo).await;
    let mut env = std::collections::BTreeMap::new();
    let mut names = Vec::new();
    for var in setup.env {
        let name = var.name.trim().to_string();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') || names.contains(&name) {
            continue;
        }
        let value = var.value.or_else(|| saved.get(&name).cloned()).unwrap_or_default();
        env.insert(name.clone(), value);
        names.push(name);
    }
    let body = serde_json::to_string(&env).map_err(|e| e.to_string())?;
    crate::issues::set_credential(&env_key(&repo), (!env.is_empty()).then_some(body.as_str())).await?;
    let next = BaseSetup {
        branch: setup.branch,
        runtime: setup.runtime,
        install: setup.install,
        workspace: setup.workspace,
        apps: setup.apps,
        env: names,
    };
    edit_base(&repo, |b| b.setup = Some(next)).await
}

/// `repo`'s env values, for the setup page's eye. They never leave this
/// server otherwise but for a build's sandbox.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_reveal(repo: String) -> std::collections::BTreeMap<String, String> {
    read_env(&repo).await
}

/// Steps before the apps' builds: Sandbox, Clone, Sign-ins, Install.
const FIRST_APP_STEP: usize = 4;

/// The apps a build builds: switched on and naming a build.
fn buildable(setup: &BaseSetup) -> Vec<&BaseApp> {
    setup.apps.iter().filter(|a| a.enabled && !a.build.trim().is_empty()).collect()
}

/// The steps a build shows, in order: one per app built, its path beside it.
fn plan(repo: &str, setup: &BaseSetup) -> Vec<BuildStep> {
    let name = repo.rsplit('/').next().unwrap_or(repo);
    let step = |name: String, detail: Option<String>| BuildStep { name, detail, state: StepState::Waiting };
    let mut steps = vec![
        step("Sandbox".into(), None),
        step(format!("Clone {name}"), None),
        step("Sign-ins".into(), None),
        step("Install".into(), Some(setup.install.clone()).filter(|s| !s.is_empty())),
    ];
    for app in buildable(setup) {
        steps.push(step(format!("Build {}", app.name), Some(app.path.clone()).filter(|p| p != ".")));
    }
    steps.push(step("Save base".into(), None));
    steps
}

/// Starts building `repo`'s base from its saved setup and answers at once;
/// [`boat_bases`] reads it on. `current` builds on the base there is, else
/// fresh from the reader's sign-ins.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_build(repo: String, current: bool) -> Result<BoatBase, String> {
    let key = key().await?;
    if !read_home().await.signed_in.ready_for_bases() {
        return Err("Sign in to GitHub and an agent first.".into());
    }
    start(key, repo, BaseJob::Build, Work::Build { current }).await
}

/// Updates Dray alone on `repo`'s base and saves it again, the project left
/// as it was built. `channel` is the app's; `at_least` the release it saw
/// out there, which the update must reach.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_update_dray(repo: String, channel: String, at_least: Option<String>) -> Result<BoatBase, String> {
    let key = key().await?;
    start(key, repo, BaseJob::UpdateDray, Work::Dray { channel: valid_channel(channel)?, at_least }).await
}

/// Sets `repo`'s auto rebuild, or turns it off with none. Only slots from
/// now on count, so a time already past today waits for the next one.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_set_auto(repo: String, auto: Option<AutoRebuild>) -> Result<BoatBase, String> {
    if base_of(&read_bases().await, &repo).is_none() {
        return Err("That project has no base.".into());
    }
    if auto.is_some_and(|a| a.day > 6 || a.minute >= 24 * 60) {
        return Err("That isn't a time of the week.".into());
    }
    let now = now_rfc3339();
    edit_base(&repo, |b| {
        b.auto = auto;
        b.auto_from = Some(now);
    })
    .await
}

fn valid_channel(channel: String) -> Result<String, String> {
    match channel.as_str() {
        "stable" | "beta" => Ok(channel),
        _ => Err(format!("{channel} isn't a Dray channel")),
    }
}

enum Work {
    Build { current: bool },
    Dray { channel: String, at_least: Option<String> },
}

/// Held from the check that no job runs on a base to that job's handle
/// landing in [`BUILDS`], so two starts can't both pass it.
static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Starts `work` on `repo`'s base in the background, one job per base.
async fn start(key: String, repo: String, job: BaseJob, work: Work) -> Result<BoatBase, String> {
    let _one = STARTING.lock().await;
    if building_here(&repo) {
        return Err("That base is building already.".into());
    }
    let base = base_of(&read_bases().await, &repo).cloned().ok_or("Save the setup first.")?;
    let setup = base.setup.clone().ok_or("Save the setup first.")?;
    // A cheap model helps where this server has one: before a base's first
    // build, and once after a build some app failed.
    let helper = match &work {
        Work::Build { .. } => assist::assistant().await,
        Work::Dray { .. } => None,
    };
    let precheck = helper.is_some() && base.built_at.is_none();
    let steps = match &work {
        Work::Build { .. } if precheck => {
            let mut steps = vec![BuildStep { name: "Precheck".into(), detail: None, state: StepState::Waiting }];
            steps.extend(plan(&repo, &setup));
            steps
        }
        Work::Build { .. } => plan(&repo, &setup),
        Work::Dray { .. } if base.ready() => dray_plan(),
        Work::Dray { .. } => return Err("Build the base first.".into()),
    };
    let fresh = matches!(work, Work::Build { .. });
    let started = edit_base(&repo, |b| {
        b.status = BaseStatus::Building;
        b.job = Some(job);
        b.steps = steps;
        b.sandbox = None;
        b.error = None;
        if fresh {
            b.failed_apps.clear();
        }
    })
    .await?;
    let task = tokio::spawn({
        let repo = repo.clone();
        async move {
            let done = match &work {
                Work::Build { current } => assisted(&key, &repo, setup, *current && base.ready(), helper, precheck).await,
                Work::Dray { channel, at_least } => update_base_dray(&key, &repo, channel, at_least.as_deref()).await,
            };
            if done.is_err() {
                let sandbox = base_of(&read_bases().await, &repo).and_then(|b| b.sandbox.clone());
                if let Some(id) = sandbox {
                    delete_soon(&key, &id).await;
                }
            }
            let _ = edit_base(&repo, |b| {
                b.job = None;
                let Err(e) = done else { return };
                b.status = BaseStatus::Failed;
                b.sandbox = None;
                b.error = Some(e);
                for step in &mut b.steps {
                    if step.state == StepState::Running {
                        step.state = StepState::Failed;
                    }
                }
            })
            .await;
        }
    });
    builds().push((repo, task.abort_handle()));
    Ok(started)
}

/// Moves step `at` of `repo`'s build to `state`, and the one before it done.
async fn step_to(repo: &str, at: usize, state: StepState, detail: Option<String>) -> Result<(), String> {
    edit_base(repo, |b| {
        if let Some(step) = b.steps.get_mut(at) {
            step.state = state;
            if detail.is_some() {
                step.detail = detail;
            }
        }
    })
    .await
    .map(drop)
}

/// A running sandbox to build `repo`'s base on, and where it came from: the
/// base there is where `current`, else the reader's sign-ins, else Dray's
/// bare image. Noted on the base, so a failure deletes it.
async fn base_sandbox(key: &str, repo: &str, base: &BoatBase, current: bool) -> Result<(String, &'static str), String> {
    let home = read_home().await.sandbox;
    let size = base_size().await;
    let made = if current && base.kept.is_some() {
        fork_raw(key, base.kept.as_deref().unwrap_or_default(), &size).await.map(|id| (id, "From base"))
    } else if current && base.snapshot.is_some() {
        let snapshot = base.snapshot.as_deref().unwrap_or_default();
        create(key, snapshot, &format!("{repo} base"), &mint_token(), &size, false).await.map(|made| (made.0.id, "From base"))
    } else if let Some(home) = home {
        fork_raw(key, &home, &size).await.map(|id| (id, "From Boat"))
    } else {
        create(key, &image(), &format!("{repo} base"), &mint_token(), &size, false).await.map(|made| (made.0.id, "None"))
    };
    let (id, from) = match made {
        Ok(made) => made,
        Err(e) => return Err(Box::pin(size_refusal(key, &size, e)).await),
    };
    edit_base(repo, |b| b.sandbox = Some(id.clone())).await?;
    wait_running(key, &id).await?;
    Ok((id, from))
}

/// A build with a cheap model's help where `helper` names one: the precheck
/// first where asked, then the build, then — where an app failed — one auto
/// fix and one rebuild on the base just saved. Either step failing costs only
/// its help: the build goes on, and a failed app keeps its Fix button.
async fn assisted(
    key: &str,
    repo: &str,
    mut setup: BaseSetup,
    current: bool,
    helper: Option<crate::session::Harness>,
    precheck: bool,
) -> Result<(), String> {
    let mut lead = 0;
    if let Some(harness) = helper.filter(|_| precheck) {
        step_to(repo, 0, StepState::Running, None).await?;
        let said = match assist::precheck(harness, repo, &setup).await {
            Ok(Some((next, said))) => {
                edit_base(repo, |b| b.setup = Some(next.clone())).await?;
                setup = next;
                said
            }
            Ok(None) => "Nothing to add".into(),
            Err(e) => {
                eprintln!("[boat] precheck of {repo}: {e}");
                "Skipped".into()
            }
        };
        step_to(repo, 0, StepState::Done, Some(said)).await?;
        lead = 1;
    }
    build(key, repo, &setup, current, lead).await?;

    let Some(harness) = helper else { return Ok(()) };
    let failures = base_of(&read_bases().await, repo).map(|b| b.failed_apps.clone()).unwrap_or_default();
    if failures.is_empty() {
        return Ok(());
    }
    // A quiet step at the foot of the list while the model reads the errors.
    edit_base(repo, |b| {
        b.status = BaseStatus::Building;
        b.steps.push(BuildStep { name: "Auto fix".into(), detail: None, state: StepState::Running });
    })
    .await?;
    let fixed = assist::auto_fix(harness, repo, &setup, &failures).await;
    let (next, said) = match fixed {
        Ok(Some(found)) => found,
        outcome => {
            if let Err(e) = outcome {
                eprintln!("[boat] auto fix of {repo}: {e}");
            }
            // Nothing to try: the base stays as saved, its failed apps on Fix.
            return edit_base(repo, |b| {
                b.status = BaseStatus::Ready;
                if let Some(step) = b.steps.last_mut() {
                    step.state = StepState::Done;
                    step.detail = Some("No fix found".into());
                }
            })
            .await
            .map(drop);
        }
    };
    // One rebuild, on the base just saved, led by the fix it tries.
    edit_base(repo, |b| {
        b.setup = Some(next.clone());
        b.failed_apps.clear();
        b.steps = std::iter::once(BuildStep { name: "Auto fix".into(), detail: Some(said), state: StepState::Done })
            .chain(plan(repo, &next))
            .collect();
    })
    .await?;
    build(key, repo, &next, true, 1).await
}

/// Runs `setup`'s build on `repo`'s base, its steps `lead` places down the
/// list where a precheck or an auto fix heads it.
async fn build(key: &str, repo: &str, setup: &BaseSetup, current: bool, lead: usize) -> Result<(), String> {
    let base = base_of(&read_bases().await, repo).cloned().ok_or("That base is gone.")?;
    let step_to = |at: usize, state: StepState, detail: Option<String>| step_to(repo, lead + at, state, detail);

    step_to(0, StepState::Running, None).await?;
    let (id, from) = base_sandbox(key, repo, &base, current).await?;
    step_to(0, StepState::Done, None).await?;

    step_to(1, StepState::Running, None).await?;
    // No branch named is the repo's default, which a fresh clone is on.
    let clone = format!(
        "{CLONE_SH}\ncd \"$HOME/dray/$n\" && git fetch -q origin && if [ -n \"$DRAY_BRANCH\" ]; then git checkout -q \"$DRAY_BRANCH\" && git pull -q --ff-only origin \"$DRAY_BRANCH\"; else git pull -q --ff-only; fi"
    );
    let ran = exec(key, &id, &clone, json!({ "DRAY_REPO": repo, "DRAY_BRANCH": setup.branch.trim() }), 300).await?;
    if ran.exit != 0 {
        return Err(format!("Couldn't clone {repo}. Sign in to GitHub for a private repo."));
    }
    step_to(1, StepState::Done, None).await?;

    step_to(2, StepState::Done, Some(from.to_string())).await?;

    step_to(3, StepState::Running, None).await?;
    if !setup.install.trim().is_empty() {
        run_step(key, &id, repo, "install", &setup.install).await?;
    }
    step_to(3, StepState::Done, None).await?;

    // An app that fails to build is marked and passed over: the install and
    // every other app still make a base worth starting tasks from.
    let apps = buildable(setup);
    for (i, app) in apps.iter().enumerate() {
        let at = FIRST_APP_STEP + i;
        step_to(at, StepState::Running, None).await?;
        match run_step(key, &id, repo, &format!("build-{i}"), &app.build).await {
            Ok(()) => step_to(at, StepState::Done, None).await?,
            Err(error) => {
                let path = app.path.clone();
                edit_base(repo, |b| {
                    if let Some(step) = b.steps.get_mut(lead + at) {
                        step.state = StepState::Failed;
                    }
                    b.failed_apps.push(AppFailure { path, error });
                })
                .await?;
            }
        }
    }

    step_to(FIRST_APP_STEP + apps.len(), StepState::Running, None).await?;
    save(key, repo, &base, &id).await
}

/// The steps an Update Dray shows, in order.
fn dray_plan() -> Vec<BuildStep> {
    let step = |name: &str| BuildStep { name: name.into(), detail: None, state: StepState::Waiting };
    vec![step("Sandbox"), step("Update Dray"), step("Save base")]
}

/// Updates Dray on a copy of `repo`'s base and saves that as the base, with
/// no clone or install: the project stays as it was built.
async fn update_base_dray(key: &str, repo: &str, channel: &str, at_least: Option<&str>) -> Result<(), String> {
    let base = base_of(&read_bases().await, repo).cloned().ok_or("That base is gone.")?;
    step_to(repo, 0, StepState::Running, None).await?;
    let (id, from) = base_sandbox(key, repo, &base, true).await?;
    step_to(repo, 0, StepState::Done, Some(from.to_string())).await?;

    step_to(repo, 1, StepState::Running, None).await?;
    // A fork of a kept base carries the sealed disk with no serve token, and
    // the image's server waits for one before it starts. Seal takes it again.
    put_file(key, &id, ".dray/serve-token", &mint_token()).await?;
    put_file(key, &id, ".dray/cloud.json", "{}").await?;
    let version = update_dray_on(key, &id, channel, at_least).await?;
    step_to(repo, 1, StepState::Done, Some(version)).await?;

    step_to(repo, 2, StepState::Running, None).await?;
    save(key, repo, &base, &id).await
}

/// Runs `dray update` on a sandbox, restarts its server onto the new binary
/// and waits for it, then prints the release now there. A server writes
/// `serve-port` once it listens, so its coming back is the check that the
/// new one started.
const UPDATE_SH: &str = r#"export PATH="$HOME/.local/bin:$PATH"
log=$(mktemp)
dray update --channel "$DRAY_CHANNEL" >"$log" 2>&1 || { tail -n 3 "$log"; rm -f "$log"; exit 1; }
rm -f "$log" "$HOME/.dray/serve-port"
systemctl --user daemon-reload 2>/dev/null
systemctl --user restart dray 2>/dev/null || { dray server stop; dray server start; } >/dev/null 2>&1
for _ in $(seq 90); do [ -s "$HOME/.dray/serve-port" ] && break; sleep 1; done
[ -s "$HOME/.dray/serve-port" ] || { echo "Dray's server didn't start after the update."; exit 2; }
dray-serve --version"#;

/// Updates Dray on sandbox `id` on `channel` and answers the release it
/// landed, which must reach `at_least` where one is named.
async fn update_dray_on(key: &str, id: &str, channel: &str, at_least: Option<&str>) -> Result<String, String> {
    let ran = exec(key, id, UPDATE_SH, json!({ "DRAY_CHANNEL": channel }), 420).await?;
    let said = ran.stdout.trim();
    if ran.exit != 0 {
        return Err(if said.is_empty() { "Couldn't update Dray.".into() } else { format!("Couldn't update Dray: {said}") });
    }
    let version = said.lines().last().and_then(release_of).ok_or("Dray's server didn't say its version.")?;
    if let Some(want) = at_least.filter(|want| behind(&version, want)) {
        return Err(format!("Dray is still {version} after the update, not {want}."));
    }
    Ok(version)
}

/// The release out of `dray-serve --version`'s line. A local build says
/// `dev`, which is no release.
fn release_of(line: &str) -> Option<String> {
    let version = line.trim().strip_prefix("dray-serve ")?.trim();
    semver::Version::parse(version).ok().map(|_| version.to_string())
}

/// Whether release `have` is older than `want`. Unreadable reads as not.
fn behind(have: &str, want: &str) -> bool {
    match (semver::Version::parse(have), semver::Version::parse(want)) {
        (Ok(have), Ok(want)) => have < want,
        _ => false,
    }
}

/// The Dray release on sandbox `id`, where it says one.
async fn dray_on(key: &str, id: &str) -> Option<String> {
    let ran = exec(key, id, "\"$HOME/.local/bin/dray-serve\" --version 2>/dev/null", json!({}), 30).await.ok()?;
    ran.stdout.lines().last().and_then(release_of)
}

/// Seals sandbox `id` and saves it as `repo`'s base: a saved snapshot where
/// the plan keeps them, else the sandbox itself, stopped. The base before it
/// goes once the new one is saved.
async fn save(key: &str, repo: &str, base: &BoatBase, id: &str) -> Result<(), String> {
    let dray = dray_on(key, id).await;
    let sealed = exec(key, id, SEAL_SH, json!({}), 120).await?;
    if !sealed.stdout.contains("sealed") {
        return Err("Couldn't ready the base to save.".into());
    }
    let mut snapshot = None;
    if keeps_saved_snapshots(key).await {
        let name = snapshot_name(repo);
        // A name is the account's once, so the last build's goes first.
        if base.snapshot.is_some() {
            match call(key, Method::DELETE, &format!("/saved-snapshots/{name}"), None, QUICK).await {
                Ok(_) => {}
                Err(e) if e.code == "not_found" => {}
                Err(e) => return Err(e.into()),
            }
            edit_base(repo, |b| b.snapshot = None).await?;
        }
        let body = json!({ "sandboxId": id, "name": name });
        match call(key, Method::POST, "/saved-snapshots", Some(body), Duration::from_secs(120)).await {
            Ok(_) => {
                saved_snapshot(key, &name).await?;
                snapshot = Some(name);
            }
            Err(e) if e.code == "plan_required" => {}
            Err(e) => return Err(e.into()),
        }
    }
    let old_kept = base.kept.clone();
    match &snapshot {
        Some(_) => delete_sandbox(key, id).await?,
        None => stop_sandbox(key, id).await?,
    }
    if let Some(old) = old_kept.filter(|old| old != id) {
        let _ = delete_sandbox(key, &old).await;
    }
    let now = now_rfc3339();
    edit_base(repo, |b| {
        b.status = BaseStatus::Ready;
        b.sandbox = None;
        b.kept = snapshot.is_none().then(|| id.to_string());
        b.kept_at = snapshot.is_none().then(|| now.clone());
        b.snapshot = snapshot.clone();
        b.built_at = Some(now.clone());
        b.error = None;
        if dray.is_some() {
            b.dray = dray.clone();
        }
        // An app's failed build stays failed on a saved base.
        for step in b.steps.iter_mut().filter(|s| s.state != StepState::Failed) {
            step.state = StepState::Done;
        }
    })
    .await
    .map(drop)
}

/// Waits for Boat to finish saving snapshot `name`, up to 20 minutes.
async fn saved_snapshot(key: &str, name: &str) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20 * 60);
    loop {
        if let Ok(answer) = call(key, Method::GET, &format!("/saved-snapshots/{name}"), None, QUICK).await {
            let snapshot = answer.get("snapshot").unwrap_or(&answer);
            match snapshot.get("status").and_then(Value::as_str) {
                Some("ready") => return Ok(()),
                Some("failed") => {
                    let why = snapshot.get("error").and_then(Value::as_str).unwrap_or("Boat couldn't save it.");
                    return Err(why.to_string());
                }
                _ => {}
            }
        }
        if tokio::time::Instant::now() > deadline {
            return Err("Boat took too long to save the base.".into());
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Runs `command` on a build's sandbox in the project's clone, with the
/// project's env vars, and waits for it, up to 30 minutes. Values ride the
/// command's environment, which Boat keeps out of its history, and a failure
/// reports the output's tail with each value masked.
async fn run_step(key: &str, id: &str, repo: &str, step: &str, command: &str) -> Result<(), String> {
    let env = read_env(repo).await;
    put_file(key, id, ".cache/dray-base/run.sh", RUN_SH).await?;
    let mut vars = serde_json::Map::new();
    for (name, value) in &env {
        vars.insert(name.clone(), Value::String(value.clone()));
    }
    vars.insert("DRAY_REPO".into(), Value::String(repo.to_string()));
    vars.insert("DRAY_CMD".into(), Value::String(command.to_string()));
    exec_detached(key, id, &format!("bash -l $HOME/.cache/dray-base/run.sh {step}"), Value::Object(vars)).await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30 * 60);
    let read = format!("cat \"$HOME/.cache/dray-base/{step}.status\" 2>/dev/null || echo running");
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        match exec(key, id, &read, json!({}), 30).await?.stdout.trim() {
            "done" => return Ok(()),
            "failed" => break,
            _ if tokio::time::Instant::now() > deadline => return Err(format!("{command} took over 30 minutes.")),
            _ => {}
        }
    }
    // The first lines naming an error, then the last few: a stack trace alone
    // filled the tail and hid why (pnpm's `ERR_PNPM_…` sat above it).
    let log = format!("\"$HOME/.cache/dray-base/{step}.log\"");
    let read = format!(
        "{{ grep -m 5 -iE '(^|[^a-z])(error|err_)' {log}; tail -n 5 {log}; }} | grep -v '^ *at ' | awk '!seen[$0]++' | cut -c1-300"
    );
    let tail = exec(key, id, &read, json!({}), 30).await?.stdout;
    let mut said = tail.trim().to_string();
    for value in env.values().filter(|v| v.len() >= 4) {
        said = said.replace(value, "••••");
    }
    Err(if said.is_empty() { format!("{command} failed.") } else { format!("{command} failed: {said}") })
}

/// Stops a build of `repo` this server runs, and deletes its sandbox.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_cancel(repo: String) -> Result<BoatBase, String> {
    let key = key().await?;
    builds().retain(|(r, handle)| {
        let this = r.eq_ignore_ascii_case(&repo);
        if this {
            handle.abort();
        }
        !this
    });
    let base = base_of(&read_bases().await, &repo).cloned().ok_or("That project has no base.")?;
    if let Some(id) = &base.sandbox {
        delete_sandbox(&key, id).await?;
    }
    edit_base(&repo, |b| {
        b.status = if b.ready() { BaseStatus::Ready } else { BaseStatus::Setup };
        b.job = None;
        b.sandbox = None;
        b.steps.clear();
        b.error = None;
    })
    .await
}

/// Whether the reader's plan keeps saved snapshots: a $100 feature since
/// December 2026 (`savedSnapshots` in `/limits?include=features`). Where Boat
/// does not say, the save is tried and its `plan_required` answers.
/// `DRAY_BOAT_FORK_BASES=1` answers no, to try the stopped-sandbox path on an
/// account that has them.
async fn keeps_saved_snapshots(key: &str) -> bool {
    if std::env::var("DRAY_BOAT_FORK_BASES").is_ok_and(|v| v == "1") {
        return false;
    }
    let Ok(limits) = call(key, Method::GET, "/limits?include=features", None, QUICK).await else { return true };
    let feature = limits
        .get("features")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().find(|f| f.get("key").and_then(Value::as_str) == Some("savedSnapshots")));
    feature.and_then(|f| f.get("available")).and_then(Value::as_bool).unwrap_or(true)
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Deletes a base: a build under way, its kept sandbox, its saved snapshot
/// and its env values.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_delete(repo: String) -> Result<(), String> {
    let key = key().await?;
    let Some(base) = base_of(&read_bases().await, &repo).cloned() else { return Ok(()) };
    if base.status == BaseStatus::Building {
        boat_base_cancel(repo.clone()).await?;
    }
    if let Some(id) = &base.kept {
        delete_sandbox(&key, id).await?;
    }
    if let Some(name) = &base.snapshot {
        match call(&key, Method::DELETE, &format!("/saved-snapshots/{name}"), None, QUICK).await {
            Ok(_) => {}
            Err(e) if e.code == "not_found" => {}
            Err(e) => return Err(e.into()),
        }
    }
    crate::issues::set_credential(&env_key(&repo), None).await?;
    edit_bases(|bases| bases.retain(|b| !b.repo.eq_ignore_ascii_case(&repo))).await
}

// Task machines.

/// A new machine for one task in `repo`, from the project's base where it
/// has a ready one, else Dray's image. Answers its machine id once its server
/// answers, so the task can clone onto it straight away. A machine that never
/// answers is deleted, so a retry starts clean.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_start_machine(repo: String, size: Option<String>) -> Result<String, String> {
    if !valid_repo(&repo) {
        return Err("That isn't a GitHub repo.".into());
    }
    let size = match size {
        Some(size) if rank(&size).is_none() => return Err(format!("{size} isn't a Boat size")),
        Some(size) => size,
        None => saved_size().await,
    };
    let key = key().await?;
    let base = base_of(&read_bases().await, &repo).filter(|b| b.ready()).cloned();
    let token = mint_token();
    let kept = base.as_ref().and_then(|b| b.kept.clone()).filter(|_| base.as_ref().is_some_and(|b| b.snapshot.is_none()));
    let (sandbox, subdomain, bare) = match kept {
        Some(kept) => (fork(&key, &kept, &repo, &size).await?, None, false),
        None => {
            let snapshot = base.and_then(|b| b.snapshot);
            let bare = snapshot.is_none();
            let made = create(&key, &snapshot.unwrap_or_else(image), &format!("{repo} task"), &token, &size, true).await;
            let (sandbox, subdomain) = match made {
                Ok(made) => made,
                Err(e) => return Err(Box::pin(size_refusal(&key, &size, e)).await),
            };
            (sandbox, Some(subdomain), bare)
        }
    };
    let forked = subdomain.is_none();
    let started = async {
        up(&key, &sandbox.id).await?;
        // A fork takes no files and carries the base's disk, sealed with no
        // serve token: this machine's own is written now, and its server
        // restarted onto it, since one up first may have minted its own.
        let subdomain = match subdomain {
            Some(subdomain) => subdomain,
            None => get(&key, &sandbox.id).await?.subdomain.ok_or("Boat gave the sandbox no address.")?,
        };
        if forked {
            put_file(&key, &sandbox.id, ".dray/serve-token", &token).await?;
            put_file(&key, &sandbox.id, ".dray/cloud.json", "{}").await?;
            put_file(&key, &sandbox.id, TASK_MARK, TASK_MARK_BODY).await?;
            let restart = "systemctl --user restart dray 2>/dev/null || { dray server stop; dray server start; }";
            exec(&key, &sandbox.id, restart, json!({}), 120).await?;
        }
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

/// A new sandbox forked from `source` at `size`, keeping the logins on its disk.
async fn fork_raw(key: &str, source: &str, size: &str) -> Result<String, Refusal> {
    let body = json!({
        "labels": { "dray": "byo" },
        "ttlSeconds": AWAKE_TTL,
        "noEnv": true,
        // The source's logins are the point of forking it: without this Boat
        // strips credential files from a no-env fork.
        "keepFiles": true,
        "type": size,
    });
    let answer = call(key, Method::POST, &format!("/sandboxes/{source}/fork"), Some(body), Duration::from_secs(120)).await?;
    answer
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| answer.pointer("/sandbox/id").and_then(Value::as_str))
        .map(str::to_string)
        .ok_or_else(|| refused("answered the fork without its id."))
}

/// A task's machine forked from a kept base. A base Boat has dropped for age
/// says so, rather than leaving a failed fork unexplained.
async fn fork(key: &str, base: &str, repo: &str, size: &str) -> Result<Sandbox, String> {
    match fork_raw(key, base, size).await {
        Ok(id) => Ok(Sandbox { id, ..Default::default() }),
        Err(e) if e.code == "snapshot_data_expired" => {
            let _ = edit_base(repo, |b| {
                b.status = BaseStatus::Failed;
                b.kept = None;
                b.kept_at = None;
                b.error = Some("Boat dropped this base after 14 days stopped. Build it again.".into());
            })
            .await;
            Err(format!("{repo}'s base on Boat has expired. Build it again in Settings › Sandboxes."))
        }
        Err(e) => Err(Box::pin(size_refusal(key, size, e)).await),
    }
}

/// How long a kept base may sit stopped before [`watch`] wakes it: well
/// inside Boat's 14 days, so a missed day or two still lands in time.
const KEPT_REFRESH: chrono::TimeDelta = chrono::TimeDelta::days(10);

/// Whether a base kept since `kept_at` is due a wake. An unreadable time is due.
fn refresh_due(kept_at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> bool {
    kept_at
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .is_none_or(|at| now - at.with_timezone(&chrono::Utc) >= KEPT_REFRESH)
}

/// Wakes a stopped sandbox and stops it again, which leaves a new snapshot as
/// its newest and so restarts Boat's 14 days.
async fn wake_and_rest(key: &str, id: &str) -> Result<(), String> {
    if !get(key, id).await?.running() {
        resume_sandbox(key, id).await?;
    }
    wait_running(key, id).await?;
    stop_sandbox(key, id).await
}

/// Wakes each kept base, and the home sandbox, due a refresh. A base being
/// built on is left alone.
async fn refresh_bases(key: &str) {
    let now = chrono::Utc::now();
    let due: Vec<BoatBase> = read_bases()
        .await
        .into_iter()
        .filter(|b| b.status != BaseStatus::Building && b.kept.is_some() && refresh_due(b.kept_at.as_deref(), now))
        .collect();
    for base in due {
        let Some(id) = base.kept.clone() else { continue };
        match wake_and_rest(key, &id).await {
            Ok(()) => {
                let _ = edit_base(&base.repo, |b| b.kept_at = Some(now_rfc3339())).await;
            }
            Err(e) => eprintln!("[byo boat] could not wake {}'s base: {e}", base.repo),
        }
    }
    let home = read_home().await;
    if let Some(id) = home.sandbox.filter(|_| refresh_due(home.kept_at.as_deref(), now)) {
        // Running means in use, a sign-in most likely, and its own stop
        // leaves the fresh snapshot. `rest_home` stops nothing a sign-in
        // started while this woke it, and notes the stop.
        let woken = match get(key, &id).await {
            Ok(sandbox) if sandbox.running() => Ok(false),
            Ok(_) => async {
                resume_sandbox(key, &id).await?;
                wait_running(key, &id).await
            }
            .await
            .map(|()| true),
            Err(e) => Err(e),
        };
        match woken {
            Ok(true) => rest_home(key, &id).await,
            Ok(false) => {}
            Err(e) => eprintln!("[byo boat] could not wake the sign-ins sandbox: {e}"),
        }
    }
}

/// Whether a base's auto rebuild is due: its newest slot came after the
/// schedule was set, the last auto run started and the last build saved, so
/// a rebuild by hand since the slot counts as that slot's. A slot missed
/// while the server was down runs once it is back, and only once.
fn auto_due(base: &BoatBase, now: chrono::DateTime<chrono::Utc>) -> bool {
    let Some(auto) = base.auto else { return false };
    let at = |s: &Option<String>| s.as_deref().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok());
    let since = [at(&base.auto_from), at(&base.built_at)].into_iter().flatten().max();
    since.is_none_or(|since| auto.last_slot(now) > since.with_timezone(&chrono::Utc))
}

/// Whether a turn runs on a task machine cloned from `repo`, read off its
/// sessions' project folder, `~/dray/<name>`. A machine stopped or not
/// answering runs none.
async fn task_running(key: &str, repo: &str) -> bool {
    let name = repo.rsplit('/').next().unwrap_or(repo);
    for saved in byo_machines().await {
        let Some(sandbox) = saved.byo.clone() else { continue };
        if !get(key, &sandbox).await.is_ok_and(|s| s.running()) {
            continue;
        }
        let Some(live) = rows(&saved, false).await else { continue };
        let busy = live.iter().any(|row| {
            let project = row.get("projectPath").and_then(Value::as_str).unwrap_or_default();
            row.get("status").and_then(Value::as_str) == Some("in_progress")
                && project.trim_end_matches('/').rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(name))
        });
        if busy {
            return true;
        }
    }
    false
}

/// Starts the first auto rebuild due, if no job runs on any base here and
/// no task from that base is mid-turn. One at a time: the next pass after
/// it ends takes the next.
async fn rebuild_due(key: &str) {
    if builds().iter().any(|(_, h)| !h.is_finished()) || !read_home().await.signed_in.ready_for_bases() {
        return;
    }
    let now = chrono::Utc::now();
    let due: Vec<BoatBase> = read_bases()
        .await
        .into_iter()
        .filter(|b| b.status != BaseStatus::Building && b.ready() && b.setup.is_some() && auto_due(b, now))
        .collect();
    for base in due {
        if task_running(key, &base.repo).await {
            continue;
        }
        // Taken before the start, so a run cut off by a restart waits for
        // the next slot rather than starting again every minute.
        let _ = edit_base(&base.repo, |b| b.auto_from = Some(now_rfc3339())).await;
        match start(key.to_string(), base.repo.clone(), BaseJob::Auto, Work::Build { current: true }).await {
            Ok(_) => return,
            Err(e) => eprintln!("[byo boat] could not start {}'s auto rebuild: {e}", base.repo),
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
        resume_sandbox(&key, sandbox).await?;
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
                    .map_err(String::from)
            }
            Step::Stop => stop_sandbox(key, &sandbox).await,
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
pub async fn watch(sink: crate::sink::Sink) {
    let _ = SINK.set(sink);
    let mut every = tokio::time::interval(WATCH_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        if let Ok(key) = key().await {
            tend(&key).await;
            refresh_bases(&key).await;
            rebuild_due(&key).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each switched-on app with a build gets its own step between Install
    /// and Save, which is where `build` counts its steps from.
    #[test]
    fn a_build_plans_one_step_per_app_it_builds() {
        let app = |name: &str, path: &str, enabled: bool, build: &str| BaseApp {
            name: name.into(),
            path: path.into(),
            enabled,
            build: build.into(),
            test: String::new(),
        };
        let setup = BaseSetup {
            install: "pnpm install".into(),
            apps: vec![
                app("web", "apps/web", true, "pnpm --filter web build"),
                app("off", "apps/off", false, "cargo build"),
                app("nobuild", "apps/x", true, " "),
                app("dray", "apps/desktop/src-tauri", true, "cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml"),
            ],
            ..Default::default()
        };
        let steps = plan("o/r", &setup);
        let names: Vec<&str> = steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Sandbox", "Clone r", "Sign-ins", "Install", "Build web", "Build dray", "Save base"]);
        assert_eq!(steps[FIRST_APP_STEP].name, "Build web");
        assert_eq!(steps[FIRST_APP_STEP + 1].detail.as_deref(), Some("apps/desktop/src-tauri"));
    }

    /// The app reads a remote connect's failure off its sentence alone, so
    /// each of `boat_connect`'s own refusals must read back as its kind.
    #[test]
    fn a_connect_refusal_reads_back_as_its_kind() {
        assert_eq!(failure_of(NOT_A_KEY), ConnectFailure::Malformed);
        assert_eq!(failure_of(KEY_REFUSED), ConnectFailure::Rejected);
        let cant_list = format!("{CANT_LIST} {}", refused("answered 403 Forbidden"));
        assert_eq!(failure_of(&cant_list), ConnectFailure::NoAccess);
        let offline = format!("{CANT_LIST} {}", refused("couldn't be reached."));
        assert_eq!(failure_of(&offline), ConnectFailure::Unreachable);
        assert_eq!(failure_of("unknown command boat_connect"), ConnectFailure::Other);
    }

    #[test]
    fn codex_account_reads_email_and_plan_off_account_read() {
        let line = r#"{"id":1,"result":{"account":{"type":"chatgpt","email":"a@b.dev","planType":"plus"},"requiresOpenaiAuth":true}}"#;
        assert_eq!(codex_account(line), (Some("a@b.dev".into()), Some("plus".into())));
        // Signed out, an API key, or an unknown plan say nothing.
        let none = r#"{"id":1,"result":{"account":null,"requiresOpenaiAuth":true}}"#;
        assert_eq!(codex_account(none), (None, None));
        assert_eq!(codex_account(r#"{"id":1,"result":{"account":{"type":"apiKey"}}}"#), (None, None));
        let unknown = r#"{"id":1,"result":{"account":{"type":"chatgpt","email":null,"planType":"unknown"}}}"#;
        assert_eq!(codex_account(unknown), (None, None));
        assert_eq!(codex_account(""), (None, None));
    }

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
    fn a_kept_base_is_woken_inside_fourteen_days() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-20T00:00:00Z").unwrap().with_timezone(&chrono::Utc);
        assert!(!refresh_due(Some("2026-12-11T00:00:00Z"), now), "nine days");
        assert!(refresh_due(Some("2026-12-10T00:00:00Z"), now), "ten days");
        assert!(refresh_due(None, now), "never stopped here is due");
        assert!(refresh_due(Some("yesterday"), now), "an unreadable time is due");
    }

    #[test]
    fn a_base_waits_on_github_and_one_agent() {
        let signed = || Some(SignedIn { who: None, plan: None, at: "2026-12-08T00:00:00Z".into() });
        let mut s = SignIns::default();
        assert!(!s.ready_for_bases());
        s.github = signed();
        assert!(!s.ready_for_bases(), "GitHub alone runs no task");
        *s.slot("grok") = signed();
        assert!(s.ready_for_bases(), "any agent will do");
        s.github = None;
        assert!(!s.ready_for_bases(), "no GitHub, no clone");
    }

    #[test]
    fn every_agent_has_its_own_slot_and_a_linux_installer() {
        for agent in &AGENTS {
            let mut s = SignIns::default();
            *s.slot(agent.id) = Some(SignedIn { who: None, plan: None, at: String::new() });
            let filled = [&s.claude, &s.codex, &s.github, &s.grok, &s.fx, &s.pi, &s.opencode, &s.antigravity]
                .iter()
                .filter(|a| a.is_some())
                .count();
            assert_eq!(filled, 1, "{} lands in one slot", agent.id);
            if let Some(h) = agent.harness {
                assert!(h.unix_install_command().starts_with("curl -fsSL https://"), "{} installs on Linux", agent.id);
            }
            assert!(LOGIN_SH.contains(&format!("\n  {}) cmd=", agent.id)), "login.sh signs in {}", agent.id);
        }
        assert!(agent_of("gemini").is_err());
    }

    /// Claude's terminal reads Enter as a carriage return, and draws the
    /// spaces in its retry prompt as cursor moves: a code sent with `\n`, or a
    /// refusal grepped for plain spaces, hung the sign-in (#1906).
    #[test]
    fn claudes_code_ends_in_enter_and_its_refusal_is_read() {
        assert!(CODE_SH.contains(r#"printf "%s" "$DRAY_CODE" > "$1"' _ "$p" || exit 4
sleep 0.3
timeout 5 sh -c 'printf "\r" > "$1"' _ "$p""#));
        assert!(LOGIN_SH.contains(r"'s/\x1b\[[0-9]*[CG]/ /g'"));
        assert!(LOGIN_SH.contains("Press +Enter +to +retry"));
    }

    /// login.sh's own lines run over `claude setup-token`'s success screen, as
    /// 2.1.332 draws it: the token on its line, Ink's colours around it, and
    /// "Store this token securely" on the next. Reading the lines joined took
    /// that sentence in as token, and every task answered 401 (#1941). GNU
    /// sed's `\x1b` is why it runs on Linux alone, as login.sh does.
    #[cfg(target_os = "linux")]
    #[test]
    fn claudes_token_is_read_off_its_own_line() {
        let line = |start: &str| LOGIN_SH.lines().map(str::trim).find(|l| l.starts_with(start)).unwrap();
        let token = "sk-ant-oat01-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-abcdefAA";
        let screen = format!(
            "\x1b[32m✓\x1b[39m Long-lived authentication token created\r\n\r\n\
             Your OAuth token (valid for 1 year):\r\n\r\n\x1b[33m{token}\x1b[39m\r\n\r\n\
             \x1b[2mStore this token securely. You won't be able to see it again.\x1b[22m\r\n\r\n\
             \x1b[2mUse this token by setting: export CLAUDE_CODE_OAUTH_TOKEN=<token>\x1b[22m\r\n"
        );
        let dir = std::env::temp_dir().join(format!("dray-login-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        std::fs::write(&log, screen).unwrap();
        let script = format!("log=$1\n{}\n{}\nprintf %s \"$token\"", line("plain() {"), line("token=$(plain"));
        let out = std::process::Command::new("bash").args(["-c", &script, "_"]).arg(&log).output().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), token);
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

    #[test]
    fn sizes_follow_machine_types() {
        // As `GET /limits` answered a $20 plan from before December 2026.
        let types = json!([
            { "type": "small", "available": true, "reason": null },
            { "type": "default", "available": true, "reason": null },
            { "type": "large", "available": true, "reason": null },
            { "type": "xlarge", "available": false, "reason": "needs the $100/month plan or higher" },
        ]);
        assert_eq!(allowed_of(types.as_array().unwrap()), ["small", "default", "large"]);
        assert_eq!(boat_size("large").unwrap().name, "8 vCPU · 16 GB");
        assert!(rank("huge").is_none());
        assert!(plan_refused(&Refusal { code: "machine_class_plan_required".into(), ..refused("") }));
        assert!(!plan_refused(&refused("")));
    }

    #[test]
    fn a_release_reads_off_dray_serve_version() {
        assert_eq!(release_of("dray-serve 0.26.0\n").as_deref(), Some("0.26.0"));
        assert_eq!(release_of("dray-serve 0.27.0-beta.2").as_deref(), Some("0.27.0-beta.2"));
        assert_eq!(release_of("dray-serve dev"), None, "a local build is no release");
        assert_eq!(release_of("command not found"), None);
        assert!(behind("0.26.0", "0.27.0"));
        assert!(behind("0.27.0-beta.2", "0.27.0"), "a beta sorts below its release");
        assert!(!behind("0.27.0", "0.27.0"));
        assert!(!behind("0.28.0", "0.27.0"), "ahead of the channel is not behind");
    }

    fn at(s: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc)
    }

    #[test]
    fn a_slot_is_the_newest_time_of_day_or_week_passed() {
        // 2026-12-09 is a Wednesday.
        let daily = AutoRebuild { every: Every::Daily, day: 0, minute: 3 * 60 };
        assert_eq!(daily.last_slot(at("2026-12-09T03:00:00Z")), at("2026-12-09T03:00:00Z"));
        assert_eq!(daily.last_slot(at("2026-12-09T02:59:59Z")), at("2026-12-08T03:00:00Z"));
        let monday = AutoRebuild { every: Every::Weekly, day: 0, minute: 3 * 60 };
        assert_eq!(monday.last_slot(at("2026-12-09T12:00:00Z")), at("2026-12-07T03:00:00Z"));
        assert_eq!(monday.last_slot(at("2026-12-07T02:00:00Z")), at("2026-11-30T03:00:00Z"));
        let sunday = AutoRebuild { every: Every::Weekly, day: 6, minute: 23 * 60 + 30 };
        assert_eq!(sunday.last_slot(at("2026-12-09T12:00:00Z")), at("2026-12-06T23:30:00Z"));
    }

    #[test]
    fn an_auto_rebuild_is_due_once_per_slot_after_it_was_set() {
        let mut base = BoatBase {
            repo: "o/r".into(),
            status: BaseStatus::Ready,
            setup: None,
            steps: Vec::new(),
            sandbox: None,
            snapshot: Some("s".into()),
            kept: None,
            kept_at: None,
            built_at: Some("2026-12-01T00:00:00Z".into()),
            error: None,
            dray: None,
            job: None,
            auto: None,
            auto_from: None,
            failed_apps: Vec::new(),
        };
        assert!(!auto_due(&base, at("2026-12-09T12:00:00Z")), "off is never due");
        base.auto = Some(AutoRebuild { every: Every::Daily, day: 0, minute: 3 * 60 });
        // Set at 11:00 for 03:00: today's slot has passed, so nothing until tomorrow's.
        base.auto_from = Some("2026-12-09T11:00:00Z".into());
        assert!(!auto_due(&base, at("2026-12-09T12:00:00Z")));
        assert!(auto_due(&base, at("2026-12-10T03:00:00Z")));
        // A started run takes its slot, failed or not.
        base.auto_from = Some("2026-12-10T03:00:30Z".into());
        assert!(!auto_due(&base, at("2026-12-10T09:00:00Z")));
        // A rebuild by hand after the slot counts as that slot's.
        base.auto_from = Some("2026-12-09T11:00:00Z".into());
        base.built_at = Some("2026-12-10T04:00:00Z".into());
        assert!(!auto_due(&base, at("2026-12-10T09:00:00Z")));
        // A slot missed while the server was down still runs, once.
        assert!(auto_due(&base, at("2026-12-12T08:00:00Z")));
    }
}
