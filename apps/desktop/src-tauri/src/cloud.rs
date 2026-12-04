//! Dray Cloud's control plane (#857), as the app speaks to it: list the
//! signed-in user's machines, start one for a task, wake one, delete a settled
//! task's. The connections are `servers.rs`'s, each machine a `Saved` marked
//! `cloud`; this file only talks to the site, through the local server's
//! `cloud_api`, which holds the sign-in so the app never does (#1820).
//!
//! The contract is shared with `apps/web`'s `/api/app/cloud/machines` and
//! `dray-serve`, so a field here changes there too.

use serde::Deserialize;
use serde_json::{json, Value};

/// How long a start waits for the machine to answer, then a listing for its address.
pub const START: std::time::Duration = std::time::Duration::from_secs(90);

/// What `cloud_api` answers while nobody is signed in.
pub const SIGNED_OUT: &str = "signed_out";

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Starting,
    Running,
    Stopping,
    Stopped,
    Error,
    /// A state this build cannot spell costs that machine's phase, not the list.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Machine {
    /// Dray Cloud's id for the task's machine, kept while the provider's
    /// machine under it is archived and replaced.
    pub id: String,
    pub state: State,
    /// `None` until the provider gives the machine an address, and while the
    /// task is archived with no machine at all.
    #[serde(default)]
    pub url: Option<String>,
    /// This machine's serve token, its own.
    #[serde(default)]
    pub token: Option<String>,
    /// `task` or `bot`: a bot's own machine gets a row in Settings and only
    /// ever pauses. Absent from a control plane before bots.
    #[serde(default)]
    pub kind: Option<String>,
    /// A bot machine's bot, which its row is named after.
    #[serde(default)]
    pub name: Option<String>,
}

impl Machine {
    pub fn is_bot(&self) -> bool {
        self.kind.as_deref() == Some("bot")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Listing {
    pub machines: Vec<Machine>,
}

#[derive(Deserialize)]
struct One {
    machine: Machine,
}

/// One call under `/api/app/cloud`, through This Mac's server, answered as
/// JSON or a sentence the composer can show. [`SIGNED_OUT`] passes as is.
async fn call(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let args = json!({ "method": method, "path": path, "body": body });
    crate::servers::server_invoke(crate::servers::LOCAL.into(), "cloud_api".into(), args, None).await.map_err(|e| match e {
        Value::String(s) if s == SIGNED_OUT => s,
        Value::String(s) => s,
        other => other["message"].as_str().or(other["error"].as_str()).map(str::to_string).unwrap_or_else(|| other.to_string()),
    })
}

fn read<T: serde::de::DeserializeOwned>(body: Value) -> Result<T, String> {
    serde_json::from_value(body).map_err(|e| format!("Dray Cloud answered in a shape this build can't read: {e}"))
}

pub async fn list() -> Result<Listing, String> {
    read(call("GET", "machines", None).await?)
}

/// A new machine: for one task in `repo`, `owner/name`, billed to the repo's
/// org (`org` where the reader picked one of two, else the one that claims
/// it); or, with `kind` `bot`, a bot's own, `task` its name, on `org`.
pub async fn start(repo: Option<&str>, org: Option<&str>, size: Option<&str>, kind: Option<&str>, task: Option<&str>) -> Result<Machine, String> {
    let body = json!({ "repo": repo, "org": org, "size": size, "kind": kind, "task": task });
    read::<One>(call("POST", "machines", Some(body)).await?).map(|one| one.machine)
}

/// Deletes a machine for good. One already gone answers the same.
pub async fn delete(id: &str) -> Result<(), String> {
    call("DELETE", &format!("machines/{id}"), None).await.map(drop)
}

/// Wakes a paused machine, or restores an archived task onto a new one.
pub async fn resume(id: &str) -> Result<Machine, String> {
    read::<One>(call("POST", &format!("machines/{id}/resume"), None).await?).map(|one| one.machine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_listing() {
        let listing: Listing = serde_json::from_value(json!({
            "machines": [
                { "id": "6f1c0c1e-1", "state": "running", "url": "wss://a.instabox.dev", "token": "ab" },
                { "id": "6f1c0c1e-2", "state": "hibernating", "url": null, "token": "cd" },
            ],
        }))
        .unwrap();
        assert_eq!(listing.machines[0].state, State::Running);
        assert_eq!(listing.machines[0].token.as_deref(), Some("ab"));
        assert_eq!(listing.machines[1].state, State::Unknown);
        assert_eq!(listing.machines[1].url, None);
    }
}
