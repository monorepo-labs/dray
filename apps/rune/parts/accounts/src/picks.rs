//! Which agents the composer's picker offers, and whether they update
//! themselves. `pickers` reads and writes the same two preferences.

use ui_base::{App, json};

use crate::data::harness;
use crate::machines::{LOCAL, call_on};

/// Holds the agents turned *off*, so one a later build adds starts on.
const OFF: &str = "ade.disabledAgents";
const AUTO_UPDATE: &str = "ade.autoUpdateAgents";

fn off(app: &App) -> Vec<String> {
    let held = app.prefs.get(OFF).and_then(|v| v.as_array());
    held.into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect()
}

/// The built-in agents left on. All of them where a file says none, since a
/// new task needs somewhere to start.
pub fn enabled(app: &App) -> Vec<&'static str> {
    let off = off(app);
    let on: Vec<_> = harness::ORDER
        .into_iter()
        .filter(|h| !off.iter().any(|o| o == h))
        .collect();
    if on.is_empty() { harness::ORDER.to_vec() } else { on }
}

/// Whether an added agent is on in the picker.
pub fn added_on(app: &App, agent: &str) -> bool {
    !off(app).iter().any(|o| o == agent)
}

/// Turns one agent on or off. The last built-in standing stays on: an added
/// one can go missing with its server.
pub fn set_enabled(app: &mut App, agent: &str, on: bool) {
    let mut next = off(app);
    next.retain(|o| on || o != agent);
    if on {
        next.retain(|o| o != agent);
    } else {
        next.push(agent.into());
    }
    let added = agent.starts_with(harness::ACP);
    if !added && harness::ORDER.iter().all(|h| next.iter().any(|o| o == h)) {
        return;
    }
    app.prefs.set(OFF, next);
}

pub fn auto_update(app: &App) -> bool {
    app.prefs.bool(AUTO_UPDATE).unwrap_or(true)
}

/// The server updates its own agents with this app closed, so it keeps a copy.
pub fn set_auto_update(app: &mut App, on: bool) {
    app.prefs.set(AUTO_UPDATE, on);
    // An older server refuses it, and updates nothing by itself.
    call_on(app, LOCAL, "set_auto_update_agents", json!({ "on": on }), |_, _| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_start_on_and_come_back_in_picker_order() {
        let mut app = App::bare();
        assert_eq!(enabled(&app), harness::ORDER);
        set_enabled(&mut app, harness::CODEX, false);
        set_enabled(&mut app, harness::CLAUDE_CODE, false);
        assert_eq!(enabled(&app)[..2], [harness::PI, harness::OMP]);
        set_enabled(&mut app, harness::CLAUDE_CODE, true);
        assert_eq!(enabled(&app)[..2], [harness::CLAUDE_CODE, harness::PI]);
    }

    #[test]
    fn the_last_built_in_stays_on() {
        let mut app = App::bare();
        for h in harness::ORDER {
            set_enabled(&mut app, h, false);
        }
        assert_eq!(enabled(&app), [harness::ANTIGRAVITY]);
    }

    #[test]
    fn an_added_agent_turns_off_whatever_else_is_on() {
        let mut app = App::bare();
        for h in &harness::ORDER[1..] {
            set_enabled(&mut app, h, false);
        }
        set_enabled(&mut app, "acp:goose", false);
        assert!(!added_on(&app, "acp:goose"));
        set_enabled(&mut app, "acp:goose", true);
        assert!(added_on(&app, "acp:goose"));
        assert_eq!(enabled(&app), [harness::CLAUDE_CODE]);
    }

    #[test]
    fn a_file_with_every_agent_off_offers_them_all() {
        let mut app = App::bare();
        app.prefs.set(OFF, harness::ORDER.map(String::from).to_vec());
        assert_eq!(enabled(&app), harness::ORDER);
    }

    #[test]
    fn agents_update_themselves_until_told_not_to() {
        let mut app = App::bare();
        assert!(auto_update(&app));
        set_auto_update(&mut app, false);
        assert!(!auto_update(&app));
    }
}
