//! The microphone button, and the beam that shows it hears you.
//!
//! Draws the composer's [`Place::ComposerSend`] and [`Place::ComposerGlow`].
//! What a press does, and where the words go, is `ui_dictation::recorder`.

mod control;

use rune::{Chord, El, KeyEvent, Tx};
use serde_json::Value;
use ui_base::kit::voice_beam;
use ui_base::{App, Page, Part, Place, Shortcut, View, Work, pressed};
use ui_dictation::recorder::{self, Recorder};
use ui_dictation::{engine, settings};

pub struct Dictation;

impl Part for Dictation {
    fn id(&self) -> &'static str {
        "dictation"
    }

    fn init(&self, app: &mut App) {
        ui_dictation::start(app);
    }

    /// Settings' Transcription tab asks for these as it would ask a server.
    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
        // A snapshot or a test touches nothing of this machine's.
        app.handle()?;
        engine::work(cmd, args)
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::ComposerSend(composer) => Some(control::draw(app, composer)),
            Place::ComposerGlow(_) => {
                let light = app.part::<Recorder>()?.beam()?;
                Some(voice_beam(app.look(), "dictation/beam", light))
            }
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        settings::event(app, name, payload, tx);
    }

    /// What the speakers were before a recording muted them is known here alone.
    fn quit(&self, _: &mut App) {
        engine::audio::restore_other_audio();
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        // A break covers the app too, and nobody would see the microphone open.
        if !ui_breaks::is_due(app) && pressed(app, Shortcut::Dictate, key, tx) {
            recorder::toggle(app, tx);
            return true;
        }
        let esc = Chord::parse("escape").is_ok_and(|esc| esc.matches_tx(key, tx));
        // A menu over the composer spends the key first.
        esc && app.menu.is_none() && composer_up(app) && recorder::escape(app, tx)
    }
}

/// Esc is the composer's, so it answers only while there is one on screen, or
/// one under Settings, which still listens as in the React app.
fn composer_up(app: &App) -> bool {
    match app.nav.page {
        Page::NewTask => true,
        Page::Task => app.nav.view == View::Chat,
        // The gear's own way in, until it opens Settings over the page.
        Page::Settings => app.composer().is_none() || app.nav.view == View::Chat,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use rune::{Key, Mods};
    use serde_json::json;
    use ui_dictation::recorder::Phase;

    use super::*;

    fn press(app: &mut App, key: Key, shift: bool) -> bool {
        let mods = Mods {
            cmd: matches!(key, Key::Command(_)),
            shift,
            ..Mods::default()
        };
        Dictation.key(&KeyEvent { key, mods }, app, &mut Tx::default())
    }

    fn mod_d(app: &mut App) -> bool {
        press(app, Key::Command('d'), false)
    }

    fn esc(app: &mut App) -> bool {
        press(app, Key::Escape, false)
    }

    fn app() -> App {
        let mut app = App::with_parts(&[&Dictation]);
        app.answers(&[
            ("start_transcription", Value::Null),
            ("cancel_transcription", Value::Null),
        ]);
        app
    }

    fn phase(app: &App) -> Phase {
        app.part::<Recorder>().map_or(Phase::Idle, |r| r.phase)
    }

    #[test]
    fn the_chord_dictates_everywhere_but_over_settings_and_a_break() {
        let mut app = app();
        app.nav.settings = Some("about");
        assert!(!mod_d(&mut app));
        app.nav.settings = None;
        ui_breaks::set_due(&mut app, true);
        assert!(!mod_d(&mut app));
        ui_breaks::set_due(&mut app, false);
        app.nav.page = Page::Issues;
        assert!(mod_d(&mut app));
        assert_eq!(phase(&app), Phase::Recording);
    }

    #[test]
    fn a_chord_the_reader_moved_is_the_one_that_works() {
        let mut app = app();
        app.prefs.set("ade.shortcuts", json!({ "dictate": "mod+shift+m" }));
        assert!(!mod_d(&mut app));
        assert!(press(&mut app, Key::Command('m'), true));
    }

    #[test]
    fn esc_is_the_recorders_only_while_it_records_under_a_composer() {
        let mut app = app();
        assert!(!esc(&mut app));
        mod_d(&mut app);
        app.nav.page = Page::Issues;
        assert!(!esc(&mut app));
        app.nav.session = Some("a".into());
        app.nav.page = Page::Settings;
        app.nav.view = View::Files;
        assert!(!esc(&mut app));
        app.nav.page = Page::Task;
        assert!(!esc(&mut app));
        app.nav.view = View::Chat;
        app.menu = Some(ui_base::OpenMenu {
            id: "model".into(),
            at: ui_base::kit::At::Point(0.0, 0.0),
            sub: None,
        });
        assert!(!esc(&mut app));
        app.menu = None;
        app.nav.settings = Some("about");
        assert!(esc(&mut app) && phase(&app) == Phase::Recording);
        assert!(esc(&mut app) && phase(&app) == Phase::Idle);
    }
}
