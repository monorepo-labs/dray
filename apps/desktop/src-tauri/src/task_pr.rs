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

/// What one session's turn has done so far that says where its work went.
#[derive(Default)]
struct Turn {
    /// Calls running `gh pr create` or `glab mr create`, and the PR or MR the
    /// last one printed.
    creating: HashSet<String>,
    created: Option<String>,
    /// Calls running `git push`, and whether one succeeded.
    pushing: HashSet<String>,
    pushed: bool,
}

static TURNS: Mutex<Option<HashMap<String, Turn>>> = Mutex::new(None);

/// Watches a main-thread event for a `git push` or a `gh pr create` and the
/// URL it prints. Only a call's own output counts: a `gh pr view` of another
/// task's PR prints a URL too, and a tree that pulled someone's branch sits on
/// its tip without having pushed anything.
pub fn note_tool(session_id: &str, payload: &AgentEventPayload) {
    match payload {
        AgentEventPayload::ToolCallStarted { call_id, input, raw_input, .. } => {
            let said = |needle: &str| {
                input.to_string().contains(needle) || raw_input.as_deref().is_some_and(|r| r.contains(needle))
            };
            let (creates, pushes) = (said("gh pr create") || said("glab mr create"), said("git push"));
            if creates || pushes {
                let mut turns = TURNS.lock().unwrap();
                let turn = turns.get_or_insert_default().entry(session_id.to_string()).or_default();
                if creates {
                    turn.creating.insert(call_id.clone());
                }
                if pushes {
                    turn.pushing.insert(call_id.clone());
                }
            }
        }
        AgentEventPayload::ToolCallCompleted { call_id, result } => {
            let mut turns = TURNS.lock().unwrap();
            let Some(turn) = turns.as_mut().and_then(|t| t.get_mut(session_id)) else { return };
            if turn.pushing.remove(call_id) && !result.is_error {
                turn.pushed = true;
            }
            if turn.creating.remove(call_id) {
                if let Some(url) = pr_url(&result.text) {
                    turn.created = Some(url);
                }
            }
        }
        _ => {}
    }
}

/// The last pull request or merge request URL in `text`, which is where `gh
/// pr create` and `glab mr create` print it.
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
/// where that is not the one on its row and its turn pushed or opened a PR.
/// Only a session with a tree of its own
/// still on its own branch: one moved by `git checkout` says so itself, and a
/// shared checkout's HEAD is nobody's in particular.
pub async fn learn(session_id: &str, sink: &Sink) {
    let Some(turn) = TURNS.lock().unwrap().as_mut().and_then(|t| t.remove(session_id)) else { return };
    let Ok(Some(item)) = store::get_session_index_item(session_id).await else { return };
    let Some(own) = item.worktree_name.as_deref().map(crate::git::worktree_branch) else { return };
    if item.worktree_removed || item.archived {
        return;
    }
    if crate::git::current_branch(&item.cwd).await.as_deref() != Some(own.as_str()) {
        return;
    }
    let branch = match turn.created {
        Some(url) => created_head(&item.cwd, &url).await,
        None => None,
    };
    let branch = match branch {
        Some(b) => Some(b),
        None if turn.pushed => crate::git::pushed_head(&item.cwd, &own).await,
        None => None,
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
    if crate::gitlab::project_from_mr_url(url).is_some() {
        return crate::gitlab::created_head(cwd, url).await;
    }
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
    fn finds_the_url_glab_mr_create_prints() {
        let out = "Creating merge request for fix into dev in acme/platform/app\n\n!8 fix (fix)\n https://gitlab.example.com/acme/platform/app/-/merge_requests/8\n";
        assert_eq!(pr_url(out).as_deref(), Some("https://gitlab.example.com/acme/platform/app/-/merge_requests/8"));
        assert_eq!(pr_url("https://gitlab.example.com/acme/app/-/issues/8"), None);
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
        let take = || TURNS.lock().unwrap().as_mut().and_then(|t| t.remove(s));
        note_tool(s, &started("a", "gh pr view 7"));
        note_tool(s, &done("a", "https://github.com/o/r/pull/7"));
        note_tool(s, &started("p", "git pull origin feature-x"));
        note_tool(s, &done("p", "Fast-forward"));
        assert!(take().is_none(), "neither a view nor a pull says where this tree's work went");

        note_tool(s, &started("b", "git push origin HEAD:my-fix && gh pr create --fill"));
        note_tool(s, &done("b", "https://github.com/o/r/pull/8\n"));
        let turn = take().unwrap();
        assert!(turn.pushed);
        assert_eq!(turn.created.as_deref(), Some("https://github.com/o/r/pull/8"));
    }
}
