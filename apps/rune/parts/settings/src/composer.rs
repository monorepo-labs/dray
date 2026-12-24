use rune::{Cursor, El, Tx};
use serde_json::json;
use ui_base::App;
use ui_base::icons::dray;
use ui_base::kit::switch;
use ui_settings_rows::SettingRow;

use crate::{State, state};

/// Claude Code's guess at the next prompt, drawn in an empty composer. The server
/// holds the switch, since it starts the agent.
pub fn card(app: &App) -> El {
    let look = app.look();
    let held = state(app).suggestions;
    let on = held.unwrap_or(false);
    let toggle = switch(look, "settings/suggestions", "Prompt suggestions", on);
    let flip = move |app: &mut App, _: &mut Tx| set(app, !on);
    let row = SettingRow::new("settings/suggestions/label", "Prompt suggestions").icon(&dray::PROMPT);
    let row = match held {
        Some(_) => row.on_label(flip).child(toggle.on_press(flip)),
        None => row.child(unread(toggle)),
    };
    ui_settings_rows::card(look, [row.build(look)])
}

/// A switch that cannot be flipped yet, or at all.
pub fn unread(switch: El) -> El {
    switch.disabled(true).dim(0.5).cursor(Cursor::NotAllowed)
}

pub fn read(app: &mut App) {
    app.call("prompt_suggestions", json!({}), |app, reply, _| match reply {
        Ok(on) => app.part_mut::<State>().suggestions = on.as_bool(),
        Err(e) => log::warn!("prompt suggestions: {}", ui_base::error_text(&e)),
    });
}

/// Drawn from the server's answer, so a failed write leaves the switch where the truth is.
fn set(app: &mut App, on: bool) {
    app.call(
        "set_prompt_suggestions",
        json!({ "on": on }),
        move |app, reply, _| match reply {
            Ok(now) => {
                app.part_mut::<State>().suggestions = now.as_bool();
                // Each spawns its own agents, on a copy of the switch.
                app.tell_remotes("set_prompt_suggestions", json!({ "on": on }));
            }
            Err(e) => log::warn!("prompt suggestions: {}", ui_base::error_text(&e)),
        },
    );
}
