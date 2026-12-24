//! Instabox's API, for [`super::sandbox::Conn`]: https://api.instabox.sh,
//! the reader's own key in `X-API-Key`. Checked against its OpenAPI spec
//! (`/v1/openapi.json`, 2026-12-09) and what Dray Cloud learned running on it
//! ([instabox.ts](../../../../web/src/lib/cloud/instabox.ts)): every change
//! takes a fresh `Idempotency-Key`, lifecycle calls answer an operation to
//! wait on, a create takes no files, and a size-locked snapshot makes only
//! its own size, so another is made stopped, resized, then started.

use super::sandbox::{self, Ran, Refusal, Sandbox, Snap, Source, State, AWAKE_TTL, PORT, QUICK};
use crate::analytics::ConnectFailure;
use reqwest::Method;
use serde_json::{json, Value};
use std::time::Duration;

const API: &str = "https://api.instabox.sh";
const WHO: &str = "Instabox";
/// The template a sandbox starts from where Dray's image isn't made yet:
/// Instabox's default, Ubuntu with a desktop, which Dray Cloud's image is
/// built on too.
pub const STOCK: &str = "agent-browser";
/// One lease per machine, renewed by every busy pass of `watch`.
const LEASE: &str = "dray-busy";

/// Instabox's sizes, as `allowedSpecs` names them by vCPUs and memory.
pub const SIZES: &[sandbox::Size] =
    &[("2cpu-4gb", 2, 4), ("4cpu-8gb", 4, 8), ("8cpu-16gb", 8, 16), ("16cpu-32gb", 16, 32)];

fn api_base() -> String {
    std::env::var("DRAY_INSTABOX_API").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| API.into())
}

async fn call(key: &str, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, Refusal> {
    call_once(key, &uuid::Uuid::new_v4().to_string(), method, path, body, wait).await
}

/// [`call`], which Instabox does once however often it is asked with one `once`.
async fn call_once(key: &str, once: &str, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, Refusal> {
    // Instabox refuses a delete whose confirm header does not name what goes.
    let target = path.split('?').next().unwrap_or_default().rsplit('/').next().unwrap_or_default().to_string();
    let mut headers = vec![("X-API-Key", key)];
    if method != Method::GET {
        headers.push(("Idempotency-Key", once));
    }
    if method == Method::DELETE {
        headers.push(("X-Confirm-Delete", target.as_str()));
    }
    sandbox::http(WHO, method, &format!("{}{path}", api_base()), &headers, body.as_ref(), wait).await
}

fn spec(size: &str) -> Option<(u32, u32)> {
    SIZES.iter().find(|(id, ..)| *id == size).map(|&(_, vcpus, gb)| (vcpus, gb * 1024))
}

pub async fn verify(key: &str) -> Result<Option<String>, (ConnectFailure, String)> {
    let unless_unreached = |r: &Refusal, why| if r.unreached { ConnectFailure::Unreachable } else { why };
    let me = call(key, Method::GET, "/v1/me", None, QUICK)
        .await
        .map_err(|r| (unless_unreached(&r, ConnectFailure::Rejected), "Instabox didn't accept that key.".to_string()))?;
    call(key, Method::GET, "/v1/machines?metadata=dray%3Abyo", None, QUICK)
        .await
        .map_err(|r| (unless_unreached(&r, ConnectFailure::NoAccess), format!("{} {r}", super::CANT_LIST)))?;
    let who = me.get("login").or_else(|| me.get("email")).and_then(Value::as_str).filter(|s| !s.is_empty());
    Ok(who.map(str::to_string))
}

/// `allowedSpecs` on `GET /v1/me`: the sizes the plan makes in the key's org.
pub async fn allowed_sizes(key: &str) -> Vec<&'static str> {
    let specs = call(key, Method::GET, "/v1/me", None, QUICK)
        .await
        .ok()
        .and_then(|me| me.get("allowedSpecs").and_then(Value::as_array).cloned());
    match specs {
        Some(specs) => allowed_of(&specs),
        None => sandbox::Provider::Instabox.basic_sizes().to_vec(),
    }
}

pub fn allowed_of(specs: &[Value]) -> Vec<&'static str> {
    SIZES
        .iter()
        .filter(|(_, vcpus, gb)| {
            specs.iter().any(|s| {
                s.get("vcpus").and_then(Value::as_u64) == Some(u64::from(*vcpus))
                    && s.get("memMiB").and_then(Value::as_u64) == Some(u64::from(*gb) * 1024)
                    && s.get("gpus").is_none()
            })
        })
        .map(|(id, ..)| *id)
        .collect()
}

/// Waits for an operation to end, by Instabox's long poll, and answers its
/// sandbox's id; a failed one is its refusal.
async fn settled(key: &str, mut op: Value) -> Result<String, Refusal> {
    let machine = op.get("machineId").and_then(Value::as_str).unwrap_or_default().to_string();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6 * 60);
    loop {
        match op.get("state").and_then(Value::as_str) {
            Some("succeeded") => return Ok(machine),
            Some("failed") => {
                let code = op.pointer("/error/code").and_then(Value::as_str).unwrap_or_default().to_string();
                let said = op.pointer("/error/message").and_then(Value::as_str).unwrap_or("couldn't make the sandbox.");
                return Err(Refusal { code, ..Refusal::new(WHO, said) });
            }
            _ => {}
        }
        let id = op.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
        if id.is_empty() {
            return Ok(machine);
        }
        if tokio::time::Instant::now() > deadline {
            return Err(Refusal::new(WHO, "took too long to make the sandbox."));
        }
        op = call(key, Method::GET, &format!("/v1/operations/{id}?wait=25s"), None, Duration::from_secs(40)).await?;
    }
}

/// A saved snapshot of the reader's by the name Dray gave it, newest ready
/// first: its id, and the one size a create from it may name where locked.
async fn snapshot_of(key: &str, name: &str) -> Result<Option<(String, Option<(u64, u64)>)>, Refusal> {
    let list = call(key, Method::GET, "/v1/snapshots", None, QUICK).await?;
    let found = list
        .get("snapshots")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().filter(|s| s.get("name").and_then(Value::as_str) == Some(name)).next_back().cloned());
    Ok(found.map(|s| {
        let id = s.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
        let locked = s.get("sizeLocked").and_then(Value::as_bool).unwrap_or(false);
        let spec = s.get("defaultSpec").and_then(|d| Some((d.get("vcpus")?.as_u64()?, d.get("memMiB")?.as_u64()?)));
        (id, spec.filter(|_| locked))
    }))
}

/// Instabox takes no files at create: [`super`] writes them once it runs.
pub async fn create(key: &str, once: &str, from: Source<'_>, name: &str, size: &str, files: &[(&str, &str)]) -> Result<String, Refusal> {
    let begun = begin(key, once, from, name, size, files).await?;
    finish(key, begun).await
}

/// A create Instabox has taken, its machine's id known, and what is still
/// to wait on before it is made.
#[derive(Debug)]
pub struct Begun {
    pub id: String,
    op: Value,
    /// The size to set once made, for a snapshot locked to another.
    resize: Option<(u32, u32)>,
}

/// The create's request alone. The machine exists once this answers, so a
/// caller can keep track of it before [`finish`] waits for it to be made.
pub async fn begin(key: &str, once: &str, from: Source<'_>, _name: &str, size: &str, _files: &[(&str, &str)]) -> Result<Begun, Refusal> {
    let (vcpus, mem) = spec(size).ok_or_else(|| Refusal::new(WHO, "isn't asked for that size."))?;
    let mut body = json!({
        "metadata": { "dray": "byo" },
        "autoSuspendAfterSeconds": AWAKE_TTL,
        "failFast": true,
    });
    let mut resize = false;
    match from {
        Source::Image(template) => body["templateId"] = json!(template),
        Source::Snapshot(name) => {
            let (id, locked) = snapshot_of(key, name).await?.ok_or_else(|| Refusal {
                code: "not_found".into(),
                ..Refusal::new(WHO, "has no such snapshot.")
            })?;
            body["snapshotId"] = json!(id);
            resize = locked.is_some_and(|l| l != (u64::from(vcpus), u64::from(mem)));
        }
    }
    if resize {
        body["desiredState"] = json!("stopped");
    } else {
        body["vcpus"] = json!(vcpus);
        body["memMiB"] = json!(mem);
    }
    let op = call_once(key, once, Method::POST, "/v1/machines", Some(body), Duration::from_secs(60)).await?;
    let id = op.get("machineId").and_then(Value::as_str).unwrap_or_default().to_string();
    let resize = resize.then_some((vcpus, mem));
    if id.is_empty() {
        // Nothing to keep track of yet: made here, as before.
        let id = finish(key, Begun { id, op, resize }).await?;
        return Ok(Begun { id, op: Value::Null, resize: None });
    }
    Ok(Begun { id, op, resize })
}

/// Waits for a [`begin`]'s machine to be made, and answers its id.
pub async fn finish(key: &str, begun: Begun) -> Result<String, Refusal> {
    let Begun { op, resize, .. } = begun;
    if op.is_null() {
        return Ok(begun.id);
    }
    let id = settled(key, op).await?;
    if let Some((vcpus, mem)) = resize {
        // A size-locked snapshot makes its own size alone: another is made
        // stopped, resized, then started.
        call(key, Method::PATCH, &format!("/v1/machines/{id}"), Some(json!({ "vcpus": vcpus, "memMiB": mem })), QUICK).await?;
        let started = call(key, Method::POST, &format!("/v1/machines/{id}/start"), Some(json!({})), QUICK).await?;
        settled(key, started).await?;
    }
    Ok(id)
}

pub fn state_of(answer: &Value) -> Sandbox {
    let id = answer.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let state = match answer.get("state").and_then(Value::as_str) {
        Some("running") => State::Running,
        Some("stopping" | "stopped" | "suspending" | "suspended") => State::Stopped,
        Some("error") => State::Failed,
        Some("deleting" | "deleted") => State::Gone,
        _ => State::Starting,
    };
    Sandbox { id, state }
}

pub async fn get(key: &str, id: &str) -> Result<Sandbox, Refusal> {
    Ok(state_of(&call(key, Method::GET, &format!("/v1/machines/{id}"), None, QUICK).await?))
}

/// Publishes the port public; publishing it again answers the same URL.
pub async fn host(key: &str, id: &str) -> Result<String, Refusal> {
    let body = json!({ "port": PORT, "access": "public", "name": "dray-serve" });
    let port = call(key, Method::POST, &format!("/v1/machines/{id}/ports"), Some(body), QUICK).await?;
    let url = port.get("url").and_then(Value::as_str).filter(|u| u.starts_with("https://"));
    url.map(|u| u.replacen("https://", "wss://", 1)).ok_or_else(|| Refusal::new(WHO, "has public ports off for this account."))
}

/// Suspend: memory kept, so the next send wakes it in seconds.
pub async fn stop(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::POST, &format!("/v1/machines/{id}/suspend"), Some(json!({})), QUICK).await.map(drop)
}

/// Start takes a stopped sandbox and a suspended one alike.
pub async fn resume(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::POST, &format!("/v1/machines/{id}/start"), Some(json!({})), QUICK).await.map(drop)
}

/// Instabox resizes a stopped machine alone, never a suspended one, and the
/// new size boots at its next start with its files kept.
pub async fn resize(key: &str, id: &str, size: &str) -> Result<(), Refusal> {
    let (vcpus, mem) = spec(size).ok_or_else(|| Refusal::new(WHO, "isn't asked for that size."))?;
    let stopped = call(key, Method::POST, &format!("/v1/machines/{id}/stop"), Some(json!({})), QUICK).await?;
    settled(key, stopped).await?;
    call(key, Method::PATCH, &format!("/v1/machines/{id}"), Some(json!({ "vcpus": vcpus, "memMiB": mem })), QUICK).await?;
    let started = call(key, Method::POST, &format!("/v1/machines/{id}/start"), Some(json!({})), QUICK).await?;
    settled(key, started).await.map(drop)
}

pub async fn delete(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::DELETE, &format!("/v1/machines/{id}"), None, QUICK).await.map(drop)
}

/// The script rides stdin and `env` the command's `envs`, and `noHistory`
/// keeps both out of the sandbox's exec history. Instabox caps a command at
/// ten minutes; longer work runs detached.
pub async fn exec(key: &str, id: &str, script: &str, env: &Value, wait: u64) -> Result<Ran, Refusal> {
    let wait = wait.clamp(1, 600);
    let body = json!({
        "argv": ["bash", "-l", "-s"],
        "stdin": script,
        "envs": env.as_object().cloned().unwrap_or_default(),
        "timeoutSeconds": wait,
        "noHistory": true,
    });
    let answer = call(key, Method::POST, &format!("/v1/machines/{id}/exec"), Some(body), Duration::from_secs(wait + 30)).await?;
    Ok(Ran {
        exit: answer.get("exitCode").and_then(Value::as_i64).unwrap_or(-1),
        stdout: answer.get("stdout").and_then(Value::as_str).unwrap_or_default().to_string(),
    })
}

/// No detached exec on Instabox: the command is started in a session of its
/// own and the exec returns at once.
pub async fn exec_detached(key: &str, id: &str, command: &str, env: &Value) -> Result<(), Refusal> {
    let mut envs = env.as_object().cloned().unwrap_or_default();
    envs.insert("DRAY_DETACHED".into(), json!(command));
    let body = json!({
        "argv": ["bash", "-lc", "setsid nohup bash -lc \"$DRAY_DETACHED\" >/dev/null 2>&1 </dev/null &"],
        "envs": envs,
        "timeoutSeconds": 30,
        "noHistory": true,
    });
    call(key, Method::POST, &format!("/v1/machines/{id}/exec"), Some(body), Duration::from_secs(60)).await.map(drop)
}

pub async fn put_file(key: &str, id: &str, path: &str, text: &str) -> Result<Ran, Refusal> {
    let body = json!({
        "argv": ["bash", "-c", sandbox::PUT_SH],
        "stdin": text,
        "envs": { "DRAY_PATH": path },
        "timeoutSeconds": 30,
        "noHistory": true,
    });
    let answer = call(key, Method::POST, &format!("/v1/machines/{id}/exec"), Some(body), Duration::from_secs(60)).await?;
    Ok(Ran { exit: answer.get("exitCode").and_then(Value::as_i64).unwrap_or(-1), stdout: String::new() })
}

/// A fork carries its source's disk and, given its own metadata, none of
/// the source's labels. A suspended source can't be forked (409), so one is
/// started for it and suspended again.
pub async fn fork(key: &str, once: &str, source: &str, size: &str) -> Result<String, Refusal> {
    let (vcpus, mem) = spec(size).ok_or_else(|| Refusal::new(WHO, "isn't asked for that size."))?;
    let stopped = get(key, source).await?.stopped();
    if stopped {
        let started = call(key, Method::POST, &format!("/v1/machines/{source}/start"), Some(json!({})), QUICK).await?;
        settled(key, started).await?;
    }
    let body = json!({ "metadata": { "dray": "byo" }, "vcpus": vcpus, "memMiB": mem, "autoSuspendAfterSeconds": AWAKE_TTL });
    let forked = match call_once(key, once, Method::POST, &format!("/v1/machines/{source}/fork"), Some(body), Duration::from_secs(60)).await {
        Ok(op) => {
            let id = op.get("machineId").and_then(Value::as_str).unwrap_or_default().to_string();
            match settled(key, op).await {
                // The fork is made: asked again, it answers the same one.
                Err(e) if e.unreached => Err(Refusal { lost: true, ..e }),
                Err(e) => {
                    let _ = delete(key, &id).await;
                    Err(e)
                }
                done => done,
            }
        }
        Err(e) => Err(e),
    };
    // Refused while the fork's own work on the source finishes, so tried for
    // half a minute; the source's auto-suspend is the backstop.
    if stopped {
        for _ in 0..10 {
            match stop(key, source).await {
                Err(e) if !e.not_found() => tokio::time::sleep(Duration::from_secs(3)).await,
                _ => break,
            }
        }
    }
    forked
}

/// A suspended sandbox can't be saved (409), so it is started first.
pub async fn save_snapshot(key: &str, id: &str, name: &str) -> Result<bool, Refusal> {
    if get(key, id).await?.stopped() {
        let started = call(key, Method::POST, &format!("/v1/machines/{id}/start"), Some(json!({})), QUICK).await?;
        settled(key, started).await?;
    }
    call(key, Method::POST, &format!("/v1/machines/{id}/snapshots"), Some(json!({ "name": name })), Duration::from_secs(120))
        .await
        .map(|_| true)
}

pub async fn snapshot_state(key: &str, name: &str) -> Result<Snap, Refusal> {
    let list = call(key, Method::GET, "/v1/snapshots", None, QUICK).await?;
    let found = list
        .get("snapshots")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().filter(|s| s.get("name").and_then(Value::as_str) == Some(name)).next_back().cloned());
    let Some(found) = found else { return Ok(Snap::Missing) };
    Ok(match found.get("status").and_then(Value::as_str) {
        Some("ready") => Snap::Ready,
        Some("failed") => Snap::Failed(found.get("error").and_then(Value::as_str).unwrap_or("Instabox couldn't save it.").into()),
        _ => Snap::Saving,
    })
}

pub async fn delete_snapshot(key: &str, name: &str) -> Result<(), Refusal> {
    let list = call(key, Method::GET, "/v1/snapshots", None, QUICK).await?;
    let ids: Vec<String> = list
        .get("snapshots")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter(|s| s.get("name").and_then(Value::as_str) == Some(name))
                .filter_map(|s| s.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    for id in ids {
        call(key, Method::DELETE, &format!("/v1/snapshots/{id}"), None, QUICK).await?;
    }
    Ok(())
}

pub async fn keeps_snapshots(_key: &str) -> bool {
    true
}

/// An activity lease holds off Instabox's idle suspend while it lives.
pub async fn keep_awake(key: &str, id: &str) -> Result<(), Refusal> {
    let body = json!({ "ttlSeconds": AWAKE_TTL });
    call(key, Method::PUT, &format!("/v1/machines/{id}/activity-leases/{LEASE}"), Some(body), QUICK).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_follow_allowed_specs() {
        // As `GET /v1/me` answers a Pro org.
        let specs = json!([
            { "vcpus": 4, "memMiB": 8192, "persistentDiskGiB": 20 },
            { "vcpus": 2, "memMiB": 4096 },
            { "vcpus": 8, "memMiB": 16384 },
            { "vcpus": 8, "memMiB": 16384, "gpus": 1, "gpuType": "l4" },
        ]);
        assert_eq!(allowed_of(specs.as_array().unwrap()), ["2cpu-4gb", "4cpu-8gb", "8cpu-16gb"]);
    }

    #[test]
    fn states_map_from_instaboxs_words() {
        let at = |s: &str| state_of(&json!({ "id": "m_x", "state": s })).state;
        assert_eq!(at("running"), State::Running);
        assert_eq!(at("suspended"), State::Stopped);
        assert_eq!(at("resuming"), State::Starting);
        assert_eq!(at("deleted"), State::Gone);
        assert_eq!(at("error"), State::Failed);
    }
}
