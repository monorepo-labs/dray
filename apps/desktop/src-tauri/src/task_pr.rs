//! The branch a session's pull request is on, where its agent pushed under a
//! name of its own (#1838): `git push origin HEAD:my-fix` and a PR from
//! `my-fix` leave the tree on `worktree-<name>`, and every reader matching a
//! PR to a task by branch — merge card, auto merge, the bot's merge digest,
//! sidebar and phone marks — found nothing. Learned at each turn's end and
//! written to the row's `branch`, which [`store::session_branch`] then lets
//! beat a tree still on its own branch.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use crate::events::AgentEventPayload;
use crate::sink::Sink;
use crate::store;

/// Per session, the tool calls running `gh pr create` this turn.
static CREATING: Mutex<Option<HashMap<String, HashSet<String>>>> = Mutex::new(None);
/// Per session, the PR a `gh pr create` this turn printed.
static CREATED: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// Watches a main-thread event for a `gh pr create` and the URL it prints.
/// Only the call's own output counts: a `gh pr view` of another task's PR
/// prints a URL too.
pub fn note_tool(session_id: &str, payload: &AgentEventPayload) {
    match payload {
        AgentEventPayload::ToolCallStarted { call_id, input, raw_input, .. } => {
            let creates = input.to_string().contains("gh pr create")
                || raw_input.as_deref().is_some_and(|r| r.contains("gh pr create"));
            if creates {
                let mut creating = CREATING.lock().unwrap();
                creating.get_or_insert_default().entry(session_id.to_string()).or_default().insert(call_id.clone());
            }
        }
        AgentEventPayload::ToolCallCompleted { call_id, result } => {
            let was = CREATING
                .lock()
                .unwrap()
                .as_mut()
                .and_then(|c| c.get_mut(session_id))
                .is_some_and(|calls| calls.remove(call_id));
            if let Some(url) = was.then(|| pr_url(&result.text)).flatten() {
                CREATED.lock().unwrap().get_or_insert_default().insert(session_id.to_string(), url);
            }
        }
        _ => {}
    }
}

/// The last pull request URL in `text`, which is where `gh pr create` prints it.
fn pr_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .rev()
        .map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/' && c != ':' && c != '.' && c != '-'))
        .find(|w| {
            w.starts_with("https://")
                && crate::github::slug_from_pr_url(w).is_some()
                && w.rsplit('/').next().is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_string)
}

/// At a turn's end: records the branch session `session_id`'s work went to,
/// where that is not the one on its row. Only a session with a tree of its own
/// still on its own branch: one moved by `git checkout` says so itself, and a
/// shared checkout's HEAD is nobody's in particular.
pub async fn learn(session_id: &str, sink: &Sink) {
    let created = CREATED.lock().unwrap().as_mut().and_then(|c| c.remove(session_id));
    if let Some(creating) = CREATING.lock().unwrap().as_mut() {
        creating.remove(session_id);
    }
    let Ok(Some(item)) = store::get_session_index_item(session_id).await else { return };
    let Some(own) = item.worktree_name.as_deref().map(crate::git::worktree_branch) else { return };
    if item.worktree_removed || item.archived {
        return;
    }
    if crate::git::current_branch(&item.cwd).await.as_deref() != Some(own.as_str()) {
        return;
    }
    let branch = match created {
        Some(url) => created_head(&item.cwd, &url).await,
        None => None,
    };
    let branch = match branch {
        Some(b) => Some(b),
        None => crate::git::pushed_head(&item.cwd, &own).await,
    };
    let Some(branch) = branch.filter(|b| item.branch.as_deref() != Some(b.as_str())) else { return };
    if taken_by_another(&item, &branch).await {
        return;
    }
    match store::set_session_branch(session_id, branch).await {
        Ok(Some(row)) => {
            sink.emit(crate::orchestration::SESSION_CHANGED, &row).ok();
        }
        Ok(None) => {}
        Err(e) => eprintln!("[task pr] could not record {session_id}'s branch: {e:#}"),
    }
}

/// The head branch of the PR at `url`, where it is this repo's and its tip is
/// in this tree: a task may open a PR for work that is not its own.
async fn created_head(cwd: &str, url: &str) -> Option<String> {
    let out = crate::github::gh(cwd, &["pr", "view", url, "--json", "headRefName,headRefOid,isCrossRepository"]).await.ok()?;
    let pr: serde_json::Value = serde_json::from_str(&out).ok()?;
    if pr["isCrossRepository"].as_bool() != Some(false) {
        return None;
    }
    let (head, tip) = (pr["headRefName"].as_str()?, pr["headRefOid"].as_str()?);
    crate::git::has_commit(cwd, tip).await.then(|| head.to_string())
}

/// Whether another live session of the same project already lands on
/// `branch`, which would put one PR under two tasks.
async fn taken_by_another(item: &store::SessionIndexItem, branch: &str) -> bool {
    store::list_session_index_items(false).await.unwrap_or_default().iter().any(|other| {
        other.session_id != item.session_id
            && other.project_path == item.project_path
            && store::session_branch(other, None).as_deref() == Some(branch)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_url_gh_pr_create_prints() {
        let out = "Creating pull request for my-fix into main in o/r\n\nhttps://github.com/o/r/pull/42\n";
        assert_eq!(pr_url(out).as_deref(), Some("https://github.com/o/r/pull/42"));
    }

    #[test]
    fn takes_no_url_that_is_not_a_pr() {
        assert_eq!(pr_url("see https://github.com/o/r/issues/4 and https://github.com/o/r"), None);
        assert_eq!(pr_url("https://github.com/o/r/pull/new/my-fix"), None);
    }

    #[test]
    fn only_a_create_call_counts() {
        let started = |id: &str, cmd: &str| AgentEventPayload::ToolCallStarted {
            call_id: id.into(),
            name: "Bash".into(),
            tool_type: crate::events::ToolType::Shell,
            input: serde_json::json!({ "command": cmd }),
            raw_input: None,
            title: None,
        };
        let done = |id: &str, text: &str| AgentEventPayload::ToolCallCompleted {
            call_id: id.into(),
            result: crate::events::ToolResult {
                text: text.into(),
                is_error: false,
                structured: None,
                exit_code: Some(0),
                duration_ms: None,
                images: Vec::new(),
            },
        };
        let s = "task-pr-test";
        note_tool(s, &started("a", "gh pr view 7"));
        note_tool(s, &done("a", "https://github.com/o/r/pull/7"));
        assert!(CREATED.lock().unwrap().as_ref().is_none_or(|c| !c.contains_key(s)));
        note_tool(s, &started("b", "git push origin HEAD:my-fix && gh pr create --fill"));
        note_tool(s, &done("b", "https://github.com/o/r/pull/8\n"));
        let got = CREATED.lock().unwrap().as_mut().and_then(|c| c.remove(s));
        assert_eq!(got.as_deref(), Some("https://github.com/o/r/pull/8"));
    }
}
