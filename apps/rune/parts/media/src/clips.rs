//! Every recording on screen, by the player it is in: asked for, loaded, playing.

use std::collections::HashMap;
use std::time::Duration;

use rune::PlayerState;
use ui_base::{App, json};

use crate::film::{self, Player};
use crate::{Spot, State, state};

/// How often the bar's time moves, as WebKit's `timeupdate` does.
const TICK: Duration = Duration::from_millis(250);
/// Players off screen kept for a reader who scrolls back. The rest are made again.
const KEPT: usize = 24;

#[derive(Default)]
pub struct Clips {
    held: HashMap<String, Held>,
    /// Paths `read_file` let through, with the file each names.
    admitted: HashMap<String, String>,
    drawn: u64,
    ticking: bool,
    /// The player whose seek bar has the keyboard. It keeps the arrows.
    pub seeking: Option<String>,
}

struct Held {
    clip: Clip,
    /// When it last came on screen, by count.
    drawn: u64,
    /// Whether it is there now. A list lets go of the rows scrolled away.
    shown: bool,
    src: String,
    /// The chat it is in. React drops a chat's players when another opens.
    spot: Spot,
    /// Played or sought. Until then a player tells its poster's time, which is not quite 0.
    begun: bool,
    /// Its length in seconds, kept because GStreamer can forget it on the first seek.
    length: f64,
}

#[derive(Clone)]
pub enum Clip {
    Asking,
    /// Not a video, or not one this reader may have. Asked again next time it is drawn.
    Refused,
    Ready(Player),
}

impl Clips {
    pub fn get(&self, key: &str) -> Option<&Clip> {
        self.held.get(key).map(|h| &h.clip)
    }

    /// The player under `key`, unless its file turned out to hold no video.
    pub fn player(&self, key: &str) -> Option<&Player> {
        match self.get(key)? {
            clip if broken(clip) => None,
            Clip::Ready(player) => Some(player),
            _ => None,
        }
    }

    /// Whether `src` was tried and is no recording this reader can watch.
    pub fn broken(&self, src: &str) -> bool {
        self.held.values().any(|h| h.src == src && broken(&h.clip))
    }

    /// Where it is and how long it is, in seconds.
    pub fn times(&self, key: &str) -> (f64, f64) {
        let (Some(held), Some(player)) = (self.held.get(key), self.player(key)) else {
            return (0.0, 0.0);
        };
        let at = if held.begun { player.time() } else { 0.0 };
        (at, known(player).unwrap_or(held.length))
    }

    /// Writes down the lengths that have come in.
    pub fn learn(&mut self) {
        for held in self.held.values_mut() {
            if let Clip::Ready(player) = &held.clip
                && let Some(length) = known(player)
            {
                held.length = length;
            }
        }
    }

    /// Stops it and lets it go.
    pub fn drop_clip(&mut self, key: &str) {
        self.held.remove(key);
    }

    fn put(&mut self, key: &str, clip: Clip) {
        if let Some(held) = self.held.get_mut(key) {
            held.clip = clip;
        }
    }

    /// Asks the server again for a file that would not play: one that restarted
    /// has forgotten which videos it opened.
    fn doubt(&mut self, key: &str) {
        if let Some(held) = self.held.get(key).filter(|h| broken(&h.clip)) {
            self.admitted.remove(&held.src);
        }
    }

    fn trim(&mut self) {
        while self.held.values().filter(|h| !h.shown).count() > KEPT {
            let playing = |h: &Held| matches!(&h.clip, Clip::Ready(p) if p.is_playing());
            let oldest = self
                .held
                .iter()
                .filter(|(_, h)| !h.shown && !playing(h))
                .min_by_key(|(_, h)| h.drawn);
            let Some(key) = oldest.map(|(key, _)| key.clone()) else {
                return;
            };
            self.held.remove(&key);
        }
    }
}

fn broken(clip: &Clip) -> bool {
    match clip {
        Clip::Asking => false,
        Clip::Refused => true,
        Clip::Ready(player) => matches!(player.state(), PlayerState::Failed(_)),
    }
}

fn known(player: &Player) -> Option<f64> {
    player.duration().filter(|d| d.is_finite() && *d > 0.0)
}

/// Where `dray browser record` and `dray video add` write (`RECORDING` in
/// `lib/mediaPath.ts`): `…/browser(-dev)?/recordings/<session>/<name>.mp4`.
pub fn is_recording(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    let (Some(name), Some(session), Some("recordings"), Some("browser" | "browser-dev"), Some(_)) =
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    name.len() > ".mp4".len() && name.ends_with(".mp4") && !session.is_empty()
}

fn is_url(src: &str) -> bool {
    src.starts_with("http://") || src.starts_with("https://")
}

/// Loads `src` for the player under `key`, which has just come on screen. A
/// recording plays straight away; `read_file` answers for any other path.
pub fn mount(app: &mut App, key: &str, src: &str) {
    let spot = Spot::now(app);
    let clips = &mut app.part_mut::<State>().clips;
    clips.drawn += 1;
    let drawn = clips.drawn;
    clips.doubt(key);
    if let Some(held) = clips.held.get_mut(key) {
        held.drawn = drawn;
        held.shown = true;
        if !broken(&held.clip) {
            return;
        }
    }
    let held = Held {
        clip: Clip::Asking,
        drawn,
        shown: true,
        src: src.into(),
        spot,
        begun: false,
        length: 0.0,
    };
    clips.held.insert(key.into(), held);
    clips.trim();
    if is_recording(src) || is_url(src) {
        return start(app, key, src);
    }
    if let Some(real) = clips.admitted.get(src).cloned() {
        return start(app, key, &real);
    }
    let (key, src) = (key.to_string(), src.to_string());
    app.call("read_file", json!({ "path": src }), move |app, reply, _| {
        let body = reply.unwrap_or_default();
        match body["path"].as_str().filter(|_| body["kind"] == "video") {
            Some(real) => {
                app.part_mut::<State>().clips.admitted.insert(src, real.into());
                start(app, &key, real);
            }
            None => app.part_mut::<State>().clips.put(&key, Clip::Refused),
        }
    });
}

fn start(app: &mut App, key: &str, path: &str) {
    let key = key.to_string();
    ui_pictures::clip(app, path, move |app, clip| {
        // Let go of meanwhile, or let go of and started again.
        if !matches!(state(app).clips.get(&key), Some(Clip::Asking)) {
            return;
        }
        let clip = clip.map_or(Clip::Refused, |clip| {
            let player = film::open(clip);
            player.set_muted(false);
            player.set_waker(crate::waker(app));
            Clip::Ready(player)
        });
        app.part_mut::<State>().clips.put(&key, clip);
    });
}

/// It left the screen: with its chat for good, by scrolling only until it is wanted again.
pub fn hide(app: &mut App, key: &str) {
    let here = state(app).clips.held.get(key).is_none_or(|h| h.spot.still(app));
    let clips = &mut app.part_mut::<State>().clips;
    clips.doubt(key);
    let held = &mut clips.held;
    if !here {
        held.remove(key);
    } else if let Some(held) = held.get_mut(key) {
        held.shown = false;
    }
}

/// Plays or pauses it. At its end it plays from the start.
pub fn toggle(app: &mut App, key: &str) {
    let Some(player) = app.part_mut::<State>().clips.player(key).cloned() else {
        return;
    };
    begin(app, key);
    if player.is_playing() {
        player.pause();
    } else {
        player.play();
        watch(app);
    }
}

/// Moves it to `at` seconds.
pub fn seek(app: &mut App, key: &str, at: f64) {
    begin(app, key);
    if let Some(player) = app.part_mut::<State>().clips.player(key) {
        // GStreamer's pipeline is never told to stop at the end, so a seek back from
        // there would run on, and Rune drops a pause of a player that has ended.
        if player.state() == PlayerState::Ended {
            player.play();
            player.pause();
        }
        player.seek(at);
    }
}

fn begin(app: &mut App, key: &str) {
    let clips = &mut app.part_mut::<State>().clips;
    clips.learn();
    if let Some(held) = clips.held.get_mut(key) {
        held.begun = true;
    }
}

/// Moves the bar while anything plays, on one thread however many do.
fn watch(app: &mut App) {
    let Some(handle) = app.handle() else { return };
    if std::mem::replace(&mut app.part_mut::<State>().clips.ticking, true) {
        return;
    }
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TICK);
            let (more, asked) = std::sync::mpsc::channel();
            handle.update(move |app, _| {
                let _ = more.send(tick(app));
            });
            if !asked.recv().unwrap_or(false) {
                return;
            }
        }
    });
}

/// Stops what the reader has left behind, and says whether anything still plays.
fn tick(app: &mut App) -> bool {
    let gone: Vec<_> = state(app)
        .clips
        .held
        .iter()
        .filter(|(_, h)| !h.spot.still(app))
        .map(|(key, _)| key.clone())
        .collect();
    let clips = &mut app.part_mut::<State>().clips;
    for key in gone {
        clips.held.remove(&key);
    }
    clips.ticking = clips
        .held
        .values()
        .any(|h| matches!(&h.clip, Clip::Ready(p) if p.is_playing()));
    clips.ticking
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_an_mp4_two_levels_under_recordings() {
        assert!(is_recording("/home/a/.dray/browser/recordings/s1/flow.mp4"));
        assert!(is_recording("/home/a/.dray/browser-dev/recordings/s1/flow.mp4"));
        assert!(is_recording("/browser/recordings/s1/flow.mp4"));
        for not in [
            "/home/a/.dray/browser/recordings/flow.mp4",
            "/home/a/.dray/browser/recordings/s1/x/flow.mp4",
            "/home/a/.dray/browser/recordings/s1/flow.webm",
            "/home/a/.dray/browser/recordings/s1/.mp4",
            "/home/a/.dray/other/recordings/s1/flow.mp4",
            "browser/recordings/s1/flow.mp4",
            "/tmp/flow.mp4",
        ] {
            assert!(!is_recording(not), "{not}");
        }
    }
}
