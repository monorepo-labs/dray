//! Experiments, each off until turned on: the Feed, which `App::turn_feed` keeps,
//! and the island's two where there is an island. Those are the island's own
//! preferences, written as Island's rows are, and its voice model is fetched
//! from here, since the island never downloads on its own.

mod pictures;
mod tab;
mod voices;

use std::time::Duration;

use rune::{AudioClip, AudioClipPlayer};
use serde::Deserialize;
pub use tab::draw;
use ui_base::{App, error_text, json};
pub use voices::{Accent, Gender};
use voices::{Voice, voice};

use crate::island::{self, pref, save, tell};

const VOICE: &str = "island.voice";
const BUBBLES: &str = "island.bubbles";
const PICKED: &str = "island.phononVoice";

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Missing,
    Downloading,
    Ready,
    Failed,
}

/// The voice model on disk, as the island tells it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Model {
    pub state: State,
    pub done: f64,
    pub total: f64,
}

#[derive(Default)]
pub struct Labs {
    pub model: Option<Model>,
    /// The delete dialog is up.
    pub asking: bool,
    /// Which voices the menu lists.
    pub shown: Option<(Accent, Gender)>,
    visit: u64,
    /// How many times the model was asked for. A read out while the reader asks
    /// again still carries the last failure, and would switch the retry off.
    asks: u64,
    /// A download asked for and not yet begun: read before it has, the model
    /// still says it failed.
    starting: bool,
    /// The newest sample asked for, and the one playing.
    sample: u64,
    playing: Option<AudioClipPlayer>,
}

/// The page came on screen. What it knew of the model is asked afresh, so a
/// download still running is watched again.
pub fn arrive(app: &mut App) {
    let my = app.part_mut::<Labs>();
    my.visit += 1;
    my.model = None;
    if ui_settings_rows::HAS_ISLAND {
        island::read(app);
        read_model(app);
    }
}

/// The page left. A sample plays on, as it does in React.
pub fn leave(app: &mut App) {
    let my = app.part_mut::<Labs>();
    my.visit += 1;
    my.asking = false;
}

fn read_model(app: &mut App) {
    let my = app.part_mut::<Labs>();
    if my.starting {
        return;
    }
    let mine = my.asks;
    app.call("island_voice_model", json!({}), move |app, reply, tx| {
        if app.part_mut::<Labs>().asks != mine {
            return;
        }
        if let Some(model) = reply.ok().and_then(|r| serde_json::from_value::<Model>(r).ok()) {
            let running = |m: Model| m.state == State::Downloading;
            // Nothing the reader did caused this, so Rune would move the bar at once.
            if running(model) && app.part_mut::<Labs>().model.is_some_and(running) {
                tx.animated();
            }
            set_model(app, model);
        }
    });
}

/// Takes the model's news, and asks again every second while it downloads.
fn set_model(app: &mut App, model: Model) {
    let my = app.part_mut::<Labs>();
    let was = my.model.replace(model);
    // Off again, so turning it on is the retry.
    if model.state == State::Failed && was != Some(model) {
        save(app, VOICE, "off");
    }
    let downloading = |m: Option<Model>| m.is_some_and(|m| m.state == State::Downloading);
    if downloading(was) != downloading(Some(model)) {
        read_model(app);
        if downloading(Some(model)) {
            let visit = app.part_mut::<Labs>().visit;
            watch(app, visit);
        }
    }
}

fn watch(app: &mut App, visit: u64) {
    app.after(Duration::from_secs(1), move |app, _| {
        let my = app.part_mut::<Labs>();
        if my.visit == visit && my.model.is_some_and(|m| m.state == State::Downloading) {
            read_model(app);
            watch(app, visit);
        }
    });
}

fn set_voice(app: &mut App, on: bool) {
    save(app, VOICE, if on { "on" } else { "off" });
    let model = app.part_mut::<Labs>().model;
    if !on || model.is_some_and(|m| m.state == State::Downloading) {
        return;
    }
    app.part_mut::<Labs>().asks += 1;
    // Asked fresh: the model may have gone since this page read it.
    app.call("island_voice_model", json!({}), |app, reply, _| {
        let Some(model) = reply.ok().and_then(|r| serde_json::from_value::<Model>(r).ok()) else {
            return;
        };
        match model.state {
            State::Ready => set_model(app, model),
            _ => download(app),
        }
    });
}

fn download(app: &mut App) {
    let my = app.part_mut::<Labs>();
    my.model = Some(Model {
        state: State::Downloading,
        done: 0.0,
        total: my.model.map_or(0.0, |m| m.total),
    });
    my.starting = true;
    let visit = my.visit;
    app.call("download_island_voice_model", json!({}), move |app, reply, _| {
        if let Err(e) = reply {
            log::warn!("[island] download_island_voice_model: {}", error_text(&e));
        }
        app.part_mut::<Labs>().starting = false;
        read_model(app);
        watch(app, visit);
    });
}

fn delete_model(app: &mut App) {
    let my = app.part_mut::<Labs>();
    my.asking = false;
    if let Some(model) = &mut my.model {
        model.state = State::Missing;
        model.done = 0.0;
    }
    island::keep(app, VOICE, "off");
    tell(app, "delete_island_voice_model", json!({}));
}

/// The voice replies are read in.
fn picked(app: &App) -> &'static Voice {
    voice(pref(app, PICKED))
}

fn pick(app: &mut App, voice: &'static Voice) {
    save(app, PICKED, voice.id);
    play_sample(app, voice);
}

/// Plays a voice's sample, cutting off the one before.
fn play_sample(app: &mut App, voice: &'static Voice) {
    let handle = app.handle();
    let my = app.part_mut::<Labs>();
    my.playing = None;
    my.sample += 1;
    let (mine, Some(handle)) = (my.sample, handle) else {
        return;
    };
    std::thread::spawn(move || {
        let clip = AudioClip::decode(voice.sample.to_vec()).map_err(|e| e.to_string());
        // Here too, since it can wait on the sound device.
        let player = clip.and_then(|clip| AudioClipPlayer::open(clip).map_err(|e| e.to_string()));
        handle.update(move |app, _| {
            let my = app.part_mut::<Labs>();
            if my.sample != mine {
                return;
            }
            match player {
                Ok(player) => {
                    player.play();
                    my.playing = Some(player);
                }
                Err(e) => log::warn!("could not play {}: {e}", voice.name),
            }
        });
    });
}

/// Bytes as "118 MB" or "1.3 GB". A half rounds up, as JavaScript's does.
fn size(bytes: f64) -> String {
    if bytes >= 1e9 {
        format!("{:.1} GB", (bytes / 1e8).round() / 10.0)
    } else {
        format!("{} MB", (bytes / 1e6).round())
    }
}

#[cfg(test)]
mod tests {
    use ui_base::{Part, Value, Work};

    use super::*;

    fn app(state: &str) -> App {
        let mut app = App::bare();
        let model = json!({ "state": state, "done": 5, "total": 10 });
        app.answers(&[
            ("island_voice_model", model),
            ("island_prefs", json!({ "island.voice": "on" })),
        ]);
        app
    }

    fn state(app: &App) -> State {
        app.part::<Labs>().unwrap().model.unwrap().state
    }

    #[test]
    fn sizes_read_as_react_writes_them() {
        assert_eq!(size(118e6), "118 MB");
        assert_eq!(size(0.0), "0 MB");
        assert_eq!(size(1.25e9), "1.3 GB");
    }

    #[test]
    fn the_feeds_card_turns_it_on_and_off() {
        let mut app = App::with_parts(&[]);
        app.nav.settings = Some("labs");
        app.stage((640.0, 640.0), draw);
        let mut rt = ui_base::snapshot::runtime(app, (640.0, 640.0));
        rt.frame(1.0 / 60.0);
        for on in [true, false] {
            rt.click("labs/feed");
            rt.frame(1.0 / 60.0);
            assert_eq!((rt.state.feed_on(), rt.state.nav.settings), (on, Some("labs")));
        }
    }

    #[test]
    fn a_failed_download_turns_the_voice_off_so_on_is_the_retry() {
        let mut app = app("failed");
        arrive(&mut app);
        assert_eq!(state(&app), State::Failed);
        assert_eq!(pref(&app, VOICE), Some("off"));
    }

    #[test]
    fn coming_back_asks_about_the_model_again() {
        let mut app = app("downloading");
        arrive(&mut app);
        assert_eq!(state(&app), State::Downloading);
        leave(&mut app);
        app.answers(&[]);
        arrive(&mut app);
        assert_eq!(app.part::<Labs>().unwrap().model, None);
    }

    #[test]
    fn turning_it_on_downloads_only_what_is_not_there() {
        let mut ready = app("ready");
        set_voice(&mut ready, true);
        assert_eq!(state(&ready), State::Ready);
        let mut fetching = app("downloading");
        set_voice(&mut fetching, true);
        assert_eq!(fetching.part::<Labs>().unwrap().model.unwrap().done, 5.0);
        assert_eq!(pref(&fetching, VOICE), Some("on"));
    }

    /// A model that reads as failed until its download begins, as the real one does.
    #[derive(Default)]
    struct Began(bool);
    struct Models;

    impl Part for Models {
        fn id(&self) -> &'static str {
            "models"
        }

        fn answer(&self, cmd: &str, _: &Value, app: &mut App) -> Option<Work> {
            let began = &mut app.part_mut::<Began>().0;
            let reply = match cmd {
                "island_voice_model" => {
                    json!({ "state": if *began { "downloading" } else { "failed" }, "done": 0, "total": 10 })
                }
                "download_island_voice_model" => {
                    *began = true;
                    json!(null)
                }
                _ => return None,
            };
            Some(Box::new(move || Ok(reply)))
        }
    }

    #[test]
    fn a_retry_is_not_undone_by_the_failure_before_it() {
        let mut app = App::with_parts(&[&Models]);
        arrive(&mut app);
        assert_eq!((state(&app), pref(&app, VOICE)), (State::Failed, Some("off")));
        set_voice(&mut app, true);
        assert_eq!((state(&app), pref(&app, VOICE)), (State::Downloading, Some("on")));
    }

    /// The reader turns the voice on while the page's own read is out.
    struct AskedMeanwhile;

    impl Part for AskedMeanwhile {
        fn id(&self) -> &'static str {
            "asked-meanwhile"
        }

        fn answer(&self, cmd: &str, _: &Value, app: &mut App) -> Option<Work> {
            (cmd == "island_voice_model").then(|| {
                app.part_mut::<Labs>().asks += 1;
                Box::new(|| Ok(json!({ "state": "failed", "done": 0, "total": 10 }))) as Work
            })
        }
    }

    #[test]
    fn a_read_out_as_the_switch_goes_on_cant_put_it_off() {
        let mut app = App::with_parts(&[&AskedMeanwhile]);
        island::keep(&mut app, VOICE, "on");
        arrive(&mut app);
        assert_eq!(app.part::<Labs>().unwrap().model, None);
        assert_eq!(pref(&app, VOICE), Some("on"));
    }

    #[test]
    fn deleting_the_model_turns_the_voice_off() {
        let mut app = app("ready");
        arrive(&mut app);
        assert_eq!(pref(&app, VOICE), Some("on"));
        delete_model(&mut app);
        assert_eq!(state(&app), State::Missing);
        assert_eq!(pref(&app, VOICE), Some("off"));
    }
}
