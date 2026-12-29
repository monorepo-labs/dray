//! `./snap bot-panel`

use part_bot_panel::runs::Runs;
use part_bot_panel::state::{self, State};
use rune::{El, ScrollSpec, Side, TextEdit, Tx, col};
use ui_base::dray_core::events::BackgroundTask;
use ui_base::kit::At;
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, More, Place, Value, fixture, json, snapshot};
use ui_docs::library_key;

const CHAT: &str = "bot-chat";

fn read(text: &str) -> Value {
    serde_json::from_str(text).expect("a fixture")
}

fn routines() -> Value {
    read(include_str!("../fixtures/routines.json"))
}

/// The committed library, with `more` files filed over it.
fn library(more: usize) -> Value {
    let mut library = read(include_str!("../fixtures/library.json"));
    let items = library["items"].as_array_mut().expect("items");
    items.extend((0..more).map(|i| {
        let ext = ["zip", "png", "csv", "mov", "json"][i % 5];
        json!({
            "id": format!("m{i}"), "kind": "file", "target": format!("/home/ada/exports/export-{i:02}.{ext}"),
            "added": format!("2025-11-{:02}T10:00:00Z", 30 - i % 28),
        })
    }));
    library
}

/// The More tab as the right panel lays it out: what stands over it, or its sections in one scroller.
fn panel(app: &App) -> El {
    let look = app.look();
    let body = app.draw(Place::More(More::Detail, CHAT)).unwrap_or_else(|| {
        col()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .children(app.draw(Place::More(More::Library, CHAT)))
            .children(app.draw(Place::More(More::Routines, CHAT)))
    });
    col().w_full().h_full().fill(look.sheet()).child(body)
}

fn open(app: &mut App, library: Value, routines: Value, height: f32) {
    open_with(app, height, &[("list_library", library), ("list_routines", routines)]);
}

fn open_with(app: &mut App, height: f32, answers: &[(&str, Value)]) {
    app.use_parts(&[&part_bot_panel::BotPanel, &part_runs::Runs]);
    fixture::world(app);
    app.nav.panel_foot = 30.0;
    app.answers(answers);
    app.act(Action::Open(CHAT.into()), &mut Tx::default());
    state::look(app);
    app.stage((512.0, height), panel);
}

fn none() -> Value {
    json!({ "docs": [], "items": [], "pinned": [] })
}

/// Both sections, each long enough to have every control.
fn both(app: &mut App) {
    open(app, library(16), routines(), 700.0);
}

fn doc(app: &mut App) {
    let plan = Value::from(include_str!("../fixtures/plan.md"));
    let answers = [
        ("list_library", library(0)),
        ("list_routines", routines()),
        ("read_doc", plan),
    ];
    open_with(app, 440.0, &answers);
    state::open_doc(app, CHAT, Some("doc:plan.md"));
}

/// Opens the doc's editor and leaves `text` in it.
fn typed(app: &mut App, text: &str) {
    let store = library_key(CHAT);
    let path = ui_docs::docs(app, &store)[0].path.clone();
    ui_docs::set_mode(app, &store, &path, ui_docs::Mode::Edit);
    *ui_docs::edit(app, &store, &path).expect("read") = TextEdit::new(text);
}

fn routine(app: &mut App) {
    open(app, none(), routines(), 440.0);
    state::open_routine(app, Some("r1"));
}

fn search(app: &mut App, query: &str) {
    both(app);
    app.part_mut::<State>().shelf.query = Some(TextEdit::new(query));
}

fn menu(app: &mut App, id: &str) {
    both(app);
    app.open_menu(id, At::Point(300.0, 60.0));
}

fn edit(app: &mut App, change: fn(&mut state::Details)) {
    routine(app);
    change(app.part_mut::<State>().details.as_mut().expect("open"));
}

/// The fixture's events, as the chat's log holds them.
fn log(harness: &str, events: Vec<Value>) -> Vec<Value> {
    let event = |(i, e): (usize, Value)| {
        let mut out = event_json(CHAT, &format!("e{i}"), i as u64, e["payload"].clone());
        out["harness"] = harness.into();
        out["ts"] = "2026-01-01T11:56:00Z".into();
        if let Some(by) = e["by"].as_str() {
            out["subagent"] = json!({ "id": by, "label": null });
        }
        out
    };
    events.into_iter().enumerate().map(event).collect()
}

fn fixture_log() -> Vec<Value> {
    let events = read(include_str!("../fixtures/runs.json"));
    log("claude_code", events.as_array().expect("events").clone())
}

fn held(id: &str) -> BackgroundTask {
    serde_json::from_value(json!({ "taskId": id, "taskType": "local_agent", "description": "" })).expect("a task")
}

/// A page of finished runs the chat has not loaded.
fn page(titles: &[&str], next: bool) -> Value {
    let run = |(i, title): (usize, &&str)| {
        json!({
            "id": format!("old{i}"), "sessionId": CHAT, "taskId": format!("t{i}"), "label": "general-purpose",
            "description": title, "startedAt": "2025-12-28T10:00:00Z",
            "endedAt": format!("2025-12-{}T11:{:02}:00Z", 31 - i / 2, 50 - i * 7),
        })
    };
    let runs: Vec<_> = titles.iter().enumerate().map(run).collect();
    json!({ "runs": runs, "next": next.then(|| json!({ "session": 0, "before": 4096, "ends": [] })) })
}

const OLD: &[&str] = &[
    "Check the v2 migration",
    "Find where the sidebar drops a merged pull request once its branch is deleted on the remote",
    "Write release notes",
    "Test the checkout flow",
];

/// The chat with `events` in its log, over what its older logs answer.
fn runs(app: &mut App, events: Vec<Value>, older: Value) {
    app.use_parts(&[&part_bot_panel::BotPanel, &part_runs::Runs]);
    fixture::world(app);
    app.nav.panel_foot = 30.0;
    let mut chat = serde_json::to_value(app.store.session(CHAT)).expect("an entry");
    chat["events"] = events.into();
    chat["olderBefore"] = Value::Null;
    app.answers(&[
        ("get_session_by_id", chat),
        ("mark_session_read", Value::Null),
        ("list_library", none()),
        ("list_routines", json!([])),
        ("list_subagents", older),
    ]);
    // A task set is live only, so it comes as an event and never with the log.
    for event in fixture_log()
        .iter()
        .filter(|e| e["payload"]["type"] == "background_tasks_changed")
    {
        app.store.event("agent_event", event);
    }
    app.act(Action::Open(CHAT.into()), &mut Tx::default());
    state::look(app);
    app.stage((512.0, 420.0), |app| {
        let runs = app.draw(Place::BotRuns(CHAT));
        col().w_full().h_full().fill(app.look().sheet()).children(runs)
    });
}

fn busy(app: &mut App) {
    runs(app, fixture_log(), page(OLD, true));
}

fn unfolded(app: &mut App) {
    busy(app);
    app.part_mut::<Runs>().open = true;
}

fn main() {
    snapshot::run(&[
        ("routines", |app| open(app, none(), routines(), 320.0)),
        ("library", |app| open(app, library(0), json!([]), 320.0)),
        ("library-big", |app| open(app, library(16), json!([]), 420.0)),
        ("both", both),
        ("search", |app| search(app, "")),
        ("search-found", |app| search(app, "exp")),
        ("search-none", |app| search(app, "expz")),
        ("filter", |app| {
            both(app);
            app.open_menu("library/filter", At::Key("library/filter".into(), Side::Bottom));
        }),
        ("filtered", |app| {
            both(app);
            app.part_mut::<State>().shelf.filter = Some(state::Group::Images);
        }),
        ("library-more", |app| {
            both(app);
            app.part_mut::<State>().shelf.shown.insert(CHAT.into(), 20);
        }),
        ("menu-link", |app| menu(app, "library/menu/item:l2")),
        ("menu-doc", |app| menu(app, "library/menu/doc:plan.md")),
        ("menu-file", |app| menu(app, "library/menu/item:m1")),
        ("menu-routine", |app| menu(app, "routine/menu/r1")),
        ("errors", |app| {
            both(app);
            let state = app.part_mut::<State>();
            state.library_error = Some("Couldn't pin it: the server went away".into());
            state.routines_error = Some("Couldn't pause it: the server went away".into());
        }),
        ("doc", doc),
        ("doc-loading", |app| {
            doc(app);
            let path = ui_docs::docs(app, &library_key(CHAT))[0].path.clone();
            ui_docs::close_doc(app, &library_key(CHAT), &path);
        }),
        ("doc-edit", |app| {
            doc(app);
            typed(app, "# Mine\n");
        }),
        ("doc-stale", |app| {
            doc(app);
            typed(app, "# Mine\n");
            let store = library_key(CHAT);
            let path = ui_docs::docs(app, &store)[0].path.clone();
            ui_docs::sync_doc(app, &store, &path, "# Theirs\n");
        }),
        ("doc-error", |app| {
            open_with(
                app,
                440.0,
                &[("list_library", library(0)), ("list_routines", routines())],
            );
            state::open_doc(app, CHAT, Some("doc:plan.md"));
        }),
        ("routine", routine),
        ("routine-changed", |app| {
            edit(app, |d| d.prompt.edit = TextEdit::new("Check every open pull request."))
        }),
        ("routine-saving", |app| {
            edit(app, |d| {
                d.name.edit = TextEdit::new("PR watcher");
                d.saving = true;
            });
        }),
        ("routine-blank", |app| edit(app, |d| d.name.edit = TextEdit::new(" "))),
        ("routine-long", |app| {
            edit(app, |d| {
                d.prompt.edit = TextEdit::new("One more thing to check.\n".repeat(60))
            });
            app.part_mut::<State>().routines_error = Some("Couldn't save it: the server went away".into());
        }),
        ("runs", busy),
        ("runs-open", unfolded),
        ("runs-loading", |app| {
            unfolded(app);
            app.part_mut::<Runs>().loading = true;
        }),
        ("runs-all", |app| {
            runs(app, Vec::new(), page(OLD, false));
            app.part_mut::<Runs>().open = true;
        }),
        ("runs-shell", |app| {
            busy(app);
            app.runs.expanded = Some("b2".into());
        }),
        ("runs-one", |app| {
            let one = fixture_log()
                .into_iter()
                .filter(|e| e["subagent"]["id"] == "c2" || e["payload"]["callId"] == "c2");
            runs(app, one.collect(), page(&[], false));
        }),
        ("runs-fx", |app| {
            let task = "Read the footer and say which links are dead.";
            let spawn = json!({ "payload": {
                "type": "tool_call_started", "callId": "f1", "name": "subagent", "toolType": "other", "rawInput": null, "title": null,
                "input": { "request": { "task": task, "model": "gpt-6-luna", "effort": "low" } },
            } });
            let started = json!({ "by": "f1", "payload": {
                "type": "subagent_started", "agentId": "", "label": "subagent", "description": "Read the footer", "prompt": null,
            } });
            runs(app, log("fx", vec![spawn, started]), page(&[], false));
            app.store.tasks.insert(CHAT.into(), vec![held("f1")]);
            app.runs.expanded = Some("f1".into());
        }),
        // A session from before fx's children were read from its database.
        ("runs-own", |app| {
            let spawn = json!({ "payload": {
                "type": "tool_call_started", "callId": "f1", "name": "subagent", "toolType": "other", "rawInput": null, "title": null,
                "input": { "request": { "task": "Read the footer." } },
            } });
            let started = json!({ "by": "f1", "payload": {
                "type": "subagent_started", "agentId": "", "label": "subagent", "description": "Read the footer", "prompt": null,
            } });
            let said = json!({ "by": "f1", "payload": {
                "type": "assistant_text", "block": null, "text": "Two links are **dead**: `/docs/old` and `/blog`.",
            } });
            runs(app, log("fx", vec![spawn, started, said]), page(&[], false));
            app.store.tasks.insert(CHAT.into(), vec![held("f1")]);
            app.runs.expanded = Some("f1".into());
        }),
        ("empty", |app| open(app, none(), json!([]), 120.0)),
    ]);
}
