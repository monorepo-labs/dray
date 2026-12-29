//! A project's base: its setup, building it, the log.
//!
//! The lower half of `SandboxesSettings.tsx`, with the pieces of
//! `CloudSettings.tsx` it uses. The `sandboxes` part draws the accounts and asks
//! for [`Place::SandboxSize`] and [`Place::SandboxBases`] in each one's block;
//! the setup page takes the whole tab, so this part sits above that one in the
//! registry. `page` and `state` are public for the snapshot scenes alone.

mod dialogs;
mod model;
pub mod page;
mod rows;
mod section;
mod setup;
pub mod state;

use rune::{El, Tx};
use ui_base::{Action, App, Part, Place, Value};

pub use section::repo_dialog_key;

pub struct SandboxBases;

impl Part for SandboxBases {
    fn id(&self) -> &'static str {
        "sandbox-bases"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::SettingsTab("sandboxes") => setup::draw(app),
            Place::SandboxSize(account) => section::size_row(app, account),
            Place::SandboxBases(account) => Some(section::draw(app, account)),
            _ => None,
        }
    }

    fn connected(&self, app: &mut App) {
        state::reconnected(app);
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        if name == "boat_bases_changed" {
            let from = app.machines.from().to_string();
            state::changed(app, &from);
        }
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        if let Action::SandboxChanged(account) = action {
            state::read(app, account);
        }
        false
    }
}
