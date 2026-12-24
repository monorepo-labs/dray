//! Connecting Linear, GitHub, GitLab and plugins.
//!
//! Settings' trackers, the Issues page before it has one, that page's tracker
//! menu, and the dialog that signs in to one, which any page may raise with
//! [`Action::ConnectTracker`].

mod connect;
mod mark;
mod market;
mod offers;
mod rows;
pub mod scene;
mod settings;
mod switch;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use rune::{El, TextEdit, Tx};
use ui_base::{Action, App, Part, Place};
use ui_issues::Refused;

pub struct TrackerSettings;

/// What the reader is in the middle of, on whichever page draws it.
#[derive(Default)]
struct State {
    /// Per tracker row on screen, by [`offers::Spot::row`]. Gone with its row.
    rows: HashMap<String, Row>,
    /// Per list of offers, by [`offers::Spot`].
    lists: [offers::List; 2],
    dialog: Option<connect::Connect>,
    /// What was typed into the dialog's fields, by field. Beside it rather than
    /// in it, since a field says its last word as the dialog goes.
    given: BTreeMap<String, TextEdit>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    /// Use was pressed and has not answered.
    busy: bool,
    /// Disconnect was pressed and asks to be sure.
    asking: bool,
    error: Option<String>,
    plugin_asking: bool,
    plugin_busy: bool,
}

impl State {
    fn row(&self, key: &str) -> Row {
        self.rows.get(key).cloned().unwrap_or_default()
    }
}

fn state(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

/// Changes a row still on screen. One gone meanwhile keeps nothing.
fn on_row(app: &mut App, key: &str, change: impl FnOnce(&mut Row)) {
    if let Some(row) = state(app).rows.get_mut(key) {
        change(row);
    }
}

/// What runs once a write has answered: why it was refused, or `None`.
type Done = Box<dyn FnOnce(&mut App, Refused, &mut Tx) + Send>;

/// Runs `then` after `wait`. Never in a snapshot, which has no clock of its own.
fn after(app: &App, wait: Duration, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(then);
    });
}

impl Part for TrackerSettings {
    fn id(&self) -> &'static str {
        "tracker-settings"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match action {
            Action::ConnectTracker(id) => {
                connect::raise_for_page(app, id);
                true
            }
            Action::TrackersRead => {
                mark::load(app);
                offers::tidy_first(app);
                false
            }
            _ => false,
        }
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::SettingsTab("integrations") => Some(settings::draw(app)),
            Place::FirstTracker => Some(offers::first(app)),
            Place::TrackerSwitch => switch::draw(app),
            Place::Overlay => {
                connect::float(app);
                None
            }
            _ => None,
        }
    }
}
