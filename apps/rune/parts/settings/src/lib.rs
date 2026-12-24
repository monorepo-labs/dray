//! The Settings page: its frame and list of tabs, all of Appearance and About,
//! and the first cards of Composer and Integrations (`SettingsPage.tsx`).
//!
//! Every other tab is drawn by the part that answers its [`Place::SettingsTab`].
//! One with a control beside its title, or a heading of its own, says so from
//! inside its body with `ui_settings_rows::header_action` and `own_title`.

mod about;
mod appearance;
mod composer;
mod integrations;
mod page;
mod tabs;

use rune::{El, Key, KeyEvent, Pixels, Tx};
use serde::Deserialize;
use serde_json::Value;
use ui_base::servers::LOCAL;
use ui_base::{Action, App, Page, Part, Place, Shortcut, holiday, pressed};

use tabs::tab_of;

pub struct Settings;

/// What the page remembers. What a tab asked for is read again each time it is shown.
#[derive(Default)]
struct State {
    /// The channel a press of the beta switch asks to move to.
    channel: Option<&'static str>,
    /// `None` until the server answers.
    analytics: Option<Analytics>,
    suggestions: Option<bool>,
    removing: bool,
    remove_error: Option<String>,
    avatar: Option<Pixels>,
    /// Whether the list of tabs and the page overflow. The bar takes its room only then.
    bars: [bool; 2],
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
struct Analytics {
    enabled: bool,
    /// `DRAY_NO_ANALYTICS` is set, so the switch cannot move.
    locked: bool,
}

impl Part for Settings {
    fn id(&self) -> &'static str {
        "settings"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>().avatar = about::avatar();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Settings).then(|| page::page(app))
    }

    fn connected(&self, app: &mut App) {
        if app.nav.settings_open() {
            read(app);
        }
    }

    fn event_from(&self, server: &str, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        // Every other server keeps its own copy of the switch.
        if name == "prompt_suggestions_changed" && server == LOCAL {
            app.part_mut::<State>().suggestions = payload.as_bool();
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        if pressed(app, Shortcut::Settings, key, tx) {
            // Already up, it stays on the tab it is on.
            if !app.nav.settings_open() {
                open(app, "servers");
            }
            return true;
        }
        // Whatever inside answers Escape itself, a menu or a name field, has had it by now.
        if app.nav.settings_open() && key.key == Key::Escape {
            close(app, tx);
            return true;
        }
        false
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match action {
            Action::OpenSettings(route) => open(app, route),
            Action::Go(Page::Settings) => open(app, "servers"),
            _ => return false,
        }
        true
    }
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

fn open(app: &mut App, route: &'static str) {
    pick(app, route);
}

/// Shows a tab. The questions the last one left open go with it.
fn pick(app: &mut App, route: &'static str) {
    if app.nav.settings.replace(route) == Some(route) {
        return;
    }
    // One left open under the page would float over it.
    app.menu = None;
    let state = app.part_mut::<State>();
    state.channel = None;
    state.analytics = None;
    state.removing = false;
    state.remove_error = None;
    read(app);
}

/// Back to what was under the page.
fn close(app: &mut App, tx: &mut Tx) {
    app.nav.settings = None;
    // Or focus moves on to whatever row stands nearest under the page.
    tx.blur();
    app.menu = None;
    // On its own, with nothing under it to go back to.
    if app.nav.page == Page::Settings {
        app.nav.page = match app.nav.session {
            Some(_) => Page::Task,
            None => Page::NewTask,
        };
    }
}

/// Asks for what the tab on screen draws.
fn read(app: &mut App) {
    match tab_of(app).id {
        "appearance" => holiday::check(app),
        "composer" => composer::read(app),
        "integrations" => integrations::read(app),
        "about" => about::read(app),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
