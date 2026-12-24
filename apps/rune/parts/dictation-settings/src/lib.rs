//! Settings' Transcription tab: models, microphone, language.
//!
//! A stand-in. PARTS.md, "dictation-settings", says what goes here.

use rune::El;
use ui_base::{App, Part, Place, stand_in};

pub struct DictationSettings;

impl Part for DictationSettings {
    fn id(&self) -> &'static str {
        "dictation-settings"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::SettingsTab("transcription")).then(|| stand_in(app.look(), "Transcription"))
    }
}
