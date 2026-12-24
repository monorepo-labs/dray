//! Work a person did that a stop, a full disk or a delete used to take with
//! it. Its own test binary, since it moves `DRAY_HOME` and `PATH`.
#![cfg(unix)]

use ade_lib::events::ApprovalPolicy;
use ade_lib::harness::Harness;
use ade_lib::models::{Effort, ModelId};
use ade_lib::session::manager;
use ade_lib::sink::Sink;
use ade_lib::store;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Opens a turn per prompt and closes it, once `$GO` exists where the prompt
/// says to hold.
const CLAUDE: &str = r#"#!/bin/bash
case "$*" in *"--input-format"*) ;; *) echo "2.1.340 (Claude Code)"; exit ;; esac
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo '{"type":"system","subtype":"init","cwd":"/","session_id":"s","tools":[],"mcp_servers":[],"model":"haiku","permissionMode":"default","slash_commands":[],"apiKeySource":"none"}'
  case "$line" in *hold*) until [ -e "$GO" ]; do sleep 0.02; done ;; esac
  echo '{"type":"result","subtype":"success","is_error":false,"duration_ms":1,"duration_api_ms":1,"num_turns":1,"result":"ok","session_id":"s","total_cost_usd":0,"usage":{"input_tokens":1,"output_tokens":1},"modelUsage":{}}'
done
"#;

/// The one home every test here shares.
fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("dray-lost-work-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let claude = root.join("bin/claude");
        std::fs::write(&claude, CLAUDE).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("DRAY_HOME", root.join("home"));
        std::env::set_var("DRAY_VAULT_KEEPER", "passphrase");
        std::env::set_var("GO", root.join("go"));
        std::env::set_var("PATH", format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap()));
        root
    })
}

fn silent() -> Sink {
    Sink::new(|_, _| {})
}

fn git(at: &Path, args: &[&str]) {
    let done = std::process::Command::new("git").arg("-C").arg(at).args(args).output().unwrap();
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
}

fn repo(name: &str) -> PathBuf {
    let dir = root().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "."]);
    git(&dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "init"]);
    dir
}

/// A row with a worktree of its own, on disk and in the index.
async fn tree(repo: &Path, id: &str, name: &str, parent: Option<&str>) -> PathBuf {
    let path = repo.join(".claude/worktrees").join(name);
    git(repo, &["worktree", "add", "-qb", &format!("worktree-{name}"), path.to_str().unwrap()]);
    let row = json!({
        "sessionId": id, "harness": "claude_code", "cwd": path, "projectPath": repo, "worktreeName": name,
        "title": id, "status": "idle", "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z",
        "archived": false, "pinned": false, "hidden": parent.is_some(), "parentSessionId": parent,
    });
    store::append_session_index_item(serde_json::from_value(row).unwrap()).await.unwrap();
    path
}

async fn send(id: &str, prompt: &str, attached: &[String], cwd: &Path, new: bool) -> anyhow::Result<bool> {
    let sent = manager()
        .send_msg(
            id, prompt, attached, &[], Harness::ClaudeCode, ModelId::new("haiku"), None::<Effort>,
            ApprovalPolicy::default(), false, cwd.to_str().unwrap(), None, false, None, None, new, None, false,
            Some("the other task"), None, None, None, &silent(),
        )
        .await?;
    Ok(sent.queued.is_some())
}

fn log(id: &str) -> Vec<Value> {
    let log = std::fs::read_to_string(root().join("home/sessions").join(format!("{id}.jsonl"))).unwrap_or_default();
    log.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()["payload"].clone()).collect()
}

fn said(id: &str, text: &str) -> usize {
    log(id).iter().filter(|e| e["type"] == "user_message" && e["text"] == text).count()
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..200 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never {what}");
}

/// Waits until `turns` have ended and the session reads as idle again.
async fn rested(id: &str, turns: usize) {
    until("rested", || {
        let index = std::fs::read_to_string(root().join("home/sessions/index.json")).unwrap_or_default();
        let index: Vec<Value> = serde_json::from_str(&index).unwrap_or_default();
        log(id).iter().filter(|e| e["type"] == "turn_completed").count() == turns
            && index.iter().any(|i| i["sessionId"] == id && i["status"] != "in_progress")
    })
    .await;
}

/// One test, since every part shares the one session manager, index and home.
#[tokio::test(flavor = "multi_thread")]
async fn work_outlives_a_stop_a_full_disk_and_a_delete() {
    root();
    a_hidden_childs_tree_is_counted().await;
    a_merge_keeps_a_tree_with_unsaved_work().await;
    a_tree_another_task_is_working_in_stays().await;
    a_queued_prompt_outlives_the_server().await;
    a_draft_stays_on_disk_until_its_task_starts().await;
    a_reply_a_full_disk_refused_is_written_later().await;
    a_vault_that_cannot_be_read_is_locked().await;
    let _ = std::fs::remove_dir_all(root());
}

/// Its tree goes with the parent's, so the dialog has to say what is in it.
async fn a_hidden_childs_tree_is_counted() {
    let repo = repo("children");
    tree(&repo, "parent", "parent", None).await;
    let child = tree(&repo, "child", "child", Some("parent")).await;
    std::fs::write(child.join("new.txt"), "x").unwrap();

    let parent = store::get_session_index_item("parent").await.unwrap().unwrap();
    let cost = ade_lib::session::worktree_cost(&parent).await.unwrap();
    assert!(cost.exists);
    assert_eq!(cost.changed_files, 1, "the child's file goes unsaid");
}

/// Merging from a phone settles the task with nobody to ask, so only a tree
/// holding nothing goes with it.
async fn a_merge_keeps_a_tree_with_unsaved_work() {
    let repo = repo("merged");
    std::fs::write(repo.join(".gitignore"), ".env\nnode_modules/\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "ignore"]);
    let spare = tree(&repo, "spare", "spare", None).await;
    std::fs::create_dir(spare.join("node_modules")).unwrap();
    std::fs::write(spare.join("node_modules/a.js"), "x").unwrap();
    let held = tree(&repo, "held", "held", None).await;
    std::fs::write(held.join(".env"), "KEY=1").unwrap();
    let lost = tree(&repo, "lost", "lost", None).await;
    std::fs::write(repo.join(".git/worktrees/lost/index"), "damaged").unwrap();
    for name in ["spare", "held", "lost"] {
        ade_lib::orchestration::settle_merged(name, &format!("worktree-{name}"), &silent()).await.unwrap();
        assert!(store::get_session_index_item(name).await.unwrap().unwrap().archived, "{name} was not settled");
    }
    assert!(!spare.exists(), "nothing unsaved was in it");
    assert!(held.join(".env").exists(), "the merge took its .env");
    assert!(lost.exists(), "deleted unread");
}

async fn a_tree_another_task_is_working_in_stays() {
    let repo = repo("shared");
    let path = tree(&repo, "owner", "owner", None).await;
    std::fs::write(path.join("new.txt"), "x").unwrap();
    send("guest", "hold", &[], &path, true).await.unwrap();

    let refused = manager().remove_worktree("owner").await.expect_err("deleted under a running turn");
    assert!(refused.to_string().contains("in use by another session (the other task)"), "{refused}");
    assert!(path.join("new.txt").exists());

    // Nor is its own session's turn, taken back up since the offer was drawn.
    send("owner", "hold", &[], &path, false).await.unwrap();
    manager().remove_worktree("owner").await.expect_err("deleted under its own turn");
    assert!(path.join("new.txt").exists());

    std::fs::write(root().join("go"), "").unwrap();
    for id in ["guest", "owner"] {
        until("ended", || log(id).iter().any(|e| e["type"] == "turn_completed")).await;
    }
    // The turn's last line lands just before the session reads as idle.
    for _ in 0..100 {
        if manager().remove_worktree("owner").await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!path.exists());
    std::fs::remove_file(root().join("go")).unwrap();
}

async fn a_queued_prompt_outlives_the_server() {
    let repo = repo("queue");
    send("q", "hold", &[], &repo, true).await.unwrap();
    assert!(send("q", "first thought", &[], &repo, false).await.unwrap(), "not queued");
    assert!(send("q", "second thought", &[], &repo, false).await.unwrap(), "not queued");
    manager().stop_all().await;
    assert_eq!(said("q", "first thought"), 0);

    // What the next server does before it listens, and once only.
    for _ in 0..2 {
        ade_lib::session::strand_saved_queues(&silent()).await;
        assert_eq!((said("q", "first thought"), said("q", "second thought")), (1, 1), "{:?}", log("q"));
    }
    assert_eq!(log("q").iter().filter(|e| e["type"] == "error").count(), 2, "nothing says they were not sent");

    // Delivered ones are not said twice, and a picture gone bad takes no text with it.
    let picture = root().join("p.png");
    std::fs::write(&picture, "x").unwrap();
    send("q", "hold on", &[], &repo, false).await.unwrap();
    send("q", "with a picture", &[picture.to_string_lossy().into_owned()], &repo, false).await.unwrap();
    std::fs::remove_file(&picture).unwrap();
    std::fs::create_dir(&picture).unwrap();
    std::fs::write(root().join("go"), "").unwrap();
    until("logged the text", || said("q", "with a picture") == 1).await;
    until("cleared the file", || !root().join("home/queued/q.json").exists()).await;
    ade_lib::session::strand_saved_queues(&silent()).await;
    assert_eq!(said("q", "with a picture"), 1);

    // A stop halfway through a batch: one line answers for one prompt, and only
    // for the words it holds.
    rested("q", 2).await;
    std::fs::remove_file(root().join("go")).unwrap();
    send("q", "hold again", &[], &repo, false).await.unwrap();
    for text in ["go on", "go on", "go"] {
        assert!(send("q", text, &[], &repo, false).await.unwrap(), "not queued");
    }
    let file = root().join("home/queued/q.json");
    let batch = std::fs::read(&file).unwrap();
    std::fs::write(root().join("go"), "").unwrap();
    until("sent them", || said("q", "go") == 1 && !file.exists()).await;
    manager().stop_all().await;
    let path = root().join("home/sessions/q.jsonl");
    let full = std::fs::read_to_string(&path).unwrap();
    let cut = full.match_indices("\"go on\"").next().unwrap().0;
    let end = cut + full[cut..].find('\n').unwrap() + 1;
    std::fs::write(&path, &full[..end]).unwrap();
    std::fs::write(&file, batch).unwrap();
    ade_lib::session::strand_saved_queues(&silent()).await;
    assert_eq!((said("q", "go on"), said("q", "go")), (2, 1), "{:?}", log("q"));

    // With no room to save it a prompt is refused, so the composer keeps it, and
    // one already held is in the transcript once there is room again.
    std::fs::remove_file(root().join("go")).unwrap();
    send("q", "hold once more", &[], &repo, false).await.unwrap();
    send("q", "held in time", &[], &repo, false).await.unwrap();
    let (queued, aside) = (root().join("home/queued"), root().join("aside"));
    std::fs::rename(&queued, &aside).unwrap();
    std::fs::write(&queued, "").unwrap();
    send("q", "too late", &[], &repo, false).await.expect_err("taken with nowhere to keep it");
    std::fs::remove_file(&queued).unwrap();
    std::fs::rename(&aside, &queued).unwrap();
    std::fs::rename(&path, &aside).unwrap();
    std::fs::create_dir(&path).unwrap();
    std::fs::write(root().join("go"), "").unwrap();
    for _ in 0..20 {
        assert!(file.exists(), "a stop here loses it");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&aside, &path).unwrap();
    until("wrote it down", || said("q", "held in time") == 1).await;
    assert_eq!(said("q", "too late"), 0);
    ade_lib::session::strand_saved_queues(&silent()).await;
    assert_eq!(said("q", "held in time"), 1);
    assert!(!file.exists());
}

async fn a_draft_stays_on_disk_until_its_task_starts() {
    use ade_lib::drafts;
    let on_disk = || std::fs::read_to_string(root().join("home/drafts.json")).unwrap();
    let listed = || async { drafts::list_drafts().await.unwrap_or_else(|_| panic!("unreadable")).len() };
    for id in ["a", "b"] {
        assert!(drafts::save_draft(json!({ "id": id, "prompt": format!("plan {id}") })).await.is_ok());
    }

    let held = drafts::take("a").await.unwrap().unwrap();
    assert!(on_disk().contains("plan a"), "a stop here loses it");
    assert_eq!(listed().await, 1, "still offered while it starts");
    assert!(drafts::take("a").await.unwrap().is_none(), "started twice");
    assert!(drafts::save_draft(json!({ "id": "b", "prompt": "plan b, edited" })).await.is_ok());
    assert!(on_disk().contains("plan a"), "another draft's save dropped it");

    drafts::restore(held).await.unwrap();
    assert_eq!(listed().await, 2);
    drafts::take("a").await.unwrap().unwrap();
    drafts::started("a").await.unwrap();
    assert!(!on_disk().contains("plan a") && on_disk().contains("plan b, edited"));

    // `dray draft rm`: only hidden, it came back at the next start.
    let draft = json!({ "id": "c", "prompt": "plan c", "projectPath": "/", "harness": "claude_code", "model": "haiku",
        "effort": null, "permissionMode": "auto", "fast": false, "useWorktree": true, "created": "" });
    assert!(drafts::save_draft(draft).await.is_ok());
    let rm = dray_proto::Request::RemoveDraft(dray_proto::DraftId { id: "c".into() });
    let answer = ade_lib::orchestration::answer_assistant(rm, &silent()).await;
    assert!(matches!(answer, dray_proto::Response::Draft { .. }), "{answer:?}");
    assert!(!on_disk().contains("plan c"), "a removed draft is still in the file");
}

/// A folder where the log goes stands in for the disk refusing the write.
async fn a_reply_a_full_disk_refused_is_written_later() {
    let event = |seq: u64, text: &str| {
        let event = json!({
            "id": format!("e{seq}"), "sessionId": "full", "harness": "claude_code", "seq": seq,
            "ts": "2026-01-01T00:00:00Z", "turnId": null, "subagent": null,
            "payload": { "type": "assistant_text", "block": null, "text": text },
        });
        serde_json::from_value(event).unwrap()
    };
    let path = root().join("home/sessions/full.jsonl");
    std::fs::create_dir_all(&path).unwrap();
    store::append_or_hold("full", event(0, "one")).await.expect_err("there was no room");
    store::append_or_hold("full", event(1, "two")).await.expect_err("there was no room");
    std::fs::remove_dir(&path).unwrap();
    store::append_or_hold("full", event(2, "three")).await.unwrap();
    let texts: Vec<_> = log("full").iter().map(|e| e["text"].as_str().unwrap().to_string()).collect();
    assert_eq!(texts, ["one", "two", "three"]);
}

/// Read as having no passphrase, the next one set would write a fresh key over
/// the one everything saved is sealed under.
async fn a_vault_that_cannot_be_read_is_locked() {
    use ade_lib::vault::{self, VaultState};
    assert_eq!(vault::start().await.state, VaultState::NoPassphrase);
    vault::unlock("a long passphrase").await.unwrap();
    let file = root().join("home/secrets/vault.json");
    let sealed = std::fs::read(&file).unwrap();
    vault::lock().await.unwrap();

    std::fs::rename(&file, file.with_extension("aside")).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert_eq!(vault::start().await.state, VaultState::Locked);
    vault::unlock("a new passphrase").await.expect_err("set over the old one");

    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(file.with_extension("aside"), &file).unwrap();
    vault::unlock("a long passphrase").await.expect("the file is back");
    assert_eq!(std::fs::read(&file).unwrap(), sealed);
}
