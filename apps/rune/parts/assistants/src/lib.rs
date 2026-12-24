//! The Dray account card over Settings' tabs, and the assistants connected to
//! that account on its servers tab.
//!
//! Settings draws [`Place::SettingsAccount`] and [`Place::Assistants`] where they
//! belong. Each reads what it needs as it comes on screen, and again while it stays.

pub mod account;
mod marks;
pub mod model;
pub mod roster;
pub mod section;

use std::time::Duration;

use rune::{El, Tx};
use ui_base::servers::LOCAL;
use ui_base::{App, Part, Place, Value};

pub struct Assistants;

impl Part for Assistants {
    fn id(&self) -> &'static str {
        "assistants"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<account::State>();
        app.part_mut::<section::State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::SettingsAccount => Some(account::card(app)),
            Place::Assistants => model::REMOTE_MCP.then(|| section::section(app)),
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        account::read(app, false);
    }

    fn focus(&self, focused: bool, app: &mut App, _: &mut Tx) {
        if focused {
            section::load(app);
        }
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        // Another server's sign-in and link are its own.
        if app.machines.from() == LOCAL {
            account::changed(app, name);
        }
    }
}

/// Runs `then` on the UI thread after `wait`. Never, in a snapshot.
fn later(app: &App, wait: Duration, then: impl FnOnce(&mut App) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(move |app, _| then(app));
    });
}
