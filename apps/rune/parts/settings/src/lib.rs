//! The Settings page: its frame and list of tabs, all of Appearance and About,
//! and the first cards of Composer and Integrations (`SettingsPage.tsx`).
//!
//! Every other tab is drawn by the part that answers its [`Place::SettingsTab`].
//! One with a control beside its title, or a heading of its own, says so from
//! inside its body with `ui_settings_rows::header_action` and `own_title`.

mod about;
mod appearance;
mod chromium;
mod composer;
mod integrations;
mod page;
mod tabs;

use rune::{El, Key, KeyEvent, Pixels, Tx};
use serde::Deserialize;
use serde_json::Value;
use ui_base::{Action, App, Page, Part, Place, Shortcut, holiday, pressed};

use chromium::Chromium;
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
    chromium: Option<Chromium>,
    /// Moves with each `chromium_status` event, so an older read never undoes one.
    chromium_events: u64,
    removing: bool,
    remove_error: Option<String>,
    avatar: Option<Pixels>,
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

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "prompt_suggestions_changed" => app.part_mut::<State>().suggestions = payload.as_bool(),
            "chromium_status" => {
                let state = app.part_mut::<State>();
                state.chromium_events += 1;
                state.chromium = Chromium::read(payload);
            }
            _ => {}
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
    // The gear still goes to a page of its own, which left no way back.
    if app.nav.page == Page::Settings {
        app.nav.page = match app.nav.session {
            Some(_) => Page::Task,
            None => Page::NewTask,
        };
    }
}

/// Asks for what the tab on screen draws.
fn read(app: &mut App) {
    match tab_of(app.nav.settings).id {
        "appearance" => holiday::check(app),
        "composer" => composer::read(app),
        "integrations" => integrations::read(app),
        "about" => about::read(app),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
