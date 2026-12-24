//! What a composer sends on. The pickers write it; until they have, it is the
//! open session's own, else what the reader last started a task on.

use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::{App, Picks, Value, json};

const PREFS: &str = "ade.composerPrefs";

/// The agent a new task starts on.
pub fn harness(app: &App) -> Harness {
    serde_json::from_value(new_task(app).harness).unwrap_or(Harness::ClaudeCode)
}

/// What a message to `session` runs on.
pub fn of_session(app: &App, session: &SessionIndexItem) -> Picks {
    Picks {
        harness: json!(app.harness(Some(&session.session_id))),
        model: session.model.to_string(),
        effort: json!(session.effort),
        permission_mode: session.permission_mode,
        fast: session.fast,
    }
}

/// What a new task runs on.
pub fn new_task(app: &App) -> Picks {
    if let Some(picks) = app.part::<Picks>().filter(|p| !p.harness.is_null()) {
        return picks.clone();
    }
    let harness = pref(app, "harness").as_str().unwrap_or("claude_code");
    // `DEFAULT_MODEL_FOR` in `lib/model.ts`. The rest open on their own settings.
    let seeded = match harness {
        "claude_code" => "opus",
        "codex" => "gpt-6.2-sol",
        "grok" => "grok-4.7",
        "antigravity" => "gemini-4-hydrogen",
        _ => "",
    };
    let model = pref(app, "modelByHarness")[harness].as_str().unwrap_or(seeded);
    Picks {
        harness: harness.into(),
        model: model.into(),
        effort: pref(app, "effortByModel")[model].clone(),
        permission_mode: read::<ApprovalPolicy>(pref(app, "permissionMode").clone()),
        fast: *pref(app, "fast") == true,
    }
}

pub fn read<T: serde::de::DeserializeOwned + Default>(value: Value) -> T {
    serde_json::from_value(value).unwrap_or_default()
}

fn pref<'a>(app: &'a App, key: &str) -> &'a Value {
    app.prefs.get(PREFS).map_or(&Value::Null, |prefs| &prefs[key])
}
