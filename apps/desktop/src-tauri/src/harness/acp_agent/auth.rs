//! Signing an added agent in through ACP's own auth methods: what each agent
//! offers in `initialize`, whether it last said it needs signing in, and the
//! command or `authenticate` call that does it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use ts_rs::TS;

/// One way an agent offers to be signed in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    /// `terminal`: Dray runs the agent's own command with `args` in a
    /// terminal on its machine. `agent`: the agent signs itself in when asked
    /// through `authenticate`. Anything else this build can't run.
    pub kind: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
}

impl AuthMethod {
    /// Whether Dray knows how to run it.
    pub fn runnable(&self) -> bool {
        matches!(self.kind.as_str(), "terminal" | "agent")
    }
}

/// ACP's method list, from `initialize` or an `auth_required` error's data.
/// A method with no `type` is the agent's own (`agent`).
pub fn read(list: Option<&Value>) -> Vec<AuthMethod> {
    let Some(Value::Array(list)) = list else { return Vec::new() };
    list.iter()
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?.to_string();
            let name = m.get("name").and_then(Value::as_str).unwrap_or(&id).to_string();
            let kind = m.get("type").and_then(Value::as_str).unwrap_or("agent").to_string();
            let args = m
                .get("args")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            let env = m
                .get("env")
                .and_then(Value::as_object)
                .map(|e| e.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
                .unwrap_or_default();
            Some(AuthMethod { id, name, kind, args, env })
        })
        .collect()
}

static METHODS: LazyLock<Mutex<HashMap<String, Vec<AuthMethod>>>> = LazyLock::new(Default::default);
/// Agents that last said they need signing in, each with whether it said so
/// opening a session (pi ACP, by ACP's rule) rather than at a prompt (omp,
/// which opens a session signed out and fails the first prompt).
static SIGNED_OUT: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);

/// Keeps what `agent` offers; an empty list leaves the last one.
pub fn remember(agent: &str, methods: Vec<AuthMethod>) {
    if !methods.is_empty() {
        METHODS.lock().expect("acp auth poisoned").insert(agent.to_string(), methods);
    }
}

pub fn methods(agent: &str) -> Vec<AuthMethod> {
    METHODS.lock().expect("acp auth poisoned").get(agent).cloned().unwrap_or_default()
}

/// Marks `agent` signed out, answering whether that is news.
pub fn mark_signed_out(agent: &str, at_open: bool) -> bool {
    SIGNED_OUT.lock().expect("acp auth poisoned").insert(agent.to_string(), at_open).is_none()
}

/// A prompt answered: signed in, whatever it said before.
pub fn mark_signed_in(agent: &str) -> bool {
    SIGNED_OUT.lock().expect("acp auth poisoned").remove(agent).is_some()
}

/// A session opened: signed in only where opening is what failed before,
/// since omp opens one signed out.
pub fn opened(agent: &str) -> bool {
    let mut set = SIGNED_OUT.lock().expect("acp auth poisoned");
    if set.get(agent) == Some(&true) {
        set.remove(agent);
        return true;
    }
    false
}

pub fn signed_out(agent: &str) -> bool {
    SIGNED_OUT.lock().expect("acp auth poisoned").contains_key(agent)
}

pub fn forget(agent: &str) {
    METHODS.lock().expect("acp auth poisoned").remove(agent);
    SIGNED_OUT.lock().expect("acp auth poisoned").remove(agent);
}

/// Agents whose terminal sign-in is being waited on, one watch each.
static WATCHING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Waits out a terminal sign-in Dray can't see the end of, opening a
/// throwaway session every few seconds until the agent offers models, then
/// tells every client, so the picker fills the moment it lands. The command
/// ending is no signal: omp carries on into its own chat after setup.
pub fn watch(agent: String, sink: crate::sink::Sink) {
    if !WATCHING.lock().expect("acp auth poisoned").insert(agent.clone()) {
        return;
    }
    tokio::spawn(async move {
        let until = Instant::now() + Duration::from_secs(15 * 60);
        while Instant::now() < until {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let Ok(offered) = super::driver::probe(&agent).await else { continue };
            if offered.model.as_ref().is_some_and(|m| !m.choices.is_empty()) {
                landed(&agent, offered, &sink);
                break;
            }
        }
        WATCHING.lock().expect("acp auth poisoned").remove(&agent);
    });
}

/// A sign-in that went through: the list read signed out is dropped for
/// `offered`, and the picker told to read it again.
pub fn landed(agent: &str, offered: super::options::Offered, sink: &crate::sink::Sink) {
    mark_signed_in(agent);
    super::options::forget(agent);
    super::options::remember(agent, offered);
    super::notify_changed(sink);
    let _ = sink.emit("models_changed", ());
}

/// Whether a JSON-RPC error says the agent needs signing in: ACP's
/// `auth_required` (-32000), or omp's own sentence, since omp signed out
/// fails the prompt as an internal error telling the reader to `/login`.
pub fn is_auth_error(code: Option<i64>, message: &str) -> bool {
    code == Some(-32000)
        || crate::harness::mentions_any(
            message,
            &["auth_required", "authentication required", "not authenticated", "use /login", "no model selected"],
        )
}

/// The words of a JSON-RPC error: its `data.details` where the agent put the
/// real reason there, as omp does under a bare "Internal error".
pub fn error_text(error: &Value) -> Option<String> {
    let details = error.pointer("/data/details").and_then(Value::as_str).filter(|d| !d.trim().is_empty());
    details.or_else(|| error.get("message").and_then(Value::as_str)).map(|s| s.trim().to_string())
}

/// A command line for a shell: each word quoted where it needs it.
pub fn shell_line(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            if !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:@+,".contains(c)) {
                w.clone()
            } else {
                format!("'{}'", w.replace('\'', r"'\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// omp and pi ACP's real `authMethods`, as each answered `initialize`
    /// with terminal auth declared.
    #[test]
    fn omp_and_pi_methods_read() {
        let omp = read(Some(&json!([
            {"id": "agent", "name": "Use existing local credentials", "description": "…"},
            {"type": "terminal", "id": "terminal", "name": "Set up omp in terminal", "args": ["--acp-terminal-auth"]}
        ])));
        assert_eq!(omp[0].kind, "agent");
        assert_eq!(omp[1].kind, "terminal");
        assert_eq!(omp[1].args, vec!["--acp-terminal-auth"]);
        let pi = read(Some(&json!([
            {"id": "pi_terminal_login", "name": "Launch pi in the terminal", "type": "terminal", "args": ["--terminal-login"], "env": {}}
        ])));
        assert!(pi[0].runnable());
    }

    #[test]
    fn omps_signed_out_prompt_reads_as_auth() {
        let error = json!({"code": -32603, "message": "Internal error", "data": {"details": "No model selected.\n\nUse /login, set an API key environment variable…"}});
        let text = error_text(&error).unwrap();
        assert!(text.starts_with("No model selected"));
        assert!(is_auth_error(Some(-32603), &text));
        assert!(is_auth_error(Some(-32000), "Authentication required"));
        assert!(!is_auth_error(Some(-32603), "Internal error"));
    }

    #[test]
    fn a_shell_line_quotes_what_needs_it() {
        let line = shell_line(&["/a b/omp".into(), "--acp-terminal-auth".into(), "it's".into()]);
        assert_eq!(line, r"'/a b/omp' --acp-terminal-auth 'it'\''s'");
    }
}
