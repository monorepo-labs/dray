//! Settings' Shortcuts, Spaces and Projects tabs.

mod chords;
mod ops;
mod projects;
mod reorder;
mod rows;
mod servers;
mod shortcuts;
mod space;
mod spaces;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use rune::{El, KeyEvent, Tx};
use ui_base::{Action, App, Page, Part, Place, Value};

pub struct SettingsSpaces;

/// What the three tabs remember. All but [`Known`] is dropped with the tab.
#[derive(Default)]
struct State {
    spaces: spaces::Spaces,
    shortcuts: shortcuts::Shortcuts,
    /// By the row an update was pressed on.
    updates: HashMap<String, servers::Update>,
    known: servers::Known,
    /// Opened by the sidebar's own "New space".
    start_naming: bool,
}

/// Where the sidebar's own "New space" asks to go.
const NEW_SPACE: &str = "spaces/new";

impl Part for SettingsSpaces {
    fn id(&self) -> &'static str {
        "settings-spaces"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
        chords::yield_moved_defaults(app);
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        Some(match place {
            Place::SettingsTab("shortcuts") => shortcuts::tab(app).on_unmount(|app: &mut App, _| {
                app.part_mut::<State>().shortcuts = Default::default();
            }),
            Place::SettingsHeader("shortcuts") => return shortcuts::action(app),
            Place::SettingsTab("spaces") => spaces::tab(app)
                .on_mount(|app: &mut App, tx| {
                    if state(app).start_naming {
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

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        shortcuts::modifier(app, key, tx)
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            // The sidebar's "New space" lands on the tab with the field already up.
            Action::OpenSettings(NEW_SPACE) => {
                app.part_mut::<State>().start_naming = true;
                app.act(Action::OpenSettings("spaces"), tx);
                true
            }
            // It holds for as long as Settings is open, as React's own does.
            Action::Open(_) | Action::Go(_) if *action != Action::Go(Page::Settings) => {
                app.part_mut::<State>().start_naming = false;
                false
            }
            _ => false,
        }
    }
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made at launch")
}
