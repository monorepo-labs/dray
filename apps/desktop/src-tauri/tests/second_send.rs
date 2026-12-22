//! A send landing while a new session's first child is still starting. Its own
//! test binary, since it moves `DRAY_HOME` and `PATH` for the whole process.
#![cfg(unix)]

use ade_lib::events::ApprovalPolicy;
use ade_lib::harness::Harness;
use ade_lib::models::{Effort, ModelId};
use ade_lib::sink::Sink;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

const ID: &str = "0193d1a0-0000-7000-8000-000000000819";

/// Slow to answer the flag probe that precedes a spawn, which holds the first
/// send between its row and its child, then one line logged per child.
const CLAUDE: &str = r#"#!/bin/sh
case "$*" in
  *"--input-format"*) echo "$*" | tr '\n' ' ' >> "$SPAWNS"; echo >> "$SPAWNS"; exec cat > /dev/null ;;
  *) sleep 2; echo "2.1.340 (Claude Code)" ;;
esac
"#;

async fn send(prompt: &str, cwd: &str, new: bool) {
    let sink = Sink::new(|_, _| {});
    ade_lib::session::manager()
        .send_msg(
            ID, prompt, &[], &[], Harness::ClaudeCode, ModelId::new("haiku"), None::<Effort>,
            ApprovalPolicy::default(), false, cwd, None, false, None, None, new, None, false,
            Some("title"), None, None, None, &sink,
        )
        .await
        .unwrap_or_else(|e| panic!("{prompt}: {e:#}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_during_the_first_spawn_starts_no_second_child() {
    let root = std::env::temp_dir().join(format!("dray-second-send-{}", std::process::id()));
    let (bin, project, spawns) = (root.join("bin"), root.join("project"), root.join("spawns"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    let claude = bin.join("claude");
    std::fs::write(&claude, CLAUDE).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", root.join("home"));
    std::env::set_var("SPAWNS", &spawns);
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));

    let cwd = project.to_string_lossy().into_owned();
    let first = tokio::spawn({
        let cwd = cwd.clone();
        async move { send("first", &cwd, true).await }
    });
    // The row is what lets another client send to it.
    for _ in 0..500 {
        if matches!(ade_lib::store::get_session_index_item(ID).await, Ok(Some(_))) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!spawns.exists(), "the first child was already up, so nothing raced");
    send("second", &cwd, false).await;
    first.await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;

    // What a failed draft start calls once it lets the slot go, which is when a
    // send that waited on it starts a child of its own.
    let undone = ade_lib::session::manager().undo_start(ID).await;
    let row = ade_lib::store::get_session_index_item(ID).await.unwrap();

    let started = std::fs::read_to_string(&spawns).unwrap();
    ade_lib::session::manager().stop_all().await;
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(started.lines().count(), 1, "one session, one child:\n{started}");
    assert!(!undone && row.is_some(), "took the row from under a running child");
}
