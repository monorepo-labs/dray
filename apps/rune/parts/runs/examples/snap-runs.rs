//! `./snap runs`

#[path = "../fixtures/logs.rs"]
mod logs;

use logs::Log;
use ui_base::rune::{ScrollSpec, Tx, col, el};
use ui_base::{Action, App, More, Page, Place, View, fixture, json, snapshot};

fn setup(app: &mut App) {
    app.use_parts(&[&part_runs::Runs]);
    fixture::world(app);
    app.nav.page = Page::Task;
    app.nav.session = Some("working".into());
}

/// The list as the More tab holds it: its scroller, at the panel's own width.
fn panel(app: &mut App) {
    app.stage((512.0, 440.0), |app| {
        col()
            .w_full()
            .h_full()
            .fill(app.look().sheet())
            .scroll(ScrollSpec::default())
            .children(app.draw(Place::More(More::Runs, "working")))
    });
}

fn tab(app: &mut App) {
    app.stage((860.0, 700.0), |app| {
        let view = app.draw(Place::View(View::Run, "working")).unwrap_or_else(el);
        col().w_full().h_full().fill(app.look().sheet()).child(view)
    });
}

fn open(app: &mut App, run: &str) {
    let action = Action::OpenRun {
        session: "working".into(),
        run: run.into(),
    };
    app.act(action, &mut Tx::default());
}

fn fx_child(app: &mut App) {
    setup(app);
    let mut saved = Log::new("working", "fx");
    saved
        .add(
            None,
            json!({ "type": "user_message", "text": "Review history.rs against the saved fx session --json output" }),
        )
        .call(
            None,
            "r1",
            "read",
            "file_read",
            json!({ "path": "src/harness/fx/history.rs" }),
        )
        .answer(None, "r1", "…")
        .say(
            None,
            "It matches. Every step carries `text` and `toolCalls`, as **history.rs** reads them.",
        );
    app.answers(&[("fx_subagent_events", saved.events())]);
    logs::fx(app);
}

fn main() {
    snapshot::run(&[
        ("mixed", |app| {
            setup(app);
            logs::mixed(app);
            panel(app);
        }),
        ("shell-open", |app| {
            setup(app);
            logs::mixed(app);
            open(app, "s1");
            panel(app);
        }),
        ("shells", |app| {
            setup(app);
            Log::new("working", "claude_code")
                .shell("x1", "Bash", "Start the dev app", "pnpm tauri dev")
                .shell("x2", "Bash", "Serve the docs", "pnpm --filter docs dev --port 4321")
                .land(app, &["task-x1", "task-x2"]);
            panel(app);
        }),
        // Lines cut short, and a command with nowhere to break.
        ("long", |app| {
            setup(app);
            let address = "x".repeat(90);
            Log::new("working", "claude_code")
                .shell(
                    "x1",
                    "Bash",
                    "Wait for the release build to finish on the runner, then copy what it made to the bucket",
                    &format!("curl -fsSL https://example.com/{address}"),
                )
                .agent("o1", "Find every place the effort ladder is read", "Look")
                .step(
                    "o1",
                    "Reading apps/desktop/src-tauri/src/harness/claude_code/fixtures/background_bash_monitor.jsonl",
                )
                .land(app, &["task-x1", "task-o1"]);
            open(app, "x1");
            panel(app);
        }),
        // Opened from the chat while out of sight: its row is brought into view.
        ("reveal", |app| {
            setup(app);
            let mut log = Log::new("working", "claude_code");
            log.shell("x1", "Bash", "Start the dev app", "pnpm tauri dev");
            for i in 0..18 {
                let id: &str = format!("d{i}").leak();
                log.agent(id, "Check the grok mapper against the captured wire", "Look")
                    .end(id);
            }
            log.land(app, &["task-x1"]);
            open(app, "x1");
            panel(app);
        }),
        ("one", |app| {
            setup(app);
            Log::new("working", "claude_code")
                .agent("o1", "Find every place the effort ladder is read", "Look")
                .step("o1", "Searching for effort_ladder")
                .land(app, &["task-o1"]);
            panel(app);
        }),
        ("finished", |app| {
            setup(app);
            Log::new("working", "claude_code")
                .agent("d1", "Check the grok mapper against the captured wire", "Look")
                .end("d1")
                .agent("d2", "Write the fixture for a refused effort level", "Look")
                .end("d2")
                .land(app, &[]);
            panel(app);
        }),
        ("fx", |app| {
            setup(app);
            logs::fx(app);
            panel(app);
        }),
        ("codex", |app| {
            setup(app);
            let input = json!({ "description": "Say words", "model": "gpt-6-luna", "effort": "low" });
            Log::new("working", "codex")
                .call(None, "k1", "spawn_agent", "subagent_spawn", input)
                .start(
                    "k1",
                    "reader",
                    "Read the footer and say which words changed since the last release",
                )
                .land(app, &["task-k1"]);
            panel(app);
        }),
        // A task shown in a bot's row has none of its own, so its runs open in place.
        ("in-place", |app| {
            setup(app);
            Log::new("working", "claude_code")
                .agent(
                    "o1",
                    "Find every place the effort ladder is read",
                    "Search the whole repo, tests too.",
                )
                .say(
                    Some("o1"),
                    "Three readers so far: the guess, the gateway, a live session.",
                )
                .land(app, &["task-o1"]);
            app.nav.session = Some("bot-chat".into());
            app.runs.expanded = Some("o1".into());
            panel(app);
        }),
        // Rows as a bot's Tasks tab draws them, a finished one with its time.
        ("timed", |app| {
            setup(app);
            logs::mixed(app);
            app.stage((512.0, 200.0), |app| {
                let look = app.look();
                let runs = app.transcript("working");
                let rows = runs.iter().flat_map(|t| t.runs()).filter(|r| r.done);
                let rows = rows.filter_map(|r| app.draw(Place::RunRow("working", r, r.last_at.as_deref())));
                col()
                    .w_full()
                    .h_full()
                    .px(4.0)
                    .gap(2.0)
                    .fill(look.sheet())
                    .children(rows)
            });
        }),
        ("tab", |app| {
            setup(app);
            Log::new("working", "claude_code")
                .agent("t1", "Find every place the effort ladder is read", "Find every place the effort ladder is read. Name each file and say what it does with it.")
                .call(Some("t1"), "g1", "Grep", "search", json!({ "pattern": "effort_ladder" }))
                .answer(Some("t1"), "g1", "3 files")
                .say(Some("t1"), "Three readers so far:\n\n1. `catalog.rs` guesses one\n2. the gateway asks for it\n3. a live session keeps its own")
                .step("t1", "Reading harness/fx/catalog.rs")
                .land(app, &["task-t1"]);
            open(app, "t1");
            tab(app);
        }),
        ("tab-long", |app| {
            setup(app);
            let address = "x".repeat(130);
            let brief = format!("Read https://example.com/{address} and say what it holds.\n\nThen stop.");
            Log::new("working", "claude_code")
                .agent("t1", "Read the page", &brief)
                .call(Some("t1"), "g1", "Bash", "shell", json!({ "command": format!("curl -fsSL https://example.com/{address}") }))
                .answer(Some("t1"), "g1", "ok")
                .step("t1", "Reading apps/desktop/src-tauri/src/harness/claude_code/fixtures/background_bash_monitor.jsonl and everything beside it, one file after another")
                .land(app, &["task-t1"]);
            open(app, "t1");
            tab(app);
        }),
        ("tab-done", |app| {
            setup(app);
            Log::new("working", "claude_code")
                .agent(
                    "t1",
                    "Find every place the effort ladder is read",
                    "Find every place the effort ladder is read.",
                )
                .call(
                    Some("t1"),
                    "h1",
                    "SubagentHandback",
                    "other",
                    json!({ "message": "It is read in **three** places." }),
                )
                .answer(Some("t1"), "h1", "delivered")
                .end("t1")
                .land(app, &[]);
            open(app, "t1");
            tab(app);
        }),
        ("tab-fx", |app| {
            fx_child(app);
            open(app, "f2");
            tab(app);
        }),
        ("tab-fx-failed", |app| {
            setup(app);
            logs::fx(app);
            open(app, "f2");
            tab(app);
        }),
        ("tab-opencode", |app| {
            setup(app);
            Log::new("working", "opencode")
                .agent("p1", "Count the fixtures", "Count the fixtures under src-tauri.")
                .answer(None, "p1", "There are 41.")
                .end("p1")
                .land(app, &[]);
            open(app, "p1");
            tab(app);
        }),
    ]);
}
