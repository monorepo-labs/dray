//! `./snap cards`: every card, live, so `--script` can answer it.

use ui_base::rune::{El, col};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Place, Value, fixture, json, snapshot};

/// The app in the chat `asking`, waiting behind `asks` alone.
fn waiting(app: &mut App, asks: &[Value]) {
    app.use_parts(&[&part_cards::Cards]);
    fixture::world(app);
    app.store.asks.clear();
    app.nav.page = Page::Task;
    app.open("asking");
    for (i, (session, payload)) in asks.iter().map(|a| (a["in"].as_str(), a)).enumerate() {
        let session = session.unwrap_or("asking");
        app.store.event(
            "agent_event",
            &event_json(session, &format!("a{i}"), 20 + i as u64, payload.clone()),
        );
    }
}

fn permission(request: &str, more: Value) -> Value {
    let mut ask = json!({
        "type": "permission_requested", "requestId": request, "toolUseId": "t", "toolName": "Bash",
        "description": "Delete the old release branch",
        "input": { "command": "git branch -D release/2026-11-long-lived-branch && git push origin --delete release/2026-11-long-lived-branch" },
        "options": [
            { "id": "deny", "label": "Deny", "kind": "deny", "behavior": "deny" },
            { "id": "rule", "label": "Always allow git branch *", "kind": "always_rule", "behavior": "allow" },
            { "id": "once", "label": "Allow once", "kind": "once", "behavior": "allow" },
        ],
    });
    for (key, value) in more.as_object().into_iter().flatten() {
        ask[key] = value.clone();
    }
    ask
}

fn questions(name: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("../fixtures/questions.json")).expect("valid JSON");
    json!({ "type": "questions_asked", "requestId": "q", "toolUseId": "t", "questions": all[name] })
}

/// Every card waiting, a child's under the chat's own.
fn cards(app: &App) -> El {
    let open = app.nav.session.as_ref();
    let cards = app.store.asks.iter().filter_map(|a| match Some(&a.session_id) == open {
        true => app.draw(Place::Ask(a)),
        false => app.draw(Place::AskBeside(a)),
    });
    col().w_full().padding(24.0).gap(24.0).children(cards)
}

fn show(app: &mut App, width: f32, height: f32) {
    app.stage((width, height), cards);
}

fn main() {
    snapshot::run(&[
        ("default", |app| {
            waiting(app, &[permission("p", json!({}))]);
            show(app, 768.0, 190.0);
        }),
        ("permission-long-rule", |app| {
            let long = json!({ "options": [
                { "id": "once", "label": "Allow once", "kind": "once", "behavior": "allow" },
                { "id": "rule", "label": "Always allow mkdir -p /home/ada/dray/apps/desktop/src-tauri/target/release/bundle/a-long-folder-name", "kind": "always_rule", "behavior": "allow" },
                { "id": "dir", "label": "Always allow in /home/ada/dray", "kind": "always_directory", "behavior": "allow" },
                { "id": "deny", "label": "Deny", "kind": "deny", "behavior": "deny" },
            ] });
            waiting(app, &[permission("p", long)]);
            show(app, 380.0, 320.0);
        }),
        ("permission-plan", |app| {
            let plan = "## Add retry to the upload client\n\n1. Wrap `send` in a loop of three tries.\n2. Back off **twice as long** each time.\n\n```rust\nlet wait = base * 2u32.pow(tries);\n```\n\nNothing else changes.";
            let ask = json!({
                "toolName": "ExitPlanMode", "input": { "plan": plan }, "description": plan,
                "options": [
                    { "id": "auto", "label": "Yes, and use auto mode", "kind": "switch_mode", "behavior": "allow" },
                    { "id": "once", "label": "Yes, and approve edits by hand", "kind": "once", "behavior": "allow" },
                    { "id": "deny", "label": "No, keep planning", "kind": "deny", "behavior": "deny" },
                ],
            });
            waiting(app, &[permission("p", ask)]);
            show(app, 768.0, 400.0);
        }),
        ("permission-confirm", |app| {
            let ask = json!({ "toolName": "mcp__linear__save", "input": null, "description": "Create the issue \"Uploads fail on a slow link\" in Dray?" });
            waiting(app, &[permission("p", ask)]);
            show(app, 768.0, 170.0);
        }),
        ("question", |app| {
            waiting(app, &[questions("demo")]);
            show(app, 496.0, 380.0);
        }),
        ("question-single", |app| {
            waiting(app, &[questions("single")]);
            show(app, 496.0, 460.0);
        }),
        ("question-multi-3", |app| {
            waiting(app, &[questions("three")]);
            show(app, 496.0, 380.0);
        }),
        ("question-plan", |app| {
            waiting(app, &[questions("plan")]);
            show(app, 496.0, 340.0);
        }),
        ("two-cards", |app| {
            let long = "x ".repeat(200);
            let child = json!({ "in": "child", "description": long });
            waiting(app, &[questions("demo"), permission("p", child)]);
            show(app, 768.0, 620.0);
        }),
        ("glyph", |app| {
            app.stage((96.0, 96.0), |app| ui_base::kit::question_glyph(app.look(), 96.0));
        }),
    ]);
}
