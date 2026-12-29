//! What a button says to a task's own agent (`lib/sendToTask.ts`,
//! `lib/fixConflicts.ts`, `lib/baseFix.ts`), and which tasks were asked to mend
//! their pull request (`hooks/useFixAsks.ts`).

use std::collections::BTreeMap;

use dray_core::events::ReplyRef;
use dray_core::github::PrMark;
use dray_core::stalls::pr_status;
use dray_core::store::SessionIndexItem;
use rune::Tx;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ui_wire::error_text;

use crate::{App, Prefs};

impl App {
    /// Sends a session a prompt on its own settings: a message from a button
    /// must not move the model or stance it runs on.
    pub fn send_to_task(
        &mut self,
        task: &SessionIndexItem,
        prompt: String,
        tx: &mut Tx,
        land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
    ) {
        self.tell_task(task, to_task(task, prompt), tx, land);
    }

    /// Sends a session the reader's own words from outside its chat, about the
    /// message or question `reply` names.
    pub fn reply_to_task(
        &mut self,
        task: &SessionIndexItem,
        words: String,
        reply: ReplyRef,
        tx: &mut Tx,
        land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
    ) {
        let mut args = to_task(task, words);
        let from = ui_store::origin();
        args["replyTo"] = json!(reply);
        args["device"] = json!(from.device);
        args["sentAt"] = json!(from.sent_at);
        self.tell_task(task, args, tx, land);
    }

    fn tell_task(
        &mut self,
        task: &SessionIndexItem,
        args: Value,
        tx: &mut Tx,
        land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
    ) {
        if task.archived {
            // React throws it, and draws the error with its `Error: ` in front.
            let why = "Error: This task is settled. Unsettle it to send it work.";
            return land(self, Err(why.into()), tx);
        }
        self.call("send_msg", args, move |app, reply, tx| {
            land(app, reply.map(drop).map_err(|e| error_text(&e)), tx)
        });
    }
}

fn to_task(task: &SessionIndexItem, prompt: String) -> Value {
    json!({
        "sessionId": task.session_id,
        "prompt": prompt,
        "attachmentPaths": [],
        "harness": task.harness,
        "model": task.model,
        "effort": task.effort,
        "permissionMode": task.permission_mode,
        "fast": task.fast,
        "cwd": task.cwd,
        "branch": null,
        "useWorktree": false,
        "worktreeName": null,
        "baseRef": null,
        "isNewSession": false,
    })
}

/// Asks a task's own agent, which holds the branch, to resolve its PR's
/// conflicts and push.
pub fn fix_conflicts_prompt(number: u64) -> String {
    format!("PR #{number} has merge conflicts with its base branch. Fix them and push.")
}

/// An app whose build failed in a sandbox base, with where the base lives.
pub struct BaseFix<'a> {
    pub repo: &'a str,
    pub name: &'a str,
    pub path: &'a str,
    pub build: &'a str,
    pub error: &'a str,
    /// The server kept the build's whole output, which `dray sandbox base log` prints.
    pub log: bool,
    /// The machine holding the base, as `dray machine ls` names it; `None` for
    /// the one the task runs on.
    pub machine: Option<&'a str>,
}

/// The brief of the task Fix starts on a base's failed app: the app, its build
/// and the error, and how to mend the base rather than leave a note.
pub fn base_fix_prompt(fix: &BaseFix) -> String {
    let BaseFix {
        repo,
        name,
        path,
        build,
        error,
        ..
    } = fix;
    let sandbox = match fix.machine {
        Some(machine) => format!("dray sandbox --machine {}", Value::from(machine)),
        None => "dray sandbox".into(),
    };
    let whose = if *path == "." { "the repo's root" } else { path };
    let mut lines = vec![
        format!("{name} ({whose}) failed to build in the Boat sandbox base for {repo}."),
        String::new(),
        format!("Its build command: `{build}`"),
        String::new(),
        "The error from the base build:".into(),
        "```".into(),
        error.trim().into(),
        "```".into(),
        String::new(),
    ];
    if fix.log {
        lines.push(format!(
            "Those are the lines naming the error. The build's whole output: `{sandbox} base log {repo} --app {path}`"
        ));
        lines.push(String::new());
    }
    lines.push(format!(
        "Work out what the base is missing, a system package, a setup step or a wrong command, and fix the base's setup with `{sandbox} base set {repo} …`; `{sandbox} base show {repo}` shows it. A system package goes in --install, before the project's own install. Then rebuild with `{sandbox} base build {repo} --no-wait` and follow it with `{sandbox} base wait {repo} --max-minutes 1` until it ends, again until {name} builds. Change the project's own code only where the build itself is broken, and say so."
    ));
    lines.join("\n")
}

/// Kept across launches, so a relaunch still says how long a fix has run.
const FIX_ASKS: &str = "ade.fixAsks";
const FIX_ASKS_CAP: usize = 200;

/// A task asked to mend its PR: which PR, the status it was asked about
/// ([`pr_status`]'s word), and when, in milliseconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixAsk {
    pub pr: u64,
    pub status: String,
    pub at: i64,
}

impl FixAsk {
    /// Whether `pr` has moved off what was asked. `unknown` holds: it is
    /// GitHub's recompute after a push, not an answer.
    pub fn done(&self, pr: &PrMark) -> bool {
        // A draft's red check is stale by design, so it reads as a draft.
        let status = match pr_status(pr) {
            "checksFailing" if pr.is_draft => "draft",
            status => status,
        };
        pr.number != self.pr || (status != self.status && status != "unknown")
    }
}

/// Every standing ask, by session id.
pub fn fix_asks(prefs: &Prefs) -> BTreeMap<String, FixAsk> {
    let kept = prefs.get(FIX_ASKS).cloned();
    kept.and_then(|asks| serde_json::from_value(asks).ok())
        .unwrap_or_default()
}

/// Notes that a task was asked to fix `status` on PR `pr`. An ask already
/// standing for the same problem keeps its time, so a second nudge never hides
/// how long the first has run.
pub fn record_fix_ask(prefs: &mut Prefs, session: &str, pr: u64, status: &str, at: i64) {
    let mut asks = fix_asks(prefs);
    if asks
        .get(session)
        .is_some_and(|was| was.pr == pr && was.status == status)
    {
        return;
    }
    let status = status.into();
    asks.insert(session.into(), FixAsk { pr, status, at });
    while asks.len() > FIX_ASKS_CAP {
        let oldest = asks.iter().min_by_key(|(_, a)| a.at).map(|(id, _)| id.clone());
        oldest.and_then(|id| asks.remove(&id));
    }
    prefs.set(FIX_ASKS, json!(asks));
}

/// Drops each ask whose task's PR has moved off what it was asked about. A task
/// with no mark read yet keeps its ask.
pub fn prune_fix_asks<'a>(prefs: &mut Prefs, prs: impl IntoIterator<Item = (&'a str, Option<&'a PrMark>)>) {
    let mut asks = fix_asks(prefs);
    let before = asks.len();
    for (id, pr) in prs {
        if let (Some(ask), Some(pr)) = (asks.get(id), pr)
            && ask.done(pr)
        {
            asks.remove(id);
        }
    }
    if asks.len() != before {
        prefs.set(FIX_ASKS, json!(asks));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIX: BaseFix = BaseFix {
        repo: "acme/app",
        name: "core",
        path: "crates/core",
        build: "cargo build --manifest-path crates/core/Cargo.toml",
        error: "  error: linking with `cc` failed\n",
        log: false,
        machine: None,
    };

    #[test]
    fn a_base_fix_carries_the_app_its_build_and_the_error() {
        let prompt = base_fix_prompt(&FIX);
        for part in [
            "core (crates/core) failed to build in the Boat sandbox base for acme/app.",
            "`cargo build --manifest-path crates/core/Cargo.toml`",
            "```\nerror: linking with `cc` failed\n```",
            "`dray sandbox base set acme/app …`",
            "`dray sandbox base build acme/app --no-wait`",
        ] {
            assert!(prompt.contains(part), "{part}");
        }
        assert!(!prompt.contains("base log"));
    }

    #[test]
    fn a_base_fix_names_the_full_log_where_the_server_kept_one() {
        let prompt = base_fix_prompt(&BaseFix { log: true, ..FIX });
        assert!(prompt.contains("`dray sandbox base log acme/app --app crates/core`"));
    }

    #[test]
    fn a_base_fix_points_every_command_at_the_machine_holding_the_base() {
        let machine = Some("build box");
        let prompt = base_fix_prompt(&BaseFix { machine, ..FIX });
        assert!(prompt.contains("`dray sandbox --machine \"build box\" base set acme/app …`"));
        assert!(!prompt.contains("`dray sandbox base"));
    }

    fn pr(mergeable: &str, state: &str) -> PrMark {
        serde_json::from_value(json!({
            "number": 908,
            "url": "",
            "headRefName": "b",
            "isDraft": false,
            "state": "OPEN",
            "checksState": "CLEAR",
            "mergeable": mergeable,
            "mergeStateStatus": state,
            "reviewDecision": null,
        }))
        .expect("a mark")
    }

    #[test]
    fn an_ask_keeps_its_first_time_and_clears_once_the_pr_moves() {
        let mut prefs = Prefs::default();
        record_fix_ask(&mut prefs, "a", 908, "conflict", 1000);
        record_fix_ask(&mut prefs, "a", 908, "conflict", 5000);
        assert_eq!(fix_asks(&prefs)["a"].at, 1000);

        // Not read yet, or GitHub recomputing: held.
        prune_fix_asks(&mut prefs, [("a", None)]);
        prune_fix_asks(&mut prefs, [("a", Some(&pr("UNKNOWN", "UNKNOWN")))]);
        prune_fix_asks(&mut prefs, [("a", Some(&pr("CONFLICTING", "DIRTY")))]);
        assert!(fix_asks(&prefs).contains_key("a"));

        prune_fix_asks(&mut prefs, [("a", Some(&pr("MERGEABLE", "CLEAN")))]);
        assert!(fix_asks(&prefs).is_empty());

        record_fix_ask(&mut prefs, "a", 908, "checksFailing", 5000);
        assert_eq!(fix_asks(&prefs)["a"].at, 5000);
    }
}
