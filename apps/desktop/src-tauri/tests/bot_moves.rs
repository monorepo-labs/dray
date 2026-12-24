//! A bot moved to another server, over the real session layer and scheduler with
//! a scripted `claude`. One home plays both servers, the old bot's entry put
//! aside while its copy arrives. Its own test binary, since it sets `DRAY_HOME`.
#![cfg(unix)]

use ade_lib::bots::transfer::{
    begin_bot_move, drop_bot_move, finish_bot_move, keep_bot_move, leave_bot_move, receive_bot_move, resume,
};
use ade_lib::events::MessageSender;
use ade_lib::routines;
use ade_lib::session::manager;
use ade_lib::sink::Sink;
use ade_lib::store;
use chrono::Local;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Ends each turn at once, bar one told to HOLD, which waits for the go file.
const CLAUDE: &str = r#"#!/bin/bash
case "$*" in *--input-format*) ;; *) echo "2.1.340 (Claude Code)"; exit ;; esac
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  case "$line" in *HOLD*) until [ -e "$GO" ]; do sleep 0.05; done ;; esac
  echo '{"type":"result","subtype":"success","is_error":false,"duration_ms":1,"duration_api_ms":1,"num_turns":1,"result":"Done","stop_reason":"end_turn","session_id":"x","total_cost_usd":0,"usage":{"input_tokens":1,"output_tokens":1},"modelUsage":{},"permission_denials":[],"terminal_reason":"completed"}'
done
"#;

struct Server {
    home: PathBuf,
    go: PathBuf,
    sink: Sink,
}

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn row(id: &str, cwd: &Path, over: Value) -> store::SessionIndexItem {
    let mut item = json!({
        "sessionId": id, "harness": "claude_code", "cwd": cwd, "projectPath": cwd, "title": id, "titleLocked": true,
        "model": "haiku", "permissionMode": "auto", "status": "idle", "archived": false, "pinned": false,
        "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z", "branch": null,
    });
    item.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    serde_json::from_value(item).unwrap()
}

impl Server {
    fn list(&self, file: &str) -> Vec<Value> {
        serde_json::from_slice(&std::fs::read(self.home.join(file)).unwrap()).unwrap()
    }

    fn save(&self, file: &str, list: &[Value]) {
        let tmp = self.home.join(file).with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string(list).unwrap()).unwrap();
        std::fs::rename(tmp, self.home.join(file)).unwrap();
    }

    fn bot(&self, name: &str) -> Option<Value> {
        self.list("bots.json").into_iter().find(|b| b["name"] == name)
    }

    /// A bot named `name`, its chat, and one routine next due at `next`.
    async fn add(&self, name: &str, next: chrono::Duration) {
        let path = self.home.join("bots").join(name);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("AGENTS.md"), "Ships the site.").unwrap();
        let mut bots = self.list("bots.json");
        bots.push(json!({ "id": name, "name": name, "path": path, "created": "2026-01-01T00:00:00Z" }));
        self.save("bots.json", &bots);
        let mut routines = self.list("routines.json");
        routines.push(json!({
            "id": format!("{name}-watch"), "botId": name, "name": "watch", "prompt": "HOLD", "schedule": { "everyMinutes": 60 },
            "created": "2026-01-01T00:00:00Z", "nextRun": (Local::now() + next).to_rfc3339(),
        }));
        self.save("routines.json", &routines);
        store::append_session_index_item(row(&format!("{name}-chat"), &path, json!({}))).await.unwrap();
    }

    async fn send(&self, to: &str, prompt: &str) -> Result<(), String> {
        let item = store::get_session_index_item(to).await.unwrap().unwrap();
        manager()
            .send_msg(
                to, prompt, &[], &[], item.harness, item.model, item.effort, item.permission_mode, false, &item.cwd, None,
                false, None, None, false, None, false, None, None, None, None, &self.sink,
            )
            .await
            .map(drop)
            .map_err(|e| e.to_string())
    }

    async fn idle(&self, session: &str) {
        for _ in 0..400 {
            if !manager().turn_in_flight(session).await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{session} never ended its turn");
    }

    /// Whether `words` reached `session`'s chat.
    fn heard(&self, session: &str, words: &str) -> bool {
        std::fs::read_to_string(self.home.join("sessions").join(format!("{session}.jsonl"))).unwrap_or_default().contains(words)
    }

    /// The pack uploaded and taken in, on a server without the old bot.
    async fn carry(&self, bot: &str, move_id: &str, pack: &str) {
        let up = self.home.join("attachments").join(id());
        std::fs::create_dir_all(&up).unwrap();
        std::fs::copy(pack, up.join("bot.tar.gz")).unwrap();
        let bots = self.list("bots.json");
        self.save("bots.json", &bots.iter().filter(|b| b["id"] != bot).cloned().collect::<Vec<_>>());
        let taken = receive_bot_move(move_id.into(), up.join("bot.tar.gz").to_string_lossy().into_owned()).await;
        self.save("bots.json", &bots);
        taken.unwrap();
        assert!(!up.exists(), "the upload was left behind");
    }

    async fn routine(&self, bot: &str) -> Option<Value> {
        self.list("routines.json").into_iter().find(|r| r["botId"] == bot)
    }
}

fn why<T>(result: Result<T, ade_lib::Fail>) -> String {
    result.err().map(|e| serde_json::to_value(e).unwrap().as_str().unwrap().to_string()).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_leaves_one_bot_and_loses_nothing() {
    let root = std::env::temp_dir().join(format!("dray-bot-moves-{}", std::process::id()));
    let (bin, home) = (root.join("bin"), root.join("home"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(bin.join("claude"), CLAUDE).unwrap();
    std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", &home);
    std::env::set_var("GO", root.join("go"));
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));
    let home = std::fs::canonicalize(home).unwrap();
    let s = Server { home, go: root.join("go"), sink: Sink::new(|_, _| {}) };
    std::fs::create_dir_all(s.home.join("bots")).unwrap();
    std::fs::write(s.home.join("bots/.dray-bot-made"), "").unwrap();
    s.save("bots.json", &[]);
    s.save("routines.json", &[]);
    let day = chrono::Duration::days(1);
    for name in ["ops", "dev", "late"] {
        s.add(name, day).await;
    }
    let scheduler = tokio::spawn(routines::run(s.sink.clone()));

    // Refused while its chat has a turn, its routine a run, or a message waits.
    s.send("ops-chat", "HOLD").await.unwrap();
    s.send("ops-chat", "and then this").await.unwrap();
    assert_eq!(why(begin_bot_move("ops".into(), id()).await), "ops is mid-reply. Move it once it's done.");
    std::fs::write(&s.go, "").unwrap();
    s.idle("ops-chat").await;
    for _ in 0..100 {
        if s.heard("ops-chat", "and then this") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    s.idle("ops-chat").await;
    std::fs::remove_file(&s.go).unwrap();
    routines::run_now("ops-watch", None).await.unwrap();
    let why_not = why(begin_bot_move("ops".into(), id()).await);
    assert_eq!(why_not, "ops is running a routine. Move it once it's done.");
    std::fs::write(&s.go, "").unwrap();
    for _ in 0..400 {
        if s.routine("ops").await.unwrap()["lastResult"]["outcome"] == "replied" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // The run's report wakes the bot, which is a turn like any other.
    tokio::time::sleep(Duration::from_millis(300)).await;
    s.idle("ops-chat").await;

    // Moving, it takes no message and starts no run. A report waits for it.
    let first = id();
    begin_bot_move("ops".into(), first.clone()).await.unwrap();
    assert_eq!(why(begin_bot_move("ops".into(), id()).await), "ops is already moving.");
    let refused = s.send("ops-chat", "lost words").await.unwrap_err();
    assert_eq!(refused, "ops is moving to another machine, so the message wasn't sent.");
    let before = s.routine("ops").await.unwrap();
    routines::run_now("ops-watch", None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.routine("ops").await.unwrap(), before, "a routine ran on a bot being moved");
    let from = MessageSender { session_id: "a-task".into(), title: "a task".into(), ..Default::default() };
    let report = tokio::spawn(ade_lib::orchestration::deliver_report("ops-chat".into(), "all merged".into(), from, s.sink.clone()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!s.heard("ops-chat", "all merged"), "a report landed on a packed bot");

    // Undone, it answers again, hears the report and does its run, and the move
    // can't take it any more.
    assert!(drop_bot_move(first.clone(), s.sink.clone()).await.unwrap().is_none());
    tokio::time::timeout(Duration::from_secs(10), report).await.expect("the report never went").unwrap().unwrap();
    assert!(s.heard("ops-chat", "all merged"));
    assert_eq!(why(leave_bot_move(first.clone(), s.sink.clone()).await), "The move was cut off. Move it again.");
    assert!(!keep_bot_move(first).await.unwrap());
    assert!(s.bot("ops").is_some());

    // Something the pack doesn't hold: the bot stays rather than losing it.
    let second = id();
    begin_bot_move("dev".into(), second.clone()).await.unwrap();
    std::fs::write(s.home.join("bots/dev/USER.md"), "Sam").unwrap();
    assert_eq!(why(leave_bot_move(second.clone(), s.sink.clone()).await), "dev changed while it was moving. Move it again.");
    s.send("dev-chat", "still there?").await.unwrap();
    s.idle("dev-chat").await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    // Moved: the copy is listed only once the old one is gone, whatever is
    // asked for twice.
    // The rest of a turn the usage limit cut off comes due on the way: it is
    // the copy's to do, and keeps nothing here.
    let third = id();
    let soon = (Local::now() + chrono::Duration::milliseconds(200)).to_rfc3339();
    store::set_continue_at("dev-chat", &soon).await.unwrap();
    ade_lib::auto_continue::rearm(&s.sink).await;
    let pack = begin_bot_move("dev".into(), third.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(keep_bot_move(third.clone()).await.unwrap());
    s.carry("dev", &third, &pack.path).await;
    assert_eq!(s.list("bots.json").iter().filter(|b| b["name"] == "dev").count(), 1, "two of one bot");
    assert!(!leave_bot_move(third.clone(), s.sink.clone()).await.unwrap().kept);
    assert!(s.bot("dev").is_none() && s.routine("dev").await.is_none(), "the old bot still runs");
    assert!(!Path::new(&pack.path).exists(), "the pack was left behind");
    assert!(!leave_bot_move(third.clone(), s.sink.clone()).await.unwrap().kept);
    // The app asks what became of it, having heard no answer.
    assert!(drop_bot_move(third.clone(), s.sink.clone()).await.unwrap().is_some());
    // Finished, and cut off just before it could say so.
    let (dir, kept) = (s.home.join("moves").join(&third), root.join("cut-off"));
    assert!(std::process::Command::new("cp").arg("-R").args([&dir, &kept]).status().unwrap().success());
    let made = finish_bot_move(third.clone(), s.sink.clone()).await.unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::rename(&kept, &dir).unwrap();
    for _ in 0..2 {
        assert_eq!(finish_bot_move(third.clone(), s.sink.clone()).await.unwrap().id, made.id);
    }
    let listed = s.list("bots.json");
    let names: Vec<_> = listed.iter().filter(|b| b["id"] == made.id.as_str()).map(|b| &b["name"]).collect();
    assert_eq!(names, ["dev"], "a finish cut off and run again doubled the bot");
    assert_eq!(s.list("routines.json").iter().filter(|r| r["botId"] == made.id.as_str()).count(), 1);
    let chats: Vec<_> = store::read_index().await.unwrap().into_iter().filter(|i| i.cwd == made.path).collect();
    assert_eq!(chats.len(), 1);
    assert!(s.heard(&chats[0].session_id, "still there?"), "the chat did not come along");
    assert_eq!(std::fs::read_to_string(Path::new(&made.path).join("USER.md")).unwrap(), "Sam");
    s.send(&chats[0].session_id, "hello again").await.unwrap();

    // Kept for a task it started, its routines paused; a run that came due on
    // the way is due on the new server, never lost.
    let late = s.home.join("bots/late");
    store::append_session_index_item(row("late-task", &root, json!({ "parentSessionId": "late-chat" }))).await.unwrap();
    let mut routines = s.list("routines.json");
    let due = (Local::now() + chrono::Duration::milliseconds(700)).to_rfc3339();
    routines.iter_mut().find(|r| r["botId"] == "late").unwrap()["nextRun"] = json!(due);
    s.save("routines.json", &routines);
    let fourth = id();
    let pack = begin_bot_move("late".into(), fourth.clone()).await.unwrap();
    s.carry("late", &fourth, &pack.path).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    // The scheduler stops here, so what lands is read before it runs.
    scheduler.abort();
    let left = leave_bot_move(fourth.clone(), s.sink.clone()).await.unwrap();
    assert!(left.kept && left.tasks == 1);
    assert_eq!(s.bot("late Local").unwrap()["path"], json!(late));
    assert_eq!(s.routine("late").await.unwrap()["paused"], true);
    let made = finish_bot_move(fourth, s.sink.clone()).await.unwrap();
    let there = s.routine(&made.id).await.unwrap();
    assert_eq!((there["nextRun"].as_str(), there["paused"].as_bool()), (Some(due.as_str()), Some(false)));

    // A restart just after a bot was given up: it is gone before anything runs.
    s.add("cut", day).await;
    let fifth = id();
    std::fs::create_dir_all(s.home.join("moves").join(&fifth)).unwrap();
    let note = json!({ "bot": "cut", "local": null, "tasks": 0, "done": false });
    std::fs::write(s.home.join("moves").join(&fifth).join("left.json"), note.to_string()).unwrap();
    resume(&s.sink).await.unwrap();
    assert!(s.bot("cut").is_none() && s.routine("cut").await.is_none(), "a bot given up came back");
    assert!(drop_bot_move(fifth, s.sink.clone()).await.unwrap().is_some());

    // An id is only ever a folder's name.
    assert!(!why(drop_bot_move("../bots".into(), s.sink.clone()).await).is_empty());

    manager().stop_all().await;
    let _ = std::fs::remove_dir_all(&root);
}
