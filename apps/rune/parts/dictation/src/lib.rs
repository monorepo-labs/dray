//! The microphone button, and the beam that shows it hears you.
//!
//! Draws the composer's [`Place::ComposerSend`], and the beam behind the page or
//! the chat being dictated in, on [`Place::Backdrop`] and [`Place::ChatBackdrop`].
//! Chats that share one composer have it in that box instead, on [`Place::ComposerGlow`].
//! What a press does, and where the words go, is `ui_dictation::recorder`.

mod control;

use rune::{Chord, El, KeyEvent, Tx};
use serde_json::Value;
use ui_base::kit::{page_beam, page_beam_shaders, voice_beam};
use ui_base::{Action, App, HostCall, Page, Part, Place, Shortcut, View, Work, holiday, pressed};
use ui_dictation::engine;
use ui_dictation::recorder::{self, Recorder};
use ui_splits::groups;

pub struct Dictation;

/// Whether the new task was last told that it is being dictated.
#[derive(Default)]
struct Told(bool);

/// Whether the page's beam has been compiled.
#[derive(Default)]
struct Warm(bool);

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

    /// Dray Island dictates through this app, which holds the microphone.
    fn host(&self, call: HostCall, app: &mut App, _: &mut Tx) -> Option<HostCall> {
        if app.handle().is_none() || !engine::HOSTED.contains(&call.cmd.as_str()) {
            return Some(call);
        }
        engine::spawn(async move {
            if let Some(reply) = engine::answer_host(&call.cmd, &call.args).await {
                call.answer(reply);
            }
        });
        None
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::ComposerSend(composer) => Some(control::draw(app, composer)),
            Place::Backdrop(Page::NewTask) => {
                let voice = app.part::<Recorder>()?.page_beam()?;
                Some(page_beam(
                    app.look(),
                    "dictation/page-beam",
                    voice,
                    false,
                    holiday::horizon(app),
                ))
            }
            // The words land where the recording began, and only there does it glow.
            Place::ChatBackdrop(chat) if !shares_box(app, chat) => {
                let here = chat.map(str::to_string).or_else(|| recorder::composer(app));
                let voice = app.part::<Recorder>()?.page_beam_in(&here)?;
                Some(page_beam(app.look(), "dictation/page-beam", voice, true, [0.0; 2]))
            }
            Place::ComposerGlow(chat) if shares_box(app, chat) => {
                let light = app.part::<Recorder>()?.beam()?;
                Some(voice_beam(app.look(), "dictation/beam", light))
            }
            _ => None,
        }
    }

    fn dictating(&self, app: &App) -> bool {
        recorder::dictating(app)
    }

    /// The composer's box spends Esc before [`Part::key`] could see it.
    fn typing_key(&self, _: Option<&str>, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        escaped(app, key, tx)
    }

    /// Heard, never taken: a draft sent or cleared has used its words.
    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match action {
            Action::Typed(typing) => recorder::draft_written(app, &typing.session, &typing.text),
            Action::Compose { session, text, .. } => recorder::draft_written(app, session, text),
            _ => {}
        }
        false
    }

    /// Dictating into a new task warms its agent, the way typing does.
    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        if matches!(app.nav.page, Page::NewTask | Page::Task) && !std::mem::replace(&mut app.part_mut::<Warm>().0, true)
        {
            tx.prewarm_shaders(page_beam_shaders());
        }
        let on = app.on_screen().is_none() && recorder::dictating(app);
        let told = std::mem::replace(&mut app.part_mut::<Told>().0, on);
        if told != on {
            app.act(Action::Dictating(on), tx);
        }
        false
    }

    /// What the speakers were before a recording muted them is known here alone.
    fn quit(&self, _: &mut App) {
        engine::audio::restore_other_audio();
    }

    fn reloaded(&self, before: &mut App, app: &mut App) {
        recorder::carry(before, app);
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        // A break covers the app too, and nobody would see the microphone open.
        if !ui_breaks::is_due(app) && pressed(app, Shortcut::Dictate, key, tx) {
            recorder::toggle(app, tx);
            return true;
        }
        escaped(app, key, tx)
    }
}

/// Whether `chat` is in a grid, whose panes have one composer between them.
fn shares_box(app: &App, chat: Option<&str>) -> bool {
    chat.is_some_and(|id| groups::active(app).is_some_and(|grid| grid.holds(id)))
}

fn escaped(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let esc = Chord::parse("escape").is_ok_and(|esc| esc.matches_tx(key, tx));
    // A menu over the composer spends the key first.
    esc && app.menu.is_none() && composer_up(app) && recorder::escape(app, tx)
}

/// Esc is the composer's, so it answers only while there is one on screen, or
/// one under Settings, which still listens as in the React app.
fn composer_up(app: &App) -> bool {
    match app.nav.page {
        Page::NewTask => true,
        Page::Task => app.nav.view == View::Chat,
        // The gear's own way in, until it opens Settings over the page.
        Page::Settings => app.on_screen().is_none() || app.nav.view == View::Chat,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use rune::{Key, Mods};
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
        with(&[&Dictation])
    }

    fn with(parts: &'static [&'static dyn Part]) -> App {
        let mut app = App::with_parts(parts);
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
    fn only_a_new_task_hears_that_it_is_dictated_and_once() {
        struct Hears;
        #[derive(Default)]
        struct Heard(Vec<bool>);
        impl Part for Hears {
            fn id(&self) -> &'static str {
                "hears"
            }
            fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
                let Action::Dictating(on) = action else { return false };
                app.part_mut::<Heard>().0.push(*on);
                true
            }
        }
        let mut app = with(&[&Dictation, &Hears]);
        let frames = |app: &mut App| {
            for _ in 0..2 {
                Dictation.frame(0.0, app, &mut Tx::default());
            }
            std::mem::take(&mut app.part_mut::<Heard>().0)
        };
        assert!(frames(&mut app).is_empty());
        mod_d(&mut app);
        assert_eq!(frames(&mut app), [true]);
        esc(&mut app);
        esc(&mut app);
        assert_eq!(frames(&mut app), [false]);
        app.nav.session = Some("a".into());
        app.nav.page = Page::Task;
        mod_d(&mut app);
        assert!(frames(&mut app).is_empty());
    }

    #[test]
    fn only_the_chat_dictated_in_glows() {
        let mut app = app();
        app.nav.page = Page::Task;
        app.nav.session = Some("a".into());
        let glows = |app: &App, chat| Dictation.draw(Place::ChatBackdrop(chat), app).is_some();
        assert!(!glows(&app, Some("a")));
        mod_d(&mut app);
        assert!(glows(&app, Some("a")) && !glows(&app, Some("b")));
        // Its words still land in the first, whichever is open by then.
        app.nav.session = Some("b".into());
        assert!(!glows(&app, Some("b")));
    }

    #[test]
    fn chats_that_share_a_box_have_the_beam_in_it() {
        let mut app = app();
        ui_base::fixture::world(&mut app);
        app.answers(&[("start_transcription", Value::Null)]);
        app.nav.page = Page::Task;
        app.nav.session = Some("idle".into());
        mod_d(&mut app);
        let drawn = |app: &App| {
            let at = |place| Dictation.draw(place, app).is_some();
            [
                at(Place::ChatBackdrop(Some("idle"))),
                at(Place::ComposerGlow(Some("idle"))),
            ]
        };
        assert_eq!(drawn(&app), [true, false]);
        let group = serde_json::json!([{ "id": 1, "columns": [["idle"], ["done"]], "space": null }]);
        app.prefs.set(ui_base::store::split::GROUPS_KEY, group);
        assert_eq!(drawn(&app), [false, true]);
    }

    #[test]
    fn a_chord_the_reader_moved_is_the_one_that_works() {
        let mut app = app();
        let moved = ui_base::Chord {
            key: "m".into(),
            shift: true,
            ..Shortcut::Dictate.default_chord()
        };
        app.set_chord(Shortcut::Dictate, moved);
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
