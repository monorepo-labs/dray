//! Settings' Shortcuts, Spaces and Projects tabs.

mod ops;
mod projects;
mod rows;
mod servers;
mod shortcuts;
mod space;
mod spaces;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use rune::{El, KeyEvent, Tx};
use ui_base::{App, Mods, Part, Place, Value};

pub struct SettingsSpaces;

/// What the three tabs remember. All but [`Known`] is dropped with the tab.
#[derive(Default)]
struct State {
    spaces: spaces::Spaces,
    shortcuts: shortcuts::Shortcuts,
    /// By the row an update was pressed on, and its machine.
    updates: HashMap<String, servers::Update>,
    known: servers::Known,
}

/// Where the sidebar's own "New space" goes: the tab with the field already up.
const NEW_SPACE: &str = "spaces/new";

impl Part for SettingsSpaces {
    fn id(&self) -> &'static str {
        "settings-spaces"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        Some(match place {
            Place::SettingsTab("shortcuts") => shortcuts::tab(app).on_unmount(|app: &mut App, _| {
                app.part_mut::<State>().shortcuts = Default::default();
            }),
            Place::SettingsTab("spaces") => spaces::tab(app)
                .on_mount(|app: &mut App, tx| {
                    if app.nav.settings == Some(NEW_SPACE) {
                        spaces::start_naming(app, String::new(), tx);
                    }
                })
                .on_unmount(|app: &mut App, _| {
                    app.part_mut::<State>().spaces = Default::default();
                }),
            Place::SettingsTab("projects") => projects::tab(app)
                .on_mount(|app: &mut App, _| servers::read_accounts(app))
                .on_unmount(|app: &mut App, _| {
                    app.part_mut::<State>().updates = Default::default();
                }),
            _ => return None,
        })
    }

    fn connected(&self, app: &mut App) {
        servers::read(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        servers::event(name, payload, app);
    }

    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        shortcuts::key_first(app, key, tx)
    }

    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        if app.nav.settings == Some("projects") {
            servers::follow(app);
        }
        shortcuts::frame(clock, app, tx)
    }

    fn modifiers(&self, held: rune::Mods, app: &mut App) {
        shortcuts::modifiers(app, Mods::of(held));
    }
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made at launch")
}
