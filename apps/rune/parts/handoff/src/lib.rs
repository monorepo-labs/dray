//! The row of next steps behind the composer's top edge, and the part of
//! Settings' Composer tab that says what is in it.

mod actions;
mod row;
mod settings;
mod status;

use rune::{El, Tx};
use serde_json::Value;
use ui_base::{App, Part, Place};

pub struct Handoff;

impl Part for Handoff {
    fn id(&self) -> &'static str {
        "handoff"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Handoff(id) => row::draw(app, id),
            Place::SettingsTab("composer") => Some(settings::draw(app)),
            _ => None,
        }
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        status::follow(app);
        false
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            // A window out of sight draws no frame to notice it in.
            "session_status" => status::follow(app),
            "agent_event" if payload["payload"]["type"] == "repo_changed" => {
                status::repo_changed(app, payload["sessionId"].as_str().unwrap_or_default());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
