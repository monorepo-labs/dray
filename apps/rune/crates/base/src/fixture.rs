//! A small made-up world for snapshots: two projects, a bot, and a task in
//! every state a row has. Parts add their own on top from their `fixtures/`.

use dray_core::store::SessionStatus;
use serde_json::{Value, json};
use ui_store::fixture::{event_json, project, session_json};
use ui_store::time::millis;

use crate::App;

/// 2026-01-01T12:00:00Z, when every snapshot is taken.
pub const NOW: i64 = 1_767_268_800_000;

pub const DRAY: &str = "/home/ada/dray";
pub const SITE: &str = "/home/ada/site";

/// Fills the store with it.
pub fn world(app: &mut App) {
    let row = |id: &str, title: &str, at: &str, more: Value| {
        let mut item = session_json(
            id,
            title,
            &format!("2026-01-01T{at}:00Z"),
            json!({ "projectPath": DRAY, "cwd": DRAY }),
        );
        if let (Some(item), Value::Object(more)) = (item.as_object_mut(), more) {
            item.extend(more);
        }
        item
    };
    app.store.land_projects(json!([project(DRAY), project(SITE)]));
    app.store.project = Some(DRAY.into());
    app.store.land_bots(json!([{
        "id": "bot", "name": "Developer", "path": "/home/ada/.dray/bots/developer",
        "created": "2025-12-01T09:00:00Z",
        "avatar": { "shape": "cloud", "hue": 250.0, "colour": "blue" },
    }]));
    app.store.land_sessions(json!([
        row(
            "bot-chat",
            "Developer",
            "11:52",
            json!({ "cwd": "/home/ada/.dray/bots/developer" })
        ),
        row("asking", "Ask before deleting a branch", "11:58", json!({})),
        row(
            "done",
            "Fix the flaky login test",
            "11:41",
            json!({ "status": "completed" })
        ),
        row(
            "working",
            "Port the settings page to the new wire",
            "11:59",
            json!({ "status": "in_progress" })
        ),
        row(
            "child",
            "Write the migration",
            "11:57",
            json!({ "parentSessionId": "working", "status": "in_progress" })
        ),
        row(
            "idle",
            "Why does the sidebar jump when a pull request merges while the list is scrolled",
            "09:12",
            json!({})
        ),
        row(
            "site",
            "New pricing page",
            "08:30",
            json!({ "projectPath": SITE, "cwd": SITE })
        ),
        row("pinned", "Release checklist", "07:00", json!({ "pinned": true })),
    ]));
    app.store.land_previews(json!({ "bot-chat": { "text": "Both pull requests are up. Want me to merge them?", "replies": 2, "plain": true } }));
    app.store.event(
        "agent_event",
        &event_json(
            "asking",
            "ask",
            9,
            json!({
                "type": "permission_requested", "requestId": "r1", "toolUseId": "t1", "toolName": "Bash",
                "input": { "command": "git branch -D old" },
                "options": [
                    { "id": "allow", "label": "Allow once", "kind": "once", "behavior": "allow" },
                    { "id": "deny", "label": "Deny", "kind": "deny", "behavior": "deny" },
                ],
            }),
        ),
    );
    app.store.connected();
    // Nobody is told of a world that was always so, nor is any of it read again.
    app.store.take_effects();
    debug_assert_eq!(millis("2026-01-01T12:00:00Z"), NOW);
    debug_assert_eq!(app.store.status_of("done"), SessionStatus::Completed);
}
