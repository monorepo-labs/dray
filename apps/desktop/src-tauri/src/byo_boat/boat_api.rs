//! Boat's API, for [`super::sandbox::Conn`]: https://boat.dev/api/v1, the
//! reader's key as a bearer token. Everything Boat-shaped stays here —
//! `bx_` ids, subdomain URLs, hosting the port again on a running sandbox,
//! labels, the delete confirm header, saved snapshots as a plan feature.

use super::sandbox::{self, Ran, Refusal, Sandbox, Snap, Source, State, AWAKE_TTL, PORT, QUICK, WORK_TTL};
use crate::analytics::ConnectFailure;
use reqwest::Method;
use serde_json::{json, Value};
use std::time::Duration;

const API: &str = "https://boat.dev/api/v1";
const WHO: &str = "Boat";

/// Boat's sizes, smallest first: its name, vCPUs and GB of memory.
pub const SIZES: &[sandbox::Size] = &[("small", 2, 4), ("default", 4, 8), ("large", 8, 16), ("xlarge", 16, 32)];

/// Dray's machine image, shared publicly on Boat (Yogesh's OK, 2026-12-06):
/// any account can start from it. The code follows the `dray-cloud` snapshot
/// in Dray's account, so whatever `cloud-snapshot.sh` saves there is what
/// every reader's machine starts from — sealed, with no login on it.
const SHARED_IMAGE: &str = "bsh_8B0qnkoayfJD9t7f775Q3in02gwliLWhd9iRYC0Dsnp";

/// The image a machine starts from where its project has no base.
/// `DRAY_BOAT_IMAGE` names another, such as a snapshot of the reader's own.
pub fn image() -> String {
    std::env::var("DRAY_BOAT_IMAGE").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| SHARED_IMAGE.into())
}

fn api_base() -> String {
    std::env::var("DRAY_BOAT_API").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| API.into())
}

/// One Boat call.
async fn call(key: &str, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, Refusal> {
    call_once(key, None, method, path, body, wait).await
}

/// [`call`], which Boat does once however often it is asked with one `once`.
async fn call_once(key: &str, once: Option<&str>, method: Method, path: &str, body: Option<Value>, wait: Duration) -> Result<Value, Refusal> {
    let auth = format!("Bearer {key}");
    // Boat refuses a delete whose confirm header does not name the sandbox.
    let id = path.rsplit('/').next().unwrap_or_default().to_string();
    let mut headers = vec![("Authorization", auth.as_str())];
    if method == Method::DELETE {
        headers.push(("X-Ascii-Confirm-Delete", id.as_str()));
    }
    headers.extend(once.map(|once| ("Idempotency-Key", once)));
    sandbox::http(WHO, method, &format!("{}{path}", api_base()), &headers, body.as_ref(), wait).await
}

fn state_of(answer: &Value) -> Result<Sandbox, Refusal> {
    let sandbox = answer.get("sandbox").ok_or_else(|| Refusal::new(WHO, "answered without the sandbox."))?;
    let id = sandbox.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let state = match sandbox.get("state").and_then(Value::as_str) {
        Some("ready" | "idle" | "running") => State::Running,
        Some("archiving" | "archived") => State::Stopped,
        Some("error" | "cancelled") => State::Failed,
        Some("deleting" | "deleted") => State::Gone,
        _ => State::Starting,
    };
    Ok(Sandbox { id, state })
}

pub async fn verify(key: &str) -> Result<Option<String>, (ConnectFailure, String)> {
    let unless_unreached = |r: &Refusal, why| if r.unreached { ConnectFailure::Unreachable } else { why };
    let me = call(key, Method::GET, "/me", None, QUICK)
        .await
        .map_err(|r| (unless_unreached(&r, ConnectFailure::Rejected), super::KEY_REFUSED.to_string()))?;
    call(key, Method::GET, "/sandboxes?label=dray%3Dbyo&limit=1", None, QUICK)
        .await
        .map_err(|r| (unless_unreached(&r, ConnectFailure::NoAccess), format!("{} {r}", super::CANT_LIST)))?;
    Ok(me.pointer("/user/login").and_then(Value::as_str).map(str::to_string))
}

/// The org the key acts in, by name. An org key lists its own org alone; an
/// account key lists every org it is in, the one it acts in marked active
/// (measured 2026-12-12).
pub async fn org(key: &str) -> Option<String> {
    let answer = call(key, Method::GET, "/orgs", None, QUICK).await.ok()?;
    let orgs = answer.get("orgs")?.as_array()?;
    let org = match orgs.as_slice() {
        [one] => one,
        many => many.iter().find(|o| o.get("active").and_then(Value::as_bool) == Some(true))?,
    };
    org.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string)
}

/// The sizes `machineTypes` in `GET /limits` says the plan starts now.
pub async fn allowed_sizes(key: &str) -> Vec<&'static str> {
    let types = call(key, Method::GET, "/limits", None, QUICK)
        .await
        .ok()
        .and_then(|limits| limits.get("machineTypes").and_then(Value::as_array).cloned());
    match types {
        Some(types) => allowed_of(&types),
        None => sandbox::Provider::Boat.basic_sizes().to_vec(),
    }
}

pub fn allowed_of(types: &[Value]) -> Vec<&'static str> {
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

/// `cloud.json` is written empty: the image waits for both files before it
/// starts the server, and an empty one names no control plane.
pub async fn create(key: &str, once: &str, from: Source<'_>, name: &str, size: &str, files: &[(&str, &str)]) -> Result<String, Refusal> {
    let from = match from {
        Source::Image(code) | Source::Snapshot(code) => code,
    };
    let files: Vec<Value> = files.iter().map(|(path, content)| json!({ "path": path, "content": content })).collect();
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
    let answer = call_once(key, Some(once), Method::POST, "/sandboxes", Some(body), Duration::from_secs(120)).await?;
    Ok(state_of(&answer)?.id)
}

pub async fn get(key: &str, id: &str) -> Result<Sandbox, Refusal> {
    state_of(&call(key, Method::GET, &format!("/sandboxes/{id}"), None, QUICK).await?)
}

/// A create's hosted port answers 502 until it is hosted on the running
/// machine, so it is hosted again; the URL is by the sandbox's subdomain.
pub async fn host(key: &str, id: &str) -> Result<String, Refusal> {
    let host = json!({ "port": PORT, "public": true, "localhost": true });
    call(key, Method::POST, &format!("/sandboxes/{id}/host"), Some(host), QUICK).await?;
    let answer = call(key, Method::GET, &format!("/sandboxes/{id}"), None, QUICK).await?;
    let subdomain = answer
        .pointer("/sandbox/subdomain")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Refusal::new(WHO, "gave the sandbox no address."))?;
    Ok(format!("wss://{subdomain}-{PORT}.on.boat.dev"))
}

pub async fn stop(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::POST, &format!("/sandboxes/{id}/stop"), None, QUICK).await.map(drop)
}

/// Resumes a stopped sandbox at the size it was stopped at.
pub async fn resume(key: &str, id: &str) -> Result<(), Refusal> {
    let body = json!({ "ttlSeconds": AWAKE_TTL });
    call(key, Method::POST, &format!("/sandboxes/{id}/resume"), Some(body), QUICK).await.map(drop)
}

/// Stops the sandbox, waits for its disk to be snapshotted, and resumes it
/// as `size` from that disk (`boat resume --type`). A plan refusal leaves it
/// stopped, at its old size.
pub async fn resize(key: &str, id: &str, size: &str) -> Result<(), Refusal> {
    stop(key, id).await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10 * 60);
    let body = json!({ "type": size, "ttlSeconds": AWAKE_TTL });
    loop {
        // `archiving` reads as stopped everywhere else, but a resume then lands
        // on the live machine, which can't change size: Boat refuses it
        // (measured 2026-12-16). Only `archived` takes a new size.
        let archived = call(key, Method::GET, &format!("/sandboxes/{id}"), None, QUICK).await?.pointer("/sandbox/state").and_then(Value::as_str)
            == Some("archived");
        if archived {
            match call(key, Method::POST, &format!("/sandboxes/{id}/resume"), Some(body.clone()), QUICK).await {
                Ok(_) => return Ok(()),
                Err(e) if e.unreached || e.code.contains("plan_required") => return Err(e),
                // Still settling the stop: the refusal says to retry once it reads stopped.
                Err(e) if tokio::time::Instant::now() > deadline => return Err(e),
                Err(_) => {}
            }
        }
        if tokio::time::Instant::now() > deadline {
            return Err(Refusal::new(WHO, "took too long to stop the sandbox."));
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

pub async fn delete(key: &str, id: &str) -> Result<(), Refusal> {
    call(key, Method::DELETE, &format!("/sandboxes/{id}"), None, QUICK).await.map(drop)
}

/// The script and `env` ride stdin and the environment, which Boat keeps out
/// of its command history.
pub async fn exec(key: &str, id: &str, script: &str, env: &Value, wait: u64) -> Result<Ran, Refusal> {
    let body = json!({ "command": "bash -l -s", "stdin": script, "env": env, "timeoutSeconds": wait });
    let answer = call(key, Method::POST, &format!("/sandboxes/{id}/commands"), Some(body), Duration::from_secs(wait + 30)).await?;
    Ok(Ran {
        exit: answer.get("exitCode").and_then(Value::as_i64).unwrap_or(-1),
        stdout: answer.get("stdout").and_then(Value::as_str).unwrap_or_default().to_string(),
    })
}

pub async fn exec_detached(key: &str, id: &str, command: &str, env: &Value) -> Result<(), Refusal> {
    let body = json!({ "command": command, "detached": true, "env": env });
    call(key, Method::POST, &format!("/sandboxes/{id}/commands"), Some(body), QUICK).await.map(drop)
}

pub async fn put_file(key: &str, id: &str, path: &str, text: &str) -> Result<Ran, Refusal> {
    let body = json!({
        "command": "bash -s",
        "stdin": format!("{}\n", sandbox::PUT_SH).replace("cat > \"$p.tmp\"", "printf %s \"$DRAY_FILE\" > \"$p.tmp\""),
        "env": { "DRAY_PATH": path, "DRAY_FILE": text },
        "timeoutSeconds": 30,
    });
    let answer = call(key, Method::POST, &format!("/sandboxes/{id}/commands"), Some(body), Duration::from_secs(60)).await?;
    Ok(Ran { exit: answer.get("exitCode").and_then(Value::as_i64).unwrap_or(-1), stdout: String::new() })
}

pub async fn fork(key: &str, once: &str, source: &str, size: &str) -> Result<String, Refusal> {
    let body = json!({
        "labels": { "dray": "byo" },
        "ttlSeconds": AWAKE_TTL,
        "noEnv": true,
        // The source's logins are the point of forking it: without this Boat
        // strips credential files from a no-env fork.
        "keepFiles": true,
        "type": size,
    });
    let answer = call_once(key, Some(once), Method::POST, &format!("/sandboxes/{source}/fork"), Some(body), Duration::from_secs(120)).await?;
    answer
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| answer.pointer("/sandbox/id").and_then(Value::as_str))
        .map(str::to_string)
        .ok_or_else(|| Refusal::new(WHO, "answered the fork without its id."))
}

pub async fn save_snapshot(key: &str, id: &str, name: &str) -> Result<bool, Refusal> {
    let body = json!({ "sandboxId": id, "name": name });
    match call(key, Method::POST, "/saved-snapshots", Some(body), Duration::from_secs(120)).await {
        Ok(_) => Ok(true),
        Err(e) if e.code == "plan_required" => Ok(false),
        Err(e) => Err(e),
    }
}

pub async fn snapshot_state(key: &str, name: &str) -> Result<Snap, Refusal> {
    let answer = match call(key, Method::GET, &format!("/saved-snapshots/{name}"), None, QUICK).await {
        Ok(answer) => answer,
        Err(e) if e.not_found() => return Ok(Snap::Missing),
        Err(e) => return Err(e),
    };
    let snapshot = answer.get("snapshot").unwrap_or(&answer);
    Ok(match snapshot.get("status").and_then(Value::as_str) {
        Some("ready") => Snap::Ready,
        Some("failed") => Snap::Failed(snapshot.get("error").and_then(Value::as_str).unwrap_or("Boat couldn't save it.").into()),
        _ => Snap::Saving,
    })
}

pub async fn delete_snapshot(key: &str, name: &str) -> Result<(), Refusal> {
    call(key, Method::DELETE, &format!("/saved-snapshots/{name}"), None, QUICK).await.map(drop)
}

/// A $100 feature since December 2026 (`savedSnapshots` in
/// `/limits?include=features`). Where Boat does not say, the save is tried
/// and its `plan_required` answers. `DRAY_BOAT_FORK_BASES=1` answers no, to
/// try the stopped-sandbox path on an account that has them.
pub async fn keeps_snapshots(key: &str) -> bool {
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

/// Sets the time left from now, up or down: Boat's timer counts no activity.
async fn set_ttl(key: &str, id: &str, seconds: u64) -> Result<(), Refusal> {
    call(key, Method::PATCH, &format!("/sandboxes/{id}"), Some(json!({ "ttlSeconds": seconds })), QUICK).await.map(drop)
}

pub async fn keep_awake(key: &str, id: &str) -> Result<(), Refusal> {
    set_ttl(key, id, AWAKE_TTL).await
}

/// A trial account is refused more than two hours, and gets [`AWAKE_TTL`].
pub async fn hold_awake(key: &str, id: &str) -> Result<(), Refusal> {
    match set_ttl(key, id, WORK_TTL).await {
        Err(e) if !e.unreached => keep_awake(key, id).await,
        done => done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn states_map_from_boats_words() {
        let at = |s: &str| state_of(&json!({ "sandbox": { "id": "bx_1", "state": s } })).unwrap().state;
        assert_eq!(at("idle"), State::Running);
        assert_eq!(at("archived"), State::Stopped);
        assert_eq!(at("cancelled"), State::Failed);
        assert_eq!(at("deleting"), State::Gone);
        assert_eq!(at("provisioning"), State::Starting);
    }
}
