//! Settings' Transcription tab: models, microphone, where dictation runs.
//!
//! [`state`] is what it reads and writes, [`view`] what it draws.

#[cfg(test)]
#[path = "../fixtures/far.rs"]
mod far;
mod state;
mod view;

use rune::{El, Tx};
use ui_base::{App, Part, Place, Value};

pub use view::body;

pub struct DictationSettings;

impl Part for DictationSettings {
    fn id(&self) -> &'static str {
        "dictation-settings"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("transcription")).then(|| {
            rune::col()
                .key("transcription")
                .w_full()
                .on_mount(|app: &mut App, _: &mut Tx| state::show(app))
                .on_unmount(|app: &mut App, _: &mut Tx| state::hide(app))
                .child(view::body(app))
        })
    }

    fn connected(&self, app: &mut App) {
        state::connected(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        state::event(app, name, payload);
    }
}
