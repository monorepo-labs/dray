//! The frontend's own failures, as the webview reports them: a render crash,
//! an uncaught throw or rejection, a failed call on a path that matters.
//!
//! Each arrives already reduced to closed codes, and each is reduced again
//! here, since the webview is only a caller: whatever it sends, nothing that
//! leaves is a message, an argument or a path (see [`analytics::error`]).

use std::collections::HashSet;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::analytics;

/// Reports a render error the frontend's crash screen caught: React's error
/// code and the component stack as `name@bundle:line:col` frames of our own
/// bundle.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn track_render_error(code: Option<u32>, frames: Vec<String>) {
    analytics::error("render", json!({ "react_code": code, "frames": own_frames(frames) }));
}

/// How an uncaught failure reached the window: a throw, or a promise nobody
/// caught.
#[derive(Deserialize, Serialize, Clone, Copy, Debug)]
#[serde(rename_all = "snake_case")]
pub enum ScriptErrorKind {
    Uncaught,
    Rejection,
}

/// What was thrown, by its built-in class alone: a class of our own or a
/// library's names something, so it reads `other_error`.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Thrown {
    Error,
    TypeError,
    RangeError,
    ReferenceError,
    SyntaxError,
    UriError,
    EvalError,
    AggregateError,
    DomException,
    OtherError,
    /// A bare string, which is what a failed `invoke` rejects with.
    String,
    #[serde(other)]
    Other,
}

/// Reports an uncaught throw or rejection by where it broke: frames of our own
/// bundle, and the command whose rejection nobody caught where the webview
/// could tell. The webview reports each frame signature once per run.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn track_script_error(kind: ScriptErrorKind, thrown: Thrown, frames: Vec<String>, command: Option<String>) {
    let kind = match kind {
        ScriptErrorKind::Uncaught => "uncaught",
        ScriptErrorKind::Rejection => "rejection",
    };
    analytics::error(
        kind,
        json!({ "thrown": thrown, "frames": own_frames(frames), "command": command.filter(|c| is_command(c)) }),
    );
}

/// Why a call failed, read by the webview off the rejection. `refused` is the
/// server, or drayhq.com, answering with a sentence of its own.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CallFailure {
    Unreachable,
    Timeout,
    SignedOut,
    UnknownCommand,
    #[serde(rename = "http_4xx")]
    Http4xx,
    #[serde(rename = "http_5xx")]
    Http5xx,
    Ipc,
    Refused,
    #[serde(other)]
    Other,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum CloudMethod {
    Get,
    Put,
    Post,
    Delete,
}

/// Reports a failed call on a path that matters: the command, the failure's
/// class, and whether it went to another machine. A `cloud_api` call adds its
/// method and its route, every segment that is not one of the API's own words
/// cut to `*`, so no org or project name leaves.
///
/// Once per report for this server's life, checked here because only the
/// route is what repeats: two projects' builds failing are one route.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn track_call_failed(command: String, class: CallFailure, remote: bool, method: Option<CloudMethod>, path: Option<String>) {
    if let Some(props) = call_report(command, class, remote, method, path) {
        if first_time(&props) {
            analytics::error("call", props);
        }
    }
}

fn call_report(command: String, class: CallFailure, remote: bool, method: Option<CloudMethod>, path: Option<String>) -> Option<Value> {
    // Being signed out of Dray is a choice, not a failure.
    if !is_command(&command) || class == CallFailure::SignedOut {
        return None;
    }
    let mut props = json!({ "command": command, "class": class, "remote": remote });
    if command == "cloud_api" {
        props["method"] = json!(method);
        props["route"] = json!(path.as_deref().map(cloud_route));
    }
    Some(props)
}

fn first_time(props: &Value) -> bool {
    static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.get_or_insert_with(HashSet::new).insert(props.to_string())
}

/// Keeps only frames spelled `name@bundle.js:line:col` from a short alphabet,
/// so no message text or path reaches an event whatever the caller sends.
fn own_frames(frames: Vec<String>) -> Vec<String> {
    frames
        .into_iter()
        .filter(|f| {
            f.len() <= 120
                && f.contains(".js:")
                && f.chars().all(|c| c.is_ascii_alphanumeric() || "_$.@:-".contains(c))
        })
        .take(8)
        .collect()
}

/// A command is one of ours by shape: a short snake_case word.
fn is_command(name: &str) -> bool {
    (1..=48).contains(&name.len()) && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `orgs/acme/projects/web/build` → `orgs/*/projects/*/build`. The words are
/// the paths `cloudAccount.ts` and `cloudBots.ts` build.
fn cloud_route(path: &str) -> String {
    const WORDS: [&str; 8] = ["orgs", "projects", "env", "build", "bots", "checkout", "credits", "manage"];
    path.split('/')
        .take(8)
        .map(|seg| if seg.is_empty() || WORDS.contains(&seg) { seg } else { "*" })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_bundle_frames() {
        let frames = vec![
            "Chat@index-Bq3x.js:12:345".to_string(),
            "@index-Bq3x.js:1:2".to_string(),
            "/home/sam/secret project/x.js:1:2".to_string(),
            "Error: could not open /Users/sam/acme".to_string(),
            "x@vendor.tsx:1:2".to_string(),
        ];
        assert_eq!(own_frames(frames), ["Chat@index-Bq3x.js:12:345", "@index-Bq3x.js:1:2"]);
    }

    #[test]
    fn cuts_names_out_of_cloud_routes() {
        assert_eq!(cloud_route(""), "");
        assert_eq!(cloud_route("bots/checkout"), "bots/checkout");
        assert_eq!(cloud_route("orgs/acme/projects/acme-web/build"), "orgs/*/projects/*/build");
    }

    #[test]
    fn two_projects_failing_one_route_report_once() {
        let report = |path: &str| {
            call_report("cloud_api".into(), CallFailure::Http5xx, false, Some(CloudMethod::Post), Some(path.into())).unwrap()
        };
        let first = report("orgs/acme/projects/web/build");
        assert_eq!(first["route"], "orgs/*/projects/*/build");
        assert!(first_time(&first));
        assert!(!first_time(&report("orgs/acme/projects/api/build")));
        assert!(call_report("not a command".into(), CallFailure::Other, false, None, None).is_none());
    }

    #[test]
    fn being_signed_out_is_no_failure() {
        assert!(call_report("cloud_api".into(), CallFailure::SignedOut, false, Some(CloudMethod::Get), Some("bots".into())).is_none());
    }

    #[test]
    fn command_names_are_words() {
        assert!(is_command("send_msg"));
        assert!(!is_command("send msg"));
        assert!(!is_command("/Users/sam"));
        assert!(!is_command(""));
    }

    #[test]
    fn an_unknown_thrown_kind_still_parses() {
        let thrown: Thrown = serde_json::from_value(json!("weird_error")).unwrap();
        assert_eq!(thrown, Thrown::Other);
        let class: CallFailure = serde_json::from_value(json!("http_5xx")).unwrap();
        assert_eq!(class, CallFailure::Http5xx);
    }
}
