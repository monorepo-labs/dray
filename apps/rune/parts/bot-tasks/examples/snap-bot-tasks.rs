//! `./snap bot-tasks`. The tasks are React's own demo page's (`tasksPanel.tsx`),
//! by the same ids, so the two draw the same faces.

use part_bot_tasks::BotTasks;
use serde_json::{Map, Value, json};
use ui_base::kit::At;
use ui_base::servers::fixture::server;
use ui_base::store::fixture::{event_json, session_json};
use ui_base::{App, PanelTab, Part, Place, fixture, snapshot, stand_in};

const TASKS: &str = include_str!("../fixtures/tasks.json");
const BOT: &str = "bot-chat";

/// The side panel at the width the demo gives it.
const PANEL: (f32, f32) = (420.0, 760.0);

/// In place of the cards part, which this one may not name.
struct Card;

impl Part for Card {
    fn id(&self) -> &'static str {
        "card"
    }

    fn draw(&self, place: Place, app: &App) -> Option<rune::El> {
        matches!(place, Place::AskBeside(_)).then(|| stand_in(app.look(), "A card waiting for an answer"))
    }
}

fn id(short: &str) -> String {
    format!("01a1d000-0000-7000-8000-00000000000{short}")
}

fn merged(mut into: Value, more: &Value) -> Value {
    if let (Some(into), Some(more)) = (into.as_object_mut(), more.as_object()) {
        into.extend(more.clone());
    }
    into
}

fn task(id: &str, title: &str, n: usize, more: &Value) -> Value {
    let at = format!("2026-01-01T{:02}:{:02}:00Z", 11 - n / 60, 59 - n % 60);
    let own = json!({
        "parentSessionId": BOT, "created": at, "cwd": fixture::DRAY, "projectPath": fixture::DRAY,
        "worktreeName": format!("task-{n}"), "hidden": true,
    });
    session_json(id, title, &at, merged(own, more))
}

/// The bot's chat with `tasks` under it, and what else the server said of them.
fn seed(app: &mut App, tasks: &[Value]) {
    app.use_parts(&[&BotTasks, &Card, &ui_prs::PrData, &ui_vault::Vaults]);
    fixture::world(app);
    let mut machines = vec![];
    let mut rows = vec![session_json(
        BOT,
        "Developer",
        "2026-01-01T11:52:00Z",
        json!({ "cwd": "/home/ada/.dray/bots/developer" }),
    )];
    let (mut serving, mut asks, mut marks) = (Vec::new(), Map::new(), Vec::new());
    for (n, t) in tasks.iter().enumerate() {
        let id = id_of(t);
        rows.push(task(&id, t["title"].as_str().unwrap_or_default(), n, &t["item"]));
        if t["pr"].is_object() {
            let number = &t["pr"]["number"];
            let pr = json!({
                "number": number, "url": format!("https://github.com/acme/site/pull/{number}"),
                "headRefName": format!("worktree-task-{n}"), "isDraft": false, "state": "OPEN", "checksState": "CLEAR",
                "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "reviewDecision": null,
            });
            marks.push(merged(pr, &t["pr"]));
        }
        if let Some(name) = t["machine"].as_str() {
            let status = if t["down"] == true { "disconnected" } else { "connected" };
            machines.push((
                id.clone(),
                server(&name.to_lowercase(), json!({ "name": name, "status": status })),
            ));
        }
        if t["ports"].is_array() {
            serving.push(json!({ "sessionId": id, "ports": t["ports"] }));
        }
        if let Some(what) = t["fix"][0].as_str() {
            let at = fixture::NOW - t["fix"][1].as_i64().unwrap_or(0) * 60_000;
            asks.insert(id, json!({ "pr": t["pr"]["number"], "status": what, "at": at }));
        }
    }
    app.store.land_sessions(json!(rows));
    app.answers(&[("pr_marks", json!(marks))]);
    for (task, machine) in machines {
        app.wire().note_session(&task, &machine.id);
        app.machines.servers.list.push(machine);
    }
    let paths = vec![fixture::DRAY.to_string()];
    ui_prs::watch(
        app,
        ui_prs::Watch {
            paths,
            ..Default::default()
        },
    );
    app.prefs.set("ade.fixAsks", Value::Object(asks));
    let mut tx = rune::Tx::default();
    for t in tasks {
        let id = id_of(t);
        if t["tasked"] == true {
            let running = [json!({ "taskId": "t", "taskType": "local_bash", "description": "build" })];
            let event = event_json(
                &id,
                "bg",
                1,
                json!({ "type": "background_tasks_changed", "tasks": running }),
            );
            app.store.event("agent_event", &event);
            BotTasks.event("agent_event", &event, app, &mut tx);
        }
        if t["asks"] == true {
            app.store.event("agent_event", &ask(&id));
        }
    }
    for serving in serving {
        BotTasks.event("session_serving", &serving, app, &mut tx);
    }
}

fn id_of(t: &Value) -> String {
    id(t["id"].as_str().expect("an id"))
}

fn ask(id: &str) -> Value {
    event_json(
        id,
        &format!("ask-{id}"),
        9,
        json!({
            "type": "permission_requested", "requestId": id, "toolUseId": "t1", "toolName": "Bash",
            "input": { "command": "git branch -D old" },
            "options": [{ "id": "allow", "label": "Allow once", "kind": "once", "behavior": "allow" }],
        }),
    )
}

fn demo(app: &mut App) {
    let tasks: Vec<Value> = serde_json::from_str(TASKS).expect("the demo's tasks");
    seed(app, &tasks);
}

fn panel(app: &App) -> rune::El {
    app.draw(Place::Panel(PanelTab::Tasks, BOT)).unwrap_or_else(rune::el)
}

/// Every state a row has.
fn all(app: &mut App) {
    demo(app);
    app.stage(PANEL, panel);
}

fn empty(app: &mut App) {
    seed(app, &[]);
    app.stage((320.0, 200.0), panel);
}

/// Subtasks at two depths, under parents in three groups, and long names.
fn nested(app: &mut App) {
    let under = |short: &str| json!({ "parentSessionId": id(short) });
    let busy = |short: &str| json!({ "parentSessionId": id(short), "status": "in_progress" });
    seed(
        app,
        &[
            json!({ "id": "1", "title": "Move every settings page to the new wire and take the old one out", "item": { "status": "in_progress" } }),
            json!({ "id": "2", "title": "Port the notifications tab", "item": busy("1") }),
            json!({ "id": "3", "title": "Write its tests", "item": busy("2") }),
            json!({ "id": "4", "title": "Check it in light mode", "item": under("2") }),
            json!({ "id": "5", "title": "Port the shortcuts tab", "item": under("1"), "pr": { "number": 931 } }),
            json!({ "id": "6", "title": "Tidy the release script and say what each of its steps does", "pr": { "number": 930 } }),
            json!({ "id": "7", "title": "Read what the last release did", "item": under("6") }),
            json!({ "id": "8", "title": "Why does the sidebar jump when a pull request merges while it is scrolled" }),
        ],
    );
    app.stage((320.0, 420.0), panel);
}

/// A task with 40 subtasks, two past the first few at work, and one after it.
fn many(app: &mut App) {
    let mut tasks = vec![json!({ "id": "1", "title": "Test every settings page on a phone" })];
    tasks.extend((1..=40).map(|n| {
        let status = if n == 12 || n == 31 { "in_progress" } else { "idle" };
        let item = json!({ "parentSessionId": id("1"), "status": status });
        json!({ "id": format!("-{n}"), "title": format!("Test session {n}"), "item": item })
    }));
    tasks.push(json!({ "id": "2", "title": "Tidy the release script" }));
    seed(app, &tasks);
    app.stage((320.0, 380.0), panel);
}

/// The same with every subtask listed.
fn many_open(app: &mut App) {
    many(app);
    app.stage((320.0, 1300.0), panel);
}

/// Tasks on other machines, one of them down.
fn machines(app: &mut App) {
    seed(
        app,
        &[
            json!({ "id": "1", "title": "Run the benchmarks", "machine": "Studio", "pr": { "number": 940 } }),
            json!({ "id": "2", "title": "Build the Linux image", "machine": "Hetzner", "down": true,
                "pr": { "number": 941 } }),
            json!({ "id": "3", "title": "Warm the cache", "machine": "Hetzner", "down": true }),
        ],
    );
    app.stage((420.0, 220.0), panel);
}

fn hundreds(app: &mut App) {
    let tasks: Vec<_> = (0..300)
        .map(|n| json!({ "id": format!("-{n}"), "title": format!("Task number {n}"), "pr": { "number": n + 1 } }))
        .collect();
    seed(app, &tasks);
    app.stage(PANEL, panel);
}

/// A row's menu, opened by a right click.
fn menu(app: &mut App) {
    demo(app);
    app.open_menu(format!("task-menu/{}", id("7")), At::Point(140.0, 300.0));
    app.stage(PANEL, panel);
}

fn above(app: &App) -> rune::El {
    rune::col()
        .w_full()
        .h_full()
        .justify_end()
        .children(app.draw(Place::AboveComposer(Some(BOT))))
}

/// Answers for a card, drawn by the cards part once it is in.
fn asking(app: &mut App, shorts: &[&str], read: bool) {
    let tasks: Vec<_> = shorts
        .iter()
        .map(|s| json!({ "id": s, "title": format!("Ask which launch date to use, {s}"), "asks": true }))
        .collect();
    seed(app, &tasks);
    for t in tasks.iter().filter(|_| read) {
        let id = id_of(t);
        let more = json!({ "status": "in_progress", "events": [] });
        let snapshot = session_json(&id, "", "2026-01-01T11:59:00Z", more);
        app.store.land_transcript(&id, Ok(snapshot));
        app.store.event("agent_event", &ask(&id));
    }
    app.stage((760.0, 320.0), above);
}

fn card(app: &mut App) {
    asking(app, &["1"], true);
}

fn cards(app: &mut App) {
    asking(app, &["1", "2", "3"], true);
}

fn loading(app: &mut App) {
    asking(app, &["1", "2"], false);
}

fn main() {
    snapshot::run(&[
        ("all", all),
        ("empty", empty),
        ("nested", nested),
        ("many", many),
        ("many-open", many_open),
        ("machines", machines),
        ("hundreds", hundreds),
        ("menu", menu),
        ("card", card),
        ("cards", cards),
        ("loading", loading),
    ]);
}
