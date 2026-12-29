//! `./snap bot-waiting`. The tasks are React's own demo page's
//! (`stalledTasks.tsx`), by the same ids, so the two draw the same faces.

use part_bot_waiting::{BotWaiting, press};
use rune::El;
use serde_json::{Value, json};
use ui_base::store::fixture::session_json;
use ui_base::store::time::rfc3339;
use ui_base::{App, Page, Place, fixture, snapshot};

const TASKS: &str = include_str!("../fixtures/tasks.json");
const BOT: &str = "bot-chat";
const TASK: &str = "working-task";

/// The chat's column, as the demo gives it.
const COLUMN: f32 = 766.0;

const SQLITE: &str = "The SQLite task wants your go-ahead on its migration plan: three steps, JSON kept as a backup for one release. Say the word and it starts.";

fn id(short: &str) -> String {
    format!("01a1d000-0000-7000-8000-00000000000{short}")
}

fn merged(mut into: Value, more: &Value) -> Value {
    if let (Some(into), Some(more)) = (into.as_object_mut(), more.as_object()) {
        into.extend(more.clone());
    }
    into
}

fn tasks() -> Vec<Value> {
    serde_json::from_str(TASKS).expect("the fixture")
}

fn picked(shorts: &[&str]) -> Vec<Value> {
    let of = |s: &&str| tasks().into_iter().find(|t| t["id"] == **s).expect("a task");
    shorts.iter().map(of).collect()
}

/// `tasks` as the lists' own rows under `parent`, and their pull requests.
fn rows(tasks: &[Value], parent: &str) -> (Vec<Value>, Vec<Value>) {
    let (mut rows, mut marks) = (Vec::new(), Vec::new());
    for (n, t) in tasks.iter().enumerate() {
        let at = rfc3339(fixture::NOW - t["minutes"].as_i64().unwrap_or(0) * 60_000);
        let branch = format!("task-{n}");
        let mut own = json!({
            "parentSessionId": parent, "created": at, "cwd": fixture::DRAY, "projectPath": fixture::DRAY,
            "branch": branch, "worktreeName": null, "hidden": true,
            "status": t["status"].as_str().unwrap_or("idle"),
        });
        if t["need"].is_string() {
            own["need"] = json!({ "text": t["need"], "at": rfc3339(fixture::NOW) });
        }
        let id = id(t["id"].as_str().unwrap_or_default());
        rows.push(session_json(&id, t["title"].as_str().unwrap_or_default(), &at, own));
        if t["pr"].is_object() {
            let number = &t["pr"]["number"];
            let mark = json!({
                "number": number, "url": format!("https://github.com/acme/site/pull/{number}"),
                "headRefName": branch, "isDraft": false, "state": "OPEN", "checksState": "CLEAR",
                "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "reviewDecision": null,
            });
            marks.push(merged(mark, &t["pr"]));
        }
    }
    (rows, marks)
}

/// The bot's chat open over `tasks`, whose server is too old to judge them
/// itself, with `more` answered beside.
fn seed(app: &mut App, tasks: &[Value], more: &[(&str, Value)]) {
    app.use_parts(&[&BotWaiting, &ui_prs::PrData]);
    fixture::world(app);
    let (mut all, marks) = rows(tasks, BOT);
    all.push(session_json(
        BOT,
        "Developer",
        "2026-01-01T11:52:00Z",
        json!({ "cwd": "/home/ada/.dray/bots/developer" }),
    ));
    app.store.land_sessions(json!(all));
    let mut answers = vec![("pr_marks", json!(marks))];
    answers.extend(more.iter().cloned());
    app.answers(&answers);
    (app.nav.page, app.nav.session) = (Page::Task, Some(BOT.into()));
}

fn foot(app: &App) -> El {
    rune::col()
        .w_full()
        .px(24.0)
        .py(24.0)
        .children(app.draw(Place::Waiting(BOT)))
}

fn stage(app: &mut App, height: f32) {
    app.stage((COLUMN, height), foot);
}

/// Everything the demo's card has once the bot wrote its needs.
fn card(app: &mut App) {
    seed(app, &tasks(), &[]);
    stage(app, 340.0);
}

fn questions(app: &mut App) {
    seed(app, &picked(&["3", "2"]), &[]);
    let ask = |id: &str, text: &str, context: &str, at: &str| {
        json!({
            "id": id, "sessionId": BOT, "text": text, "context": context, "source": "filed",
            "eventId": "e1", "askedAt": at,
        })
    };
    let asked = json!([
        ask("q1", "Ship the new pricing page on Monday?", "", "2026-01-01T09:30:00Z"),
        ask(
            "q2",
            "Should the import keep every session's old title, or give each a new one from its first prompt, which reads better in the sidebar but loses whatever the reader typed there by hand over the last year of using it?",
            "The import is written.\n\nOne thing is yours: **titles**. Codex keeps the first prompt, Claude Code a summary, and `sessions.json` holds the ones typed by hand.\n\n- Keep them: nothing is lost.\n- New ones: the sidebar reads better.",
            "2026-01-01T11:20:00Z",
        ),
    ]);
    app.store
        .event("questions_changed", &json!({ "sessionId": BOT, "questions": asked }));
    stage(app, 340.0);
}

fn question_open(app: &mut App) {
    questions(app);
    press(app, "q2");
    stage(app, 520.0);
}

fn reply(app: &mut App) {
    let said = [("bot_task_reply", json!(SQLITE))];
    seed(app, &tasks(), &said);
    press(app, &id("2"));
    stage(app, 420.0);
}

/// A machine asleep, which only the read's timeout gets past.
fn reading(app: &mut App) {
    seed(app, &tasks(), &[]);
    // Reads the pull requests, before nothing answers any more.
    press(app, "none");
    app.answer_with(&["bot_task_reply"], |_, _| snapshot::WAITING);
    press(app, &id("2"));
    stage(app, 420.0);
}

/// Pull requests GitHub is working out again after a merge.
fn checking(app: &mut App) {
    let mut of = picked(&["3", "a"]);
    seed(app, &of, &[]);
    press(app, "none");
    for t in &mut of {
        t["pr"]["mergeable"] = json!("UNKNOWN");
    }
    app.answers(&[("pr_marks", json!(rows(&of, BOT).1))]);
    ui_prs::refresh(app);
    stage(app, 180.0);
}

/// What the bot's server says of tasks on machines this app cannot reach.
fn far() -> Value {
    let (rows, marks) = rows(&picked(&["2", "3", "1"]), BOT);
    let row = |n: usize, machine: &str, offline: bool, ready: bool| {
        json!({
            "key": format!("far-{n}"), "kind": if ready { "ready" } else { "waiting" }, "checking": false,
            "since": n, "need": (!ready).then_some("Approve the plan as written"),
            "pr": ready.then(|| marks[0].clone()), "item": rows[n], "machine": machine, "offline": offline,
        })
    };
    json!([{
        "botId": "bot", "chatId": BOT, "tasks": 3, "fixes": [], "judged": [],
        "rows": [row(0, "Studio", true, false), row(1, "Studio", true, true), row(2, "Build box", false, false)],
    }])
}

fn offline(app: &mut App) {
    seed(app, &[], &[("bot_stalls", far())]);
    stage(app, 240.0);
}

/// One there has nothing to open, so its row stays and says there is no reply.
fn no_reply(app: &mut App) {
    seed(app, &[], &[("bot_stalls", far()), ("bot_task_reply", Value::Null)]);
    press(app, &id("2"));
    stage(app, 280.0);
}

fn many(app: &mut App) {
    let mut all = tasks();
    all.truncate(1);
    let titles = [
        "Work out why the sidebar jumps when a pull request merges while the list is scrolled and a hover card is up",
        "Ask",
        "Move the settings page to the new wire",
        "Port the composer",
        "Drop the old importer",
        "Write the changelog",
    ];
    for (n, title) in titles.iter().enumerate() {
        let need = "Say whether the old behaviour stays for a release, and whether anyone still on it is told in the app or in the changelog alone";
        all.push(json!({ "id": n + 2, "title": title, "minutes": 10 + n, "need": need }));
        all[n + 1]["id"] = json!((n + 2).to_string());
    }
    all[1]["pr"] = json!({ "number": 12908 });
    seed(app, &all, &[]);
    stage(app, 380.0);
}

/// One row needs no count.
fn one(app: &mut App) {
    seed(app, &picked(&["3"]), &[]);
    stage(app, 130.0);
}

fn subtasks_of(app: &mut App, tasks: &[Value]) {
    seed(app, &[], &[]);
    let (mut all, _) = rows(tasks, TASK);
    all.push(session_json(
        TASK,
        "Port the settings page",
        "2026-01-01T11:59:00Z",
        json!({}),
    ));
    app.store.land_sessions(json!(all));
    app.nav.session = Some(TASK.into());
}

fn over_composer(app: &App) -> El {
    rune::col()
        .w_full()
        .h_full()
        .justify_end()
        .children(app.draw(Place::AboveComposer(Some(TASK))))
}

fn subtasks(app: &mut App) {
    subtasks_of(app, &picked(&["8", "1", "2", "3", "9", "0"]));
    app.stage((820.0, 300.0), over_composer);
}

fn subtask(app: &mut App) {
    subtasks_of(app, &picked(&["8"]));
    app.stage((820.0, 110.0), over_composer);
}

fn main() {
    snapshot::run(&[
        ("card", card),
        ("questions", questions),
        ("question-open", question_open),
        ("reply", reply),
        ("reading", reading),
        ("checking", checking),
        ("offline", offline),
        ("no-reply", no_reply),
        ("many", many),
        ("one", one),
        ("subtasks", subtasks),
        ("subtask", subtask),
    ]);
}
