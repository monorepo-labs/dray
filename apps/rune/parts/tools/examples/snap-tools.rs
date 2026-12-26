//! `./snap tools`

use rune::{ScrollSpec, col};
use ui_base::store::fixture::event_json;
use ui_base::turns::Item;
use ui_base::{App, Page, Place, Value, fixture, json, snapshot};
use ui_pictures::{Root, watch_scroller};

const REPO: &str = "/home/ada/dray";

/// One call, and its result where it has one.
struct Call {
    start: Value,
    end: Option<Value>,
}

fn call(name: &str, kind: &str, input: Value) -> Call {
    Call {
        start: json!({ "type": "tool_call_started", "name": name, "toolType": kind, "input": input, "rawInput": null, "title": null }),
        end: None,
    }
}

impl Call {
    fn said(mut self, text: &str) -> Call {
        self.end =
            Some(json!({ "text": text, "isError": false, "structured": null, "exitCode": null, "durationMs": 1 }));
        self
    }

    fn failed(self, text: &str, exit: Option<i32>) -> Call {
        let mut call = self.said(text);
        let end = call.end.as_mut().expect("just said");
        end["isError"] = json!(true);
        end["exitCode"] = json!(exit);
        call
    }
}

fn path(name: &str) -> String {
    format!("{REPO}/{name}")
}

fn bash(command: &str) -> Call {
    call("Bash", "shell", json!({ "command": command, "description": "Run it" }))
}

fn read(name: &str) -> Call {
    call("Read", "file_read", json!({ "file_path": path(name) }))
}

fn edit(name: &str, old: &str, new: &str) -> Call {
    call(
        "Edit",
        "file_edit",
        json!({ "file_path": path(name), "old_string": old, "new_string": new }),
    )
}

const OLD: &str = "export function top(list: List): number {\n  const y = list.scrollTop;\n  return y;\n}\n";
const NEW: &str = "export function top(list: List): number {\n  // The row, and not the offset.\n  return list.rows[0]?.top ?? 0;\n}\n";

fn events(calls: Vec<Call>) -> Vec<Value> {
    let mut out = vec![json!({ "type": "user_message", "text": "Go" })];
    for (i, call) in calls.into_iter().enumerate() {
        let mut start = call.start;
        start["callId"] = json!(format!("c{i}"));
        out.push(start);
        if let Some(result) = call.end {
            out.push(json!({ "type": "tool_call_completed", "callId": format!("c{i}"), "result": result }));
        }
    }
    out
}

/// Opens `idle` on these payloads and draws every item of its last turn, in a
/// column as wide as the chat's.
fn open(app: &mut App, payloads: Vec<Value>) {
    let numbered = payloads.into_iter().enumerate();
    let events: Vec<Value> = numbered
        .map(|(i, mut p)| {
            let by = p.as_object_mut().and_then(|p| p.remove("by"));
            let mut event = event_json("idle", &format!("e{i}"), i as u64, p);
            event["subagent"] = json!(by.map(|id| json!({ "id": id, "label": null })));
            event
        })
        .collect();
    app.use_parts(&[&part_tools::Tools]);
    fixture::world(app);
    let mut item = serde_json::to_value(app.store.session("idle")).expect("an entry");
    item["events"] = json!(events);
    item["olderBefore"] = Value::Null;
    app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
    app.open("idle");
    app.nav.page = Page::Task;
    app.store.event(
        "session_status",
        &json!({ "sessionId": "idle", "status": "in_progress" }),
    );
    app.stage((784.0, 760.0), |app| {
        let turns = app.transcript("idle").expect("it is open");
        let work: &[Item] = turns.turns.last().map_or(&[], |t| &t.work);
        let rows = work.iter().filter_map(|i| app.draw(Place::Work("idle", &turns, i)));
        // As the chat's own scroller does, for the pictures in it.
        watch_scroller(col(), &Root::chat("idle"))
            .key("page")
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().padding(32.0).gap(16.0).children(rows))
    });
}

fn states(app: &mut App) {
    let mcp = |id: &str| call(id, "mcp", json!({ "query": "crash" }));
    let mut calls = vec![
        read("src/lib/list.ts").said("1\tconst a = 1;"),
        bash("pnpm test").said("ok"),
        bash("jq --version").failed("command not found: jq", Some(127)),
        read("src/gone.ts").failed("File does not exist.", None),
        bash("pnpm build --filter desktop").failed("src/a.ts(3,1): error TS2304", Some(1)),
        edit("src/lib/list.ts", OLD, NEW).said("Updated."),
        mcp("mcp__linear__list_issues").said("[]"),
        call("use_tool", "other", json!({ "tool_name": "linear__get_issue" })).said("{}"),
        call("Skill", "other", json!({ "skill": "caveman-commit" })).said("Launching"),
        call(
            "Grep",
            "search",
            json!({ "pattern": "a very long pattern ".repeat(12) }),
        )
        .said("3 files"),
    ];
    let mut picture = call("Read", "file_read", json!({ "file_path": "/tmp/shot.png" })).said("");
    picture.end.as_mut().expect("said")["images"] =
        json!([{ "path": "/tmp/shot.png", "url": null, "mimeType": "image/png" }]);
    calls.push(picture);
    calls.push(read("src/App.tsx"));
    calls.push(bash("cargo test --workspace"));
    open(app, events(calls));
}

fn bodies(app: &mut App) {
    let ranged = |input: Value, text: &str| call("Read", "file_read", input).said(text);
    let calls = vec![
        bash("pnpm vitest run \\\n  src/lib/list.test.ts").said("✓ src/lib/list.test.ts (4 tests)\n\n4 passed"),
        edit("src/lib/list.ts", OLD, NEW).said("Updated."),
        ranged(
            json!({ "file_path": path("src/lib/list.ts"), "offset": 98, "limit": 4 }),
            "98\texport const LIMIT = 40;\n99\t\n100\t// A comment over what follows.\n101\texport type List = { rows: Row[]; scrollTop: number };",
        ),
        call(
            "mcp__linear__save_issue",
            "mcp",
            json!({ "team": "DRA", "labels": ["bug", "ui"], "title": "The list jumps" }),
        )
        .said("{ \"id\": \"DRA-12\" }"),
        call("AskUserQuestion", "other", json!({ "questions": [] }))
            .said("User answered: \"Which one?\" = \"The first\""),
        call(
            "Skill",
            "other",
            json!({ "skill": "dray", "args": "Start three sessions, one for each issue." }),
        )
        .said("Launching"),
        bash("pnpm build").failed("src/a.ts(3,1): error TS2304: Cannot find name 'x'.", Some(1)),
    ];
    open(app, events(calls));
}

fn patch(app: &mut App) {
    let file = |name: &str, diff: &str| json!({ "path": path(name), "change": "update", "unifiedDiff": diff });
    let diff = "--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1,3 +1,3 @@\n import { b } from \"./b\";\n-const a = 1;\n+const a = 2;\n export { a };";
    let mut events = events(vec![
        call("apply_patch", "file_edit", json!({})).said("Done"),
        call("WebSearch", "web", json!({ "query": "tokio select" })).said("Results"),
        call("apply_patch", "file_edit", json!({})).said("Done"),
    ]);
    events[1]["title"] = json!("a.ts");
    events[5]["title"] = json!("2 files");
    let edited = |id: &str, edits: Value| json!({ "type": "file_edits", "callId": id, "edits": edits });
    events.push(edited("c0", json!([file("src/a.ts", diff)])));
    events.push(edited(
        "c2",
        json!([file("src/a.ts", diff), file("src/lib/b.ts", diff)]),
    ));
    events.push(json!({ "type": "file_edits", "callId": null, "edits": [file("src/alone.ts", diff)] }));
    open(app, events);
}

fn group(app: &mut App) {
    let mut calls: Vec<Call> = [
        ("src/lib/list.ts", OLD, NEW),
        ("src/lib/list.ts", "a\n", ""),
        ("src/App.tsx", "", "one\ntwo\n"),
    ]
    .map(|(name, old, new)| edit(name, old, new).said("Updated."))
    .into();
    calls.push(bash("git status").said("clean"));
    calls.extend(["src/one.ts", "src/two.ts"].map(|name| read(name).said("1\ta")));
    calls.push(bash("git diff").said(""));
    calls.extend([edit("a.ts", "a", "b").said(""), edit("a.ts", "b", "c")]);
    calls.push(call("Grep", "search", json!({ "pattern": "x" })).said(""));
    calls.extend(["one", "two"].map(bash));
    open(app, events(calls));
}

fn subagents(app: &mut App) {
    let task = |more: Value| {
        let mut input = json!({ "description": "Read the docs", "prompt": "Read the docs and say what is missing.", "subagent_type": "Explore" });
        let fields = input.as_object_mut().expect("an object");
        fields.extend(more.as_object().expect("an object").clone());
        call("Task", "subagent_spawn", input)
    };
    let fx = |brief: &str| {
        let request = json!({ "task": brief, "model": "gpt-5.6-luna", "effort": "high" });
        call("subagent", "subagent_spawn", json!({ "request": request }))
    };
    let long = "Reply with the three files that hold the scroll code, and what each does. Look in src/lib and src/hooks first, then anywhere a list is drawn, and say where the two disagree.";
    let mut events = events(vec![
        task(json!({ "model": "haiku" })),
        task(json!({ "description": "Watch the build" })).said("Started."),
        task(json!({ "description": "Count the tests" })).said("There are 41."),
        fx(long),
        fx(long).said("Three files."),
    ]);
    let ran = |id: &str, what: Option<&str>| {
        let kind = match what {
            Some(_) => "subagent_started",
            None => "subagent_completed",
        };
        json!({ "type": kind, "by": id, "agentId": format!("a-{id}"), "label": "Explore", "description": what,
            "prompt": null, "summary": null, "status": "completed", "usage": null })
    };
    events.extend([
        ran("c0", Some("Read the docs")),
        ran("c1", Some("Watch the build")),
        ran("c2", Some("Count the tests")),
        ran("c2", None),
    ]);
    open(app, events);
    // Answered already, and still held: that is one in the background.
    let task = json!({ "taskId": "a-c1", "taskType": "local_agent", "description": "Watch the build" });
    let held = json!({ "type": "background_tasks_changed", "tasks": [task] });
    app.store.event("agent_event", &event_json("idle", "held", 99, held));
}

/// What calls came back with: one picture, and more than a row shows.
fn pictures(app: &mut App) {
    let made = |command: &str, names: &[&str]| {
        let mut call = bash(command).said("ok");
        let images: Vec<Value> = names.iter().map(|name| picture(name)).collect();
        call.end.as_mut().expect("it answered")["images"] = json!(images);
        call
    };
    let many = ["square.png", "tall.png", "small.png", "wide.png", "banner.png"];
    open(
        app,
        events(vec![made("pnpm shot", &["banner.png"]), made("pnpm shots", &many)]),
    );
}

fn todos(app: &mut App) {
    let list = json!([
        { "content": "Read the list code", "status": "completed", "activeForm": "Reading" },
        { "content": "Keep the first row in place while the rows above it change, however many of them there are and whichever way the reader last scrolled", "status": "in_progress", "activeForm": "Keeping" },
        { "content": "Test it", "status": "pending", "activeForm": "Testing" },
    ]);
    open(
        app,
        events(vec![call("TodoWrite", "other", json!({ "todos": list })).said("ok")]),
    );
}

fn writing(app: &mut App) {
    app.use_parts(&[&part_tools::Tools]);
    app.stage((784.0, 200.0), |app| {
        let lines = "const a = 1;\\n".repeat(120);
        let calls = [
            ("Write", String::new()),
            (
                "Write",
                format!("{{\"file_path\":\"{REPO}/src/lib/list.ts\",\"content\":\"{lines}"),
            ),
            ("Bash", "{\"command\":\"pnpm test\"".into()),
        ];
        let rows = calls
            .iter()
            .filter_map(|(name, json)| app.draw(Place::LiveCall(name, json)));
        col().w_full().padding(32.0).gap(16.0).children(rows)
    });
}

/// Runs `scenes` with the pictures' own fixtures standing where Dray's are read from.
fn with_pictures(scenes: impl FnOnce()) {
    let home = std::env::temp_dir().join(format!("snap-tools-{}", std::process::id()));
    let shots = home.join("attachments");
    std::fs::create_dir_all(&shots).expect("a folder to draw from");
    let from = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/pictures/fixtures");
    for file in std::fs::read_dir(from).expect("the fixtures").flatten() {
        std::fs::copy(file.path(), shots.join(file.file_name())).expect("a fixture copied");
    }
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("DRAY_HOME", &home) };
    scenes();
    let _ = std::fs::remove_dir_all(&home);
}

/// One of them, as an event names it.
fn picture(name: &str) -> Value {
    let home = std::env::var("DRAY_HOME").expect("set for the scenes");
    json!({ "path": format!("{home}/attachments/{name}"), "url": null, "mimeType": "image/png" })
}

fn main() {
    with_pictures(|| {
        snapshot::run(&[
            ("rows-states", states),
            ("rows-open", bodies),
            ("patch", patch),
            ("group", group),
            ("pictures", pictures),
            ("streaming-write", writing),
            ("subagents", subagents),
            ("todos", todos),
        ]);
    });
}
