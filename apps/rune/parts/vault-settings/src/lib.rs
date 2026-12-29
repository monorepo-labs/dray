//! Settings' Vault tab: every machine's vault, one card each with its secrets
//! under it.
//!
//! A value is written here and never read back: the server answers names alone.

mod card;
mod dialog;
mod rows;
mod state;
#[cfg(test)]
mod tests;
mod vaults;

pub use state::{Adding, Card, Mode, Row, State, open_dialog};
pub use vaults::{Secret, hear};

use rune::{El, Tx, col};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, Part, Place, Value};
use ui_settings_rows::header_action;
use ui_vault::reachable;

pub struct VaultSettings;

/// The tab's id in `lib/settingsTabs.ts`.
const TAB: &str = "secrets";

impl Part for VaultSettings {
    fn id(&self) -> &'static str {
        "vault-settings"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let state = app.part::<State>()?;
        match place {
            Place::SettingsTab(TAB) => Some(tab(app, state)),
            _ => None,
        }
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        let from = app.machines.from().to_string();
        hear(app, &from, name);
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        card::close_spent_menu(app)
    }
}

fn add_secret(app: &App) -> El {
    Button::new("vault/add")
        .label("Add secret")
        .icon(&lucide::PLUS)
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .disabled(state::first_savable(app).is_none())
        .build(app.look())
        .on_press(|app: &mut App, _: &mut Tx| open_dialog(app, None, None))
}

fn tab(app: &App, state: &State) -> El {
    header_action(add_secret(app));
    card::float_menu(app, state);
    if let Some(adding) = &state.dialog {
        dialog::float(app, adding);
    }
    col()
        .key("vault")
        .w_full()
        .gap(12.0)
        // A form opens and a row goes at once here, as in the React app.
        .instant_changes()
        .children(reachable(app).map(|server| card::draw(app, state, server)))
        .on_unmount(|app: &mut App, _: &mut Tx| {
            app.part_mut::<State>().dialog = None;
        })
}
