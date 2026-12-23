//! Agent37's API, for [`super::sandbox::Conn`]: https://api.agent37.com/v1
//! with the reader's key as a bearer token, and commands on
//! https://sandbox.agent37.app/v1 with it in `X-Agent37-Key`. Read off its
//! docs (agents-api, 2026-12-09): instances from templates, `type: vm` for a
//! full Linux machine, a snapshot is a workspace template new instances start
//! from, and a stopped instance is kept until deleted.
//!
//! Its command API takes one shell string and nothing else — no stdin, no
//! env, no timeout — so a script and its environment ride that string base64
//! encoded ([`sandbox::piped`]). Agent37 keeps no command history it
//! documents; the values are in the request body alone.

use super::sandbox::{self, Ran, Refusal, Sandbox, Snap, Source, State, QUICK};
use crate::analytics::ConnectFailure;
use reqwest::Method;
use serde_json::{json, Value};
use std::time::Duration;

const API: &str = "https://api.agent37.com/v1";
const SANDBOX: &str = "https://sandbox.agent37.app/v1";
const WHO: &str = "Agent37";
/// Ubuntu on a full VM, where Dray's image is made the first time.
pub const STOCK: &str = "agent37-ubuntu";
/// Agent37 sleeps an instance idle this long on its own: memory kept, disk
/// alone billed, woken by the next request. [`super::watch`] stops one
/// sooner; this is the backstop while the server is down.
const IDLE_SLEEP: u64 = 1800;

/// The public port: dray-serve listens on 127.0.0.1 alone and Agent37's
/// proxy reaches a VM from outside it (measured 2026-12-11: 502 on 7317), so
/// [relay.py] carries this port to 7317 on the machine.
pub const RELAY_PORT: u16 = 7318;

/// A VM's shapes, smallest first. Bigger asks get the capped shape, so only
/// these are offered.
pub const SIZES: &[sandbox::Size] =
    &[("2cpu-4gb", 2, 4), ("4cpu-8gb", 4, 8), ("4cpu-16gb", 4, 16), ("4cpu-32gb", 4, 32), ("8cpu-64gb", 8, 64)];

fn api_base() -> String {
    std::env::var("DRAY_AGENT37_API").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| API.into())
}

fn sandbox_base() -> String {
    std::env::var("DRAY_AGENT37_SANDBOX").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| SANDBOX.into())
}

async fn call(key: &str, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, Refusal> {
    call_once(key, None, method, path, body, wait).await
}

/// [`call`], which Agent37 does once however often it is asked with one `once`.
async fn call_once(key: &str, once: Option<&str>, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, Refusal> {
    let auth = format!("Bearer {key}");
    let mut headers = vec![("Authorization", auth.as_str())];
    headers.extend(once.map(|once| ("Idempotency-Key", once)));
    let url = format!("{}{path}", api_base());
    // An instance between two states, a sleep's checkpoint being written say.
    settled(|e| e.code == "try_again", || sandbox::http(WHO, method.clone(), &url, &headers, body.as_ref(), wait)).await
}

/// How long to leave a call Agent37 asks to have again, each time it asks:
/// about a minute, a large instance's sleep taking tens of seconds.
const AGAIN: [u64; 6] = [2, 4, 8, 15, 15, 15];

/// Makes `call` again while it answers a refusal that `passes`.
async fn settled<F, R>(passes: impl Fn(&Refusal) -> bool, mut call: F) -> Result<Value, Refusal>
where
    F: FnMut() -> R,
    R: std::future::Future<Output = Result<Value, Refusal>>,
{
    for wait in AGAIN {
        match call().await {
            Err(e) if passes(&e) => tokio::time::sleep(Duration::from_secs(wait)).await,
            done => return done,
        }
    }
    call().await
}

/// What Agent37's docs call transient on the command host.
fn passing(e: &Refusal) -> bool {
    matches!(
        e.code.as_str(),
        "try_again" | "container_unreachable" | "upstream_unreachable" | "host_mesh_not_ready" | "instance_saturated" | "wake_timeout" | "wake_failed"
    )
}

fn resources(size: &str) -> Result<Value, Refusal> {
    let (_, cpu, memory) = SIZES.iter().find(|(id, ..)| *id == size).ok_or_else(|| Refusal::new(WHO, "isn't asked for that size."))?;
    Ok(json!({ "cpu": cpu, "memory": memory }))
}

/// No `/me`: billing is the one read every key may make, and the list proves
/// it may see instances. Agent37 names no one, so neither does Dray.
pub async fn verify(key: &str) -> Result<Option<String>, (ConnectFailure, String)> {
    let unless_unreached = |r: &Refusal, why| if r.unreached { ConnectFailure::Unreachable } else { why };
    call(key, Method::GET, "/billing", None, QUICK)
        .await
        .map_err(|r| (unless_unreached(&r, ConnectFailure::Rejected), "Agent37 didn't accept that key.".to_string()))?;
    call(key, Method::GET, "/instances", None, QUICK)
        .await
        .map_err(|r| (unless_unreached(&r, ConnectFailure::NoAccess), format!("{} {r}", super::CANT_LIST)))?;
    Ok(None)
}

/// Every shape is open to every workspace: tiers cap the memory awake at
/// once, which a start's own refusal says.
pub async fn allowed_sizes(_key: &str) -> Vec<&'static str> {
    SIZES.iter().map(|(id, ..)| *id).collect()
}

/// Agent37 takes no files at create: [`super`] writes them once it runs. The
/// serve port is public from the start, at an address of its own.
pub async fn create(key: &str, once: &str, from: Source<'_>, name: &str, size: &str, _files: &[(&str, &str)]) -> Result<String, Refusal> {
    let mut body = json!({
        "name": name,
        "resources": resources(size)?,
        "metadata": { "dray": "byo" },
        "auto_sleep": true,
        "idle_timeout_seconds": IDLE_SLEEP,
        "public_ports": [{ "port": RELAY_PORT, "label": "dray-serve" }],
    });
    match from {
        Source::Image(template) => {
            body["template"] = json!(template);
            body["type"] = json!("vm");
        }
        // A snapshot's instances keep its type: naming one again is refused.
        Source::Snapshot(name) => body["template"] = json!(name),
    }
    let answer = call_once(key, Some(once), Method::POST, "/instances", Some(body), Duration::from_secs(150)).await?;
    answer.get("id").and_then(Value::as_str).map(str::to_string).ok_or_else(|| Refusal::new(WHO, "answered without the instance."))
}

pub fn state_of(answer: &Value) -> Sandbox {
    let id = answer.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let state = match answer.get("status").and_then(Value::as_str) {
        Some("running") => State::Running,
        Some("stopping" | "stopped" | "sleeping") => State::Stopped,
        Some("failed") => State::Failed,
        Some("deleting" | "deleted") => State::Gone,
        _ => State::Starting,
    };
    Sandbox { id, state }
}

pub async fn get(key: &str, id: &str) -> Result<Sandbox, Refusal> {
    Ok(state_of(&call(key, Method::GET, &format!("/instances/{id}"), None, QUICK).await?))
}

/// The serve port's public URL: the one the create asked for, or a fork's
/// fresh one, published here where the instance has none.
pub async fn host(key: &str, id: &str) -> Result<String, Refusal> {
    let instance = call(key, Method::GET, &format!("/instances/{id}"), None, QUICK).await?;
    let listed = instance
        .get("public_ports")
        .and_then(Value::as_array)
        .and_then(|ports| ports.iter().find(|p| p.get("port").and_then(Value::as_u64) == Some(u64::from(RELAY_PORT))))
        .and_then(|p| p.get("url").and_then(Value::as_str))
        .map(str::to_string);
    let url = match listed {
        Some(url) => url,
        None => {
            let body = json!({ "port": RELAY_PORT, "label": "dray-serve" });
            let port = call(key, Method::POST, &format!("/instances/{id}/public-ports"), Some(body), QUICK).await?;
            port.get("url").and_then(Value::as_str).unwrap_or_default().to_string()
        }
    };
    url.strip_prefix("https://")
        .map(|rest| format!("wss://{rest}"))
        .ok_or_else(|| Refusal::new(WHO, "gave the serve port no address."))
}

/// Sleep, where it takes: memory kept and billed as a stop is, disk alone.
/// A stop where it won't.
pub async fn stop(key: &str, id: &str) -> Result<(), Refusal> {
    match call(key, Method::POST, &format!("/instances/{id}/sleep"), None, QUICK).await {
        Ok(_) => Ok(()),
        Err(e) if e.unreached => Err(e),
        Err(_) => call(key, Method::POST, &format!("/instances/{id}/stop"), None, QUICK).await.map(drop),
    }
}

/// Start takes a stopped instance and a sleeping one alike.
pub async fn resume(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::POST, &format!("/instances/{id}/start"), None, QUICK).await.map(drop)
}

/// A running instance's container is made again at the new shape, its disk
/// kept; a move to another host answers while still `updating`.
pub async fn resize(key: &str, id: &str, size: &str) -> Result<(), Refusal> {
    call(key, Method::POST, &format!("/instances/{id}/resize"), Some(resources(size)?), Duration::from_secs(120)).await.map(drop)
}

pub async fn delete(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::DELETE, &format!("/instances/{id}"), None, QUICK).await.map(drop)
}

async fn run(key: &str, id: &str, command: String, background: bool, wait: u64) -> Result<Value, Refusal> {
    // Named, so the same call made again gets this run's result rather than
    // running the command twice.
    let mut body = json!({ "command": command, "name": uuid::Uuid::new_v4().simple().to_string() });
    if background {
        body["background"] = json!(true);
    }
    let url = format!("{}/instances/{id}/exec", sandbox_base());
    let headers = [("X-Agent37-Key", key)];
    settled(passing, || sandbox::http(WHO, Method::POST, &url, &headers, Some(&body), Duration::from_secs(wait + 30))).await
}

/// A command waits at most 900 seconds on Agent37's side, so `wait` is held
/// to that by `timeout` on the machine.
pub async fn exec(key: &str, id: &str, script: &str, env: &Value, wait: u64) -> Result<Ran, Refusal> {
    let wait = wait.clamp(1, 880);
    let line = format!("timeout {wait} sh -c {}", shell_quote(&sandbox::piped(&sandbox::with_env(script, env))));
    let answer = run(key, id, line, false, wait).await?;
    Ok(Ran {
        exit: answer.get("exit_code").and_then(Value::as_i64).unwrap_or(-1),
        stdout: answer.get("stdout").and_then(Value::as_str).unwrap_or_default().to_string(),
    })
}

pub async fn exec_detached(key: &str, id: &str, command: &str, env: &Value) -> Result<(), Refusal> {
    // Run as its own shell line, so a redirect inside it holds.
    let mut env = env.as_object().cloned().unwrap_or_default();
    env.insert("DRAY_DETACHED".into(), json!(command));
    let script = sandbox::with_env("exec bash -lc \"$DRAY_DETACHED\" >/dev/null 2>&1 </dev/null", &Value::Object(env));
    run(key, id, sandbox::piped(&script), true, 30).await.map(drop)
}

pub async fn put_file(key: &str, id: &str, path: &str, text: &str) -> Result<Ran, Refusal> {
    exec(key, id, sandbox::PUT_SH, &json!({ "DRAY_PATH": path, "DRAY_TEXT": text }), 30).await
}

/// `'…'` with any `'` inside closed and reopened, for `sh -c`.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// A fork copies the disk, takes a size, and gets fresh public-port slugs.
/// Agent37 takes no idempotency key here, so the fork carries `once` and is
/// looked for by it first: one asked for again may be made already.
pub async fn fork(key: &str, once: &str, source: &str, size: &str) -> Result<String, Refusal> {
    let all = call(key, Method::GET, "/instances", None, QUICK).await?;
    let made = all.get("data").and_then(Value::as_array).into_iter().flatten().find(|i| i.pointer("/metadata/fork").and_then(Value::as_str) == Some(once));
    if let Some(id) = made.and_then(|i| i.get("id")).and_then(Value::as_str) {
        return Ok(id.to_string());
    }
    let body = json!({ "resources": resources(size)?, "metadata": { "dray": "byo", "fork": once }, "auto_sleep": true, "idle_timeout_seconds": IDLE_SLEEP });
    let answer = call(key, Method::POST, &format!("/instances/{source}/fork"), Some(body), Duration::from_secs(150)).await?;
    answer.get("id").and_then(Value::as_str).map(str::to_string).ok_or_else(|| Refusal::new(WHO, "answered the fork without its id."))
}

/// A snapshot is a workspace template; saving the same name again makes a
/// new revision of it, which new instances take.
pub async fn save_snapshot(key: &str, id: &str, name: &str) -> Result<bool, Refusal> {
    let body = json!({ "name": name, "description": "Dray base" });
    call(key, Method::POST, &format!("/instances/{id}/snapshot"), Some(body), Duration::from_secs(120)).await.map(|_| true)
}

pub async fn snapshot_state(key: &str, name: &str) -> Result<Snap, Refusal> {
    let template = match call(key, Method::GET, &format!("/templates/{name}"), None, QUICK).await {
        Ok(template) => template,
        Err(e) if e.not_found() => return Ok(Snap::Missing),
        Err(e) => return Err(e),
    };
    Ok(match template.get("status").and_then(Value::as_str) {
        Some("ready") => Snap::Ready,
        Some("failed") => Snap::Failed("Agent37 couldn't save it.".into()),
        _ => Snap::Saving,
    })
}

pub async fn delete_snapshot(key: &str, name: &str) -> Result<(), Refusal> {
    call(key, Method::DELETE, &format!("/templates/{name}"), None, QUICK).await.map(drop)
}

pub async fn keeps_snapshots(_key: &str) -> bool {
    true
}

/// An exec is activity: it moves Agent37's idle sleep on.
pub async fn keep_awake(key: &str, id: &str) -> Result<(), Refusal> {
    run(key, id, "true".into(), false, 30).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_map_from_agent37s_words() {
        let at = |s: &str| state_of(&json!({ "id": "ab12cd34ef", "status": s })).state;
        assert_eq!(at("running"), State::Running);
        assert_eq!(at("sleeping"), State::Stopped);
        assert_eq!(at("waking"), State::Starting);
        assert_eq!(at("provisioning"), State::Starting);
        assert_eq!(at("failed"), State::Failed);
    }

    #[test]
    fn quoting_survives_sh() {
        let quoted = shell_quote("echo 'a b' \"$HOME\"");
        let out = std::process::Command::new("sh").args(["-c", &format!("eval {quoted}")]).env("HOME", "/h").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "a b /h\n");
    }
}
