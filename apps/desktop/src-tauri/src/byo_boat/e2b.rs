//! E2B's API, for [`super::sandbox::Conn`]: https://api.e2b.app with the
//! reader's key in `X-API-Key`, and commands through envd, the daemon in each
//! sandbox, at https://sandbox.e2b.app with that sandbox's own access token.
//! Read off its docs and OpenAPI spec (2026-12-09): pause keeps memory and
//! disk for as long as the reader likes and bills neither's compute, a
//! snapshot is a template new sandboxes start from, and a sandbox's life is
//! a timeout that pauses it, moved on while it is busy.
//!
//! envd speaks Connect RPC. Starting a process is server-streaming, so the
//! request is one framed JSON message and the answer a run of framed events
//! read whole ([`frames`]). The script rides the process's arguments, since
//! a process takes stdin only through further calls.

use super::sandbox::{self, Ran, Refusal, Sandbox, Snap, Source, State, AWAKE_TTL, PORT, QUICK};
use crate::analytics::ConnectFailure;
use base64::Engine;
use reqwest::Method;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

const API: &str = "https://api.e2b.app";
const ENVD: &str = "https://sandbox.e2b.app";
const ENVD_PORT: &str = "49983";
const WHO: &str = "E2B";
/// Where Dray's image is made the first time: E2B's `base` (Debian) at 4
/// vCPU and 8 GB, built once in the reader's team ([`stock_template`]), since
/// `base` itself has 512 MB and a team without resizable templates (a
/// private beta, measured 2026-12-11) can't size a sandbox at create.
pub const STOCK: &str = "dray-base-4c8g";

/// One size: the template's own. A team with resizable templates still
/// gets it, so every machine is what the image was built and tested on.
pub const SIZES: &[sandbox::Size] = &[("4cpu-8gb", 4, 8)];

/// Each sandbox's envd token, as its create, connect or read last gave it.
static TOKENS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn remember(id: &str, answer: &Value) {
    if let Some(token) = answer.get("envdAccessToken").and_then(Value::as_str) {
        TOKENS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(id.into(), token.into());
    }
}

fn token_of(id: &str) -> Option<String> {
    TOKENS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|t| t.get(id).cloned())
}

fn api_base() -> String {
    std::env::var("DRAY_E2B_API").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| API.into())
}

fn envd_base() -> String {
    std::env::var("DRAY_E2B_ENVD").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| ENVD.into())
}

async fn call(key: &str, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, Refusal> {
    sandbox::http(WHO, method, &format!("{}{path}", api_base()), &[("X-API-Key", key)], body.as_ref(), wait).await
}

/// A POST E2B does once however often it is asked with one `once`.
async fn post_once(key: &str, once: &str, path: &str, body: Value) -> Result<Value, Refusal> {
    let headers = [("X-API-Key", key), ("Idempotency-Key", once)];
    sandbox::http(WHO, Method::POST, &format!("{}{path}", api_base()), &headers, Some(&body), Duration::from_secs(150)).await
}

fn spec(size: &str) -> Result<(u32, u32), Refusal> {
    SIZES
        .iter()
        .find(|(id, ..)| *id == size)
        .map(|&(_, cpu, gb)| (cpu, gb * 1024))
        .ok_or_else(|| Refusal::new(WHO, "isn't asked for that size."))
}

/// E2B has no `/me`: a list proves the key and that it sees sandboxes.
pub async fn verify(key: &str) -> Result<Option<String>, (ConnectFailure, String)> {
    call(key, Method::GET, "/v2/sandboxes?limit=1", None, QUICK).await.map_err(|r| {
        let why = match (r.unreached, ()) {
            (true, _) => ConnectFailure::Unreachable,
            _ => ConnectFailure::Rejected,
        };
        (why, "E2B didn't accept that key.".to_string())
    })?;
    Ok(None)
}

/// E2B sizes a sandbox up to its template's limits, which no call reads
/// back: every size is offered and a refused one says so on start.
pub async fn allowed_sizes(_key: &str) -> Vec<&'static str> {
    SIZES.iter().map(|(id, ..)| *id).collect()
}

/// Paused on timeout rather than killed, its public URL open to whoever has
/// it, which dray-serve's own token guards. Files are written once it runs.
pub async fn create(key: &str, once: &str, from: Source<'_>, _name: &str, size: &str, _files: &[(&str, &str)]) -> Result<String, Refusal> {
    let (cpu, memory) = spec(size)?;
    let template = match from {
        Source::Image(t) | Source::Snapshot(t) => t,
    };
    let mut body = json!({
        "templateID": template,
        "timeout": AWAKE_TTL,
        "autoPause": true,
        "metadata": { "dray": "byo" },
        "cpuCount": cpu,
        "memoryMB": memory,
        "network": { "allowPublicTraffic": true },
    });
    if template == STOCK {
        stock_template(key).await?;
    }
    let answer = match post_once(key, once, "/v2/sandboxes", body.clone()).await {
        // A team without resizable templates takes the template's own size
        // alone (measured 2026-12-11: "Resizable templates are not enabled").
        Err(e) if e.said.contains("Resizable templates") => {
            let fields = body.as_object_mut().expect("an object");
            fields.remove("cpuCount");
            fields.remove("memoryMB");
            // Another body, so another key: E2B refuses one key for two.
            post_once(key, &format!("{once}-own-size"), "/v2/sandboxes", body).await?
        }
        answer => answer?,
    };
    let id = answer.get("sandboxID").and_then(Value::as_str).ok_or_else(|| Refusal::new(WHO, "answered without the sandbox."))?;
    remember(id, &answer);
    Ok(id.to_string())
}

/// Builds [`STOCK`] in the reader's team where it has none: a template from
/// `base` at a fixed 4 vCPU and 8 GB, with no steps. A few minutes, once.
async fn stock_template(key: &str) -> Result<(), Refusal> {
    let (cpu, memory) = spec("4cpu-8gb")?;
    let made = call(key, Method::GET, &format!("/templates/{STOCK}/builds?statuses=ready&limit=1"), None, QUICK).await;
    let ready = made.as_ref().ok().and_then(|b| b.get("builds").or(Some(b)).and_then(Value::as_array).map(|a| !a.is_empty()));
    if ready == Some(true) {
        return Ok(());
    }
    let body = json!({ "name": STOCK, "cpuCount": cpu, "memoryMB": memory });
    let template = call(key, Method::POST, "/v3/templates", Some(body), Duration::from_secs(60)).await?;
    let field = |name: &str| template.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
    let (id, build) = (field("templateID"), field("buildID"));
    if id.is_empty() || build.is_empty() {
        return Err(Refusal::new(WHO, "answered the template without its build."));
    }
    let start = json!({ "fromTemplate": "base" });
    call(key, Method::POST, &format!("/v2/templates/{id}/builds/{build}"), Some(start), Duration::from_secs(60)).await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20 * 60);
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let status = call(key, Method::GET, &format!("/templates/{id}/builds/{build}/status?limit=1"), None, QUICK).await?;
        match status.get("status").and_then(Value::as_str) {
            Some("ready" | "uploaded") => return Ok(()),
            Some("error") => {
                let why = status.pointer("/reason/message").and_then(Value::as_str).unwrap_or("couldn't build Dray's template.");
                return Err(Refusal::new(WHO, why));
            }
            _ if tokio::time::Instant::now() > deadline => return Err(Refusal::new(WHO, "took too long to build Dray's template.")),
            _ => {}
        }
    }
}

pub fn state_of(id: &str, answer: &Value) -> Sandbox {
    let state = match answer.get("state").and_then(Value::as_str) {
        Some("running") => State::Running,
        Some("paused") => State::Stopped,
        _ => State::Starting,
    };
    Sandbox { id: id.into(), state }
}

pub async fn get(key: &str, id: &str) -> Result<Sandbox, Refusal> {
    match call(key, Method::GET, &format!("/sandboxes/{id}"), None, QUICK).await {
        Ok(answer) => {
            remember(id, &answer);
            Ok(state_of(id, &answer))
        }
        // A killed sandbox is no longer found: gone, as a delete leaves it.
        Err(e) if e.not_found() => Ok(Sandbox { id: id.into(), state: State::Gone }),
        Err(e) => Err(e),
    }
}

/// A port's URL is `https://<port>-<id>.<domain>`; nothing to publish.
pub async fn host(key: &str, id: &str) -> Result<String, Refusal> {
    let answer = call(key, Method::GET, &format!("/sandboxes/{id}"), None, QUICK).await?;
    remember(id, &answer);
    let domain = answer.get("domain").and_then(Value::as_str).filter(|d| !d.is_empty()).unwrap_or("e2b.app");
    Ok(format!("wss://{PORT}-{id}.{domain}"))
}

/// Pause keeps memory and disk, and bills no compute while it lasts.
pub async fn stop(key: &str, id: &str) -> Result<(), Refusal> {
    match call(key, Method::POST, &format!("/sandboxes/{id}/pause"), Some(json!({})), Duration::from_secs(120)).await {
        // Already pausing.
        Err(e) if e.code == "conflict" => Ok(()),
        done => done.map(drop),
    }
}

/// Connect resumes a paused sandbox and hands back its envd token.
pub async fn resume(key: &str, id: &str) -> Result<(), Refusal> {
    let answer = call(key, Method::POST, &format!("/v2/sandboxes/{id}/connect"), Some(json!({ "timeout": AWAKE_TTL })), QUICK).await?;
    remember(id, &answer);
    Ok(())
}

/// E2B sizes a sandbox at create alone, and Dray's template has one size.
pub async fn resize(_key: &str, _id: &str, _size: &str) -> Result<(), Refusal> {
    Err(Refusal { code: sandbox::NO_RESIZE.into(), ..Refusal::new(WHO, "can't resize a sandbox.") })
}

pub async fn delete(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::DELETE, &format!("/sandboxes/{id}"), None, QUICK).await.map(drop)
}

/// One Connect message: flags, its length big-endian, then the JSON.
pub fn frame(message: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(message).unwrap_or_default();
    let mut out = Vec::with_capacity(body.len() + 5);
    out.push(0);
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

/// A process's run out of envd's framed answer: what it wrote to stdout and
/// its exit code. The last frame (flag 2) carries an RPC error where one
/// failed, with HTTP's own status still 200. Proto3's JSON leaves a zero
/// exit code out, so an end with none is 0.
pub fn frames(body: &[u8]) -> Result<Ran, Refusal> {
    let (mut stdout, mut exit, mut at) = (Vec::new(), None, 0);
    while at + 5 <= body.len() {
        let flags = body[at];
        let len = u32::from_be_bytes([body[at + 1], body[at + 2], body[at + 3], body[at + 4]]) as usize;
        let Some(payload) = body.get(at + 5..at + 5 + len) else { break };
        at += 5 + len;
        let message: Value = serde_json::from_slice(payload).unwrap_or(Value::Null);
        if flags & 2 != 0 {
            if let Some(error) = message.get("error") {
                let code = error.get("code").and_then(Value::as_str).unwrap_or_default().to_string();
                let said = error.get("message").and_then(Value::as_str).unwrap_or("envd refused the command.");
                return Err(Refusal { code, ..Refusal::new(WHO, said) });
            }
            continue;
        }
        let event = message.get("event").unwrap_or(&Value::Null);
        if let Some(data) = event.pointer("/data/stdout").and_then(Value::as_str) {
            stdout.extend(base64::engine::general_purpose::STANDARD.decode(data).unwrap_or_default());
        }
        if let Some(end) = event.get("end") {
            exit = Some(end.get("exitCode").and_then(Value::as_i64).unwrap_or(0));
        }
    }
    Ok(Ran { exit: exit.unwrap_or(-1), stdout: String::from_utf8_lossy(&stdout).into_owned() })
}

async fn envd_token(key: &str, id: &str) -> Result<String, Refusal> {
    if let Some(token) = token_of(id) {
        return Ok(token);
    }
    get(key, id).await?;
    if let Some(token) = token_of(id) {
        return Ok(token);
    }
    resume(key, id).await?;
    token_of(id).ok_or_else(|| Refusal::new(WHO, "gave no access to the sandbox."))
}

async fn start(key: &str, id: &str, args: Vec<String>, env: &Value, wait: u64) -> Result<Ran, Refusal> {
    let token = envd_token(key, id).await?;
    let message = json!({
        "process": { "cmd": "/bin/bash", "args": args, "envs": env.as_object().cloned().unwrap_or_default() },
    });
    let timeout = (wait * 1000).to_string();
    let answer = crate::http()
        .post(format!("{}/process.Process/Start", envd_base()))
        .header("Content-Type", "application/connect+json")
        .header("Connect-Protocol-Version", "1")
        .header("Connect-Timeout-Ms", timeout)
        .header("E2b-Sandbox-Id", id)
        .header("E2b-Sandbox-Port", ENVD_PORT)
        .header("X-Access-Token", token)
        .body(frame(&message))
        .timeout(Duration::from_secs(wait + 30))
        .send()
        .await
        .map_err(|e| {
            let said = if e.is_timeout() { "didn't answer in time." } else { "couldn't be reached." };
            Refusal { unreached: true, ..Refusal::new(WHO, said) }
        })?;
    let status = answer.status();
    let body = answer.bytes().await.unwrap_or_default();
    if !status.is_success() {
        let error: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        return Err(sandbox::refusal_of(WHO, status.as_u16(), &error));
    }
    frames(&body)
}

/// The script rides the environment, not the arguments: on a command line a
/// `pkill -f` inside it found its own shell (seal killed itself, 2026-12-11).
pub async fn exec(key: &str, id: &str, script: &str, env: &Value, wait: u64) -> Result<Ran, Refusal> {
    let mut env = env.as_object().cloned().unwrap_or_default();
    env.insert("DRAY_SCRIPT".into(), json!(script));
    start(key, id, vec!["-l".into(), "-c".into(), "eval \"$DRAY_SCRIPT\"".into()], &Value::Object(env), wait).await
}

pub async fn exec_detached(key: &str, id: &str, command: &str, env: &Value) -> Result<(), Refusal> {
    let mut env = env.as_object().cloned().unwrap_or_default();
    env.insert("DRAY_DETACHED".into(), json!(command));
    let line = "setsid nohup bash -lc \"$DRAY_DETACHED\" >/dev/null 2>&1 </dev/null &";
    start(key, id, vec!["-lc".into(), line.into()], &Value::Object(env), 30).await.map(drop)
}

pub async fn put_file(key: &str, id: &str, path: &str, text: &str) -> Result<Ran, Refusal> {
    exec(key, id, sandbox::PUT_SH, &json!({ "DRAY_PATH": path, "DRAY_TEXT": text }), 30).await
}

/// A paused sandbox can't be forked (409), so one is woken for it and paused
/// again. A fork keeps its source's size.
pub async fn fork(key: &str, once: &str, source: &str, _size: &str) -> Result<String, Refusal> {
    let paused = get(key, source).await?.stopped();
    if paused {
        resume(key, source).await?;
    }
    let forked = post_once(key, once, &format!("/sandboxes/{source}/fork"), json!({ "timeout": AWAKE_TTL })).await;
    if paused {
        let _ = stop(key, source).await;
    }
    let forked = forked?;
    let first = forked.as_array().and_then(|all| all.first()).cloned().unwrap_or(Value::Null);
    if let Some(error) = first.get("error") {
        return Err(sandbox::refusal_of(WHO, 500, &json!({ "error": error })));
    }
    let made = first.get("sandbox").unwrap_or(&first);
    let id = made.get("sandboxID").and_then(Value::as_str).ok_or_else(|| Refusal::new(WHO, "answered the fork without its id."))?;
    remember(id, made);
    Ok(id.to_string())
}

/// Saved with memory, so a sandbox made from it comes back with what ran;
/// the sandbox is paused for it a moment and keeps running.
pub async fn save_snapshot(key: &str, id: &str, name: &str) -> Result<bool, Refusal> {
    if get(key, id).await?.stopped() {
        resume(key, id).await?;
    }
    call(key, Method::POST, &format!("/sandboxes/{id}/snapshots"), Some(json!({ "name": name })), Duration::from_secs(300))
        .await
        .map(|_| true)
}

/// Whether a snapshot listed answers to `name`: its id or one of its names,
/// either bare or after the team's slug, with or without a `:tag`.
pub fn names(snapshot: &Value, name: &str) -> bool {
    let bare = |s: &str| s.rsplit('/').next().unwrap_or(s).split(':').next().unwrap_or(s).to_string();
    let id = snapshot.get("snapshotID").and_then(Value::as_str).map(bare);
    let listed = snapshot.get("names").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(bare);
    id.into_iter().chain(listed).any(|n| n == name)
}

/// A snapshot is ready once its create answers; listed is ready.
pub async fn snapshot_state(key: &str, name: &str) -> Result<Snap, Refusal> {
    let list = call(key, Method::GET, "/snapshots", None, QUICK).await?;
    let all = list.as_array().or_else(|| list.get("snapshots").and_then(Value::as_array)).cloned().unwrap_or_default();
    Ok(if all.iter().any(|s| names(s, name)) { Snap::Ready } else { Snap::Missing })
}

/// A snapshot is a template, deleted as one.
pub async fn delete_snapshot(key: &str, name: &str) -> Result<(), Refusal> {
    call(key, Method::DELETE, &format!("/templates/{name}"), None, QUICK).await.map(drop)
}

pub async fn keeps_snapshots(_key: &str) -> bool {
    true
}

/// Sets the time left to [`AWAKE_TTL`] from now; at its end E2B pauses it.
pub async fn keep_awake(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::POST, &format!("/sandboxes/{id}/timeout"), Some(json!({ "timeout": AWAKE_TTL })), QUICK).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(flags: u8, message: Value) -> Vec<u8> {
        let mut f = frame(&message);
        f[0] = flags;
        f
    }

    #[test]
    fn a_process_run_reads_off_envds_frames() {
        let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
        let mut body = event(0, json!({ "event": { "start": { "pid": 7 } } }));
        body.extend(event(0, json!({ "event": { "data": { "stdout": b64("hel") } } })));
        body.extend(event(0, json!({ "event": { "data": { "stderr": b64("noise") } } })));
        body.extend(event(0, json!({ "event": { "keepalive": {} } })));
        body.extend(event(0, json!({ "event": { "data": { "stdout": b64("lo\n") } } })));
        body.extend(event(0, json!({ "event": { "end": { "exitCode": 3, "exited": true } } })));
        body.extend(event(2, json!({})));
        let ran = frames(&body).unwrap();
        assert_eq!((ran.exit, ran.stdout.as_str()), (3, "hello\n"));
        // Proto3 leaves a zero exit code out.
        let ok = [event(0, json!({ "event": { "end": { "exited": true } } })), event(2, json!({}))].concat();
        assert_eq!(frames(&ok).unwrap().exit, 0);
        let refused = event(2, json!({ "error": { "code": "invalid_argument", "message": "bad cwd" } }));
        let e = frames(&refused).err().unwrap();
        assert_eq!((e.code.as_str(), e.said.as_str()), ("invalid_argument", "bad cwd"));
    }

    #[test]
    fn a_frame_is_flags_length_then_json() {
        let f = frame(&json!({ "a": 1 }));
        assert_eq!(f[0], 0);
        assert_eq!(u32::from_be_bytes([f[1], f[2], f[3], f[4]]) as usize, f.len() - 5);
        assert_eq!(&f[5..], br#"{"a":1}"#);
    }

    #[test]
    fn snapshots_answer_to_their_name_however_listed() {
        assert!(names(&json!({ "snapshotID": "team-slug/dray-image:default", "names": [] }), "dray-image"));
        assert!(names(&json!({ "snapshotID": "abc123:default", "names": ["team/dray-base-o-r"] }), "dray-base-o-r"));
        assert!(!names(&json!({ "snapshotID": "abc123:default" }), "dray-image"));
    }

    #[test]
    fn states_map_from_e2bs_words() {
        assert_eq!(state_of("i", &json!({ "state": "running" })).state, State::Running);
        assert_eq!(state_of("i", &json!({ "state": "paused" })).state, State::Stopped);
    }
}
