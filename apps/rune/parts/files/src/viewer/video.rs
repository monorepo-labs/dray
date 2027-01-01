//! A video, with the controls a browser gives one: play, the time, a bar to
//! drag and mute.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{Color, Cursor, Drag, El, Icon, Key, Phase, PlayerState, SurfaceFit, Tx, col, el, icon, row, text};
use serde_json::json;
use ui_base::icons::lucide;
use ui_base::{App, error_text, type_};
use ui_pictures::{Clip, Player, UNPLAYABLE};

use super::{Body, body_mut, put};

/// Lucide's `volume-2`, which the React app has no use for.
static VOLUME: Icon = Icon::svg(
    "lucide-volume-2",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"></path><path d="M16 9a5 5 0 0 1 0 6"></path><path d="M19.364 18.364a9 9 0 0 0 0-12.728"></path></svg>"##,
);

const BAR: f32 = 40.0;
/// How often the bar moves while one plays.
const TICK: Duration = Duration::from_millis(200);
/// How long one seek may hold up the next: off screen it never says it landed,
/// and one far away on a slow link takes its time.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    at: f64,
    /// Or the keyframe before it, which is quicker to draw as the bar is dragged.
    exact: bool,
}

pub struct Video {
    path: String,
    /// None until its file is open, and once it has failed: its note is all there is to draw.
    player: Option<Player>,
    failed: Option<String>,
    /// Asked the server why it failed, and not yet told.
    asking: bool,
    /// Showed no picture, and another player is being looked for.
    listening: bool,
    started: bool,
    ticking: bool,
    drag: Option<Spot>,
    /// Where it is to go once it is done going somewhere else: Rune's player on
    /// Linux can drop a seek sent on top of another.
    owed: Option<Spot>,
    /// When the last seek was sent.
    sent: Option<Instant>,
    /// It played when the reader sought, so it plays on, past an end the drag touched too.
    plays_on: bool,
    /// As last known, in seconds: a player on Linux forgets it while it seeks.
    length: f64,
}

impl Video {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    pub fn started(&self) -> bool {
        self.started
    }

    /// Whether this is `path`, still playable.
    pub fn plays(&self, path: &str) -> bool {
        self.path == path && self.failed.is_none()
    }

    /// How long it is, or 0 while nothing has said.
    fn length(&self) -> f64 {
        let told = self.player.as_ref().and_then(Player::duration);
        told.filter(|d| d.is_finite() && *d > 0.0).unwrap_or(self.length)
    }

    /// [`Self::length`], kept: asked before each seek, after which the player may not know.
    fn learn(&mut self) -> f64 {
        self.length = self.length();
        self.length
    }
}

/// Opens the video at `at`, on whichever machine it is.
pub fn make(app: &mut App, key: &str, path: &str, at: &str) {
    let video = Video {
        path: at.into(),
        player: None,
        failed: None,
        asking: false,
        listening: false,
        started: false,
        ticking: false,
        drag: None,
        owed: None,
        sent: None,
        plays_on: false,
        length: 0.0,
    };
    put(app, key, path, Body::Video(video));
    let (key, path, of) = (key.to_string(), path.to_string(), at.to_string());
    ui_pictures::clip(app, at, move |app, clip| opened(app, &key, &path, &of, clip));
}

fn opened(app: &mut App, key: &str, path: &str, at: &str, clip: Result<Clip, String>) {
    let waits = |v: &&mut Video| v.path == at && v.player.is_none() && v.failed.is_none();
    if of(app, key, path).filter(waits).is_none() {
        return;
    }
    match clip {
        Ok(clip) => ready(app, key, path, clip.player()),
        Err(e) => ask(app, key, path, e),
    }
}

/// Puts `player` in the tab.
fn ready(app: &mut App, key: &str, path: &str, player: Player) {
    player.set_muted(false);
    if let Some(handle) = app.handle() {
        let (key, path) = (key.to_string(), path.to_string());
        player.set_waker(Arc::new(move || {
            let (key, path) = (key.clone(), path.clone());
            handle.update(move |app, _| check(app, &key, &path));
        }));
    }
    let Some(video) = of(app, key, path) else { return };
    video.player = Some(player);
    check(app, key, path);
}

fn of<'a>(app: &'a mut App, key: &str, path: &str) -> Option<&'a mut Video> {
    match body_mut(app, key, path) {
        Some(Body::Video(video)) => Some(video),
        _ => None,
    }
}

fn check(app: &mut App, key: &str, path: &str) {
    let Some(video) = of(app, key, path).filter(|v| !v.asking && !v.listening) else {
        return;
    };
    let Some(player) = video.player.clone() else { return };
    if ui_pictures::came_to_nothing(&player) {
        video.listening = true;
        return listen(app, key, path, player);
    }
    failing(app, key, path, &player);
}

/// Gives the file to another player, or says why nothing plays it.
fn listen(app: &mut App, key: &str, path: &str, silent: Player) {
    let Some(at) = of(app, key, path).map(|v| v.path.clone()) else {
        return;
    };
    let (key, path, was) = (key.to_string(), path.to_string(), silent.clone());
    ui_pictures::another(app, &at.clone(), &silent, move |app, player| {
        if of(app, &key, &path).is_some_and(|v| v.listening && v.path == at) {
            heard(app, &key, &path, &was, player);
        }
    });
}

/// What came of looking for a player to take over from `was`.
pub fn heard(app: &mut App, key: &str, path: &str, was: &Player, player: Option<Player>) {
    let Some(video) = of(app, key, path) else { return };
    video.listening = false;
    let plays = was.is_playing();
    let Some(player) = player else {
        // Its sound alone would pass for all of it, and it would be looked for again at each change.
        was.pause();
        let why = match was.state() {
            PlayerState::Failed(e) => e,
            _ => "it shows no picture".into(),
        };
        return refuse(app, key, path, &why);
    };
    ready(app, key, path, player);
    if plays {
        toggle(app, key, path);
    }
}

fn failing(app: &mut App, key: &str, path: &str, player: &Player) {
    if let PlayerState::Failed(e) = player.state() {
        refuse(app, key, path, &e);
    }
}

fn refuse(app: &mut App, key: &str, path: &str, why: &str) {
    // The reader is told only that it won't play here, so this is the one place that says why.
    log::warn!("{path} would not play: {why}");
    ask_why(app, key, path);
}

/// The player cannot tell a missing file from a format it lacks, so ask for
/// the file again: a refusal is the reason, and one that still reads is a
/// video this cannot decode.
pub fn ask_why(app: &mut App, key: &str, path: &str) {
    ask(app, key, path, UNPLAYABLE.into());
}

/// [`ask_why`], saying `else_` of one that still reads.
fn ask(app: &mut App, key: &str, path: &str, else_: String) {
    let Some(video) = of(app, key, path).filter(|v| !v.asking) else {
        return;
    };
    video.asking = true;
    let at = video.path.clone();
    let (key, path) = (key.to_string(), path.to_string());
    app.call("read_file", json!({ "path": at }), move |app, reply, _| {
        let Some(video) = of(app, &key, &path).filter(|v| v.asking) else {
            return;
        };
        video.asking = false;
        video.player = None;
        video.failed = Some(match reply {
            Ok(_) => else_,
            Err(e) => error_text(&e),
        });
    });
}

fn toggle(app: &mut App, key: &str, path: &str) {
    let Some(video) = of(app, key, path) else { return };
    let Some(player) = video.player.clone() else { return };
    video.learn();
    video.plays_on = !player.is_playing();
    if player.is_playing() {
        return player.pause();
    }
    video.started = true;
    if player.state() == PlayerState::Ended {
        video.sent = Some(Instant::now());
    }
    player.play();
    tick(app, key, path);
}

/// Draws again while one plays, so the time and the bar move, and while one
/// owes a seek, which it makes.
fn tick(app: &mut App, key: &str, path: &str) {
    let handle = app.handle();
    let Some(video) = of(app, key, path) else { return };
    video.learn();
    let Some(player) = &video.player else { return };
    // Elsewhere the newest seek overtakes the one before.
    let held_up =
        cfg!(target_os = "linux") && player.is_seeking() && video.sent.is_some_and(|sent| sent.elapsed() < PATIENCE);
    if !held_up && let Some(to) = video.owed.take() {
        video.sent = Some(Instant::now());
        let ended = player.state() == PlayerState::Ended;
        if to.exact {
            player.seek(to.at);
        } else {
            player.seek_fast(to.at);
        }
        if ended || (video.plays_on && !player.is_playing()) {
            player.play();
        }
        // GStreamer's pipeline is never told to stop at the end, so a seek back from
        // there would run on. Rune passes a pause on only from a player that plays.
        if ended && !video.plays_on {
            player.pause();
        }
    }
    let goes_on = player.is_playing() || video.owed.is_some();
    let (Some(handle), true, false) = (handle, goes_on, video.ticking) else {
        return;
    };
    video.ticking = true;
    let (key, path) = (key.to_string(), path.to_string());
    std::thread::spawn(move || {
        std::thread::sleep(TICK);
        handle.update(move |app, _| {
            if let Some(video) = of(app, &key, &path) {
                video.ticking = false;
            }
            tick(app, &key, &path);
        });
    });
}

fn seek(app: &mut App, key: &str, path: &str, by: f64) {
    let Some(video) = of(app, key, path) else { return };
    let end = video.learn();
    let Some(player) = &video.player else { return };
    video.plays_on = player.is_playing();
    let from = video.owed.map_or_else(|| player.time(), |to| to.at);
    let at = (from + by).clamp(0.0, end);
    video.owed = Some(Spot { at, exact: true });
    tick(app, key, path);
}

/// Where a press, a move or a letting go at `at` sends it, if that isn't asked already.
fn sought(held: Option<Spot>, phase: Phase, at: f64) -> Option<Spot> {
    let exact = phase != Phase::Move;
    let asked = held.is_some_and(|held| held.at == at && (held.exact || !exact));
    (!asked).then_some(Spot { at, exact })
}

/// `0:07`, or `1:02:07` for a long one.
fn clock(seconds: f64) -> String {
    let all = seconds.max(0.0) as u64;
    let (h, m, s) = (all / 3600, all / 60 % 60, all % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// The video at its own size, or the pane's width where that is less, on black.
pub fn player(key: &str, path: &str, video: &Video, pane: f32) -> El {
    let ground = row().w_full().justify_center().fill(Color::srgb(0x000000));
    let Some(player) = &video.player else { return ground };
    // What a browser gives a video it knows nothing about yet.
    let (w, h) = player.natural_size().unwrap_or((300, 150));
    let (w, h) = (w as f32, h as f32);
    let shown = if pane > 0.0 { w.min(pane) } else { w };
    let (press, keys) = (owned(key, path), owned(key, path));
    let screen = match player.is_audio() {
        true => col(),
        false => player.show(col(), SurfaceFit::Fit),
    };
    ground.child(
        screen
            .key("video")
            .role("group")
            .label(path)
            .size(shown, h * shown / w)
            .focusable(true)
            .no_focus_ring()
            .on_press(move |app: &mut App| toggle(app, &press.0, &press.1))
            .on_key(move |app: &mut App, event, _| {
                match &event.key {
                    Key::Text(t) if t == " " => toggle(app, &keys.0, &keys.1),
                    Key::Left => seek(app, &keys.0, &keys.1, -5.0),
                    Key::Right => seek(app, &keys.0, &keys.1, 5.0),
                    _ => return false,
                }
                true
            })
            .justify_end()
            .child(bar(key, path, video, player, shown)),
    )
}

fn owned(key: &str, path: &str) -> (String, String) {
    (key.into(), path.into())
}

fn bar(key: &str, path: &str, video: &Video, player: &Player, width: f32) -> El {
    let white = Color::srgb(0xffffff);
    let end = video.length();
    let now = video.drag.or(video.owed).map_or_else(|| player.time(), |to| to.at);
    let now = now.clamp(0.0, end);
    let playing = player.is_playing();
    let muted = player.muted();
    let button = |id: &str, name: &str, glyph| {
        row()
            .key(id)
            .role("button")
            .label(name)
            .padding(6.0)
            .cursor(Cursor::Pointer)
            .child(icon(glyph, 16.0).color(white))
    };
    let (play, mute) = (owned(key, path), owned(key, path));
    let play = if playing {
        button("play", "pause", &lucide::PAUSE)
    } else {
        button("play", "play", &lucide::PLAY)
    }
    .on_press(move |app: &mut App| toggle(app, &play.0, &play.1));
    let mute = if muted {
        button("mute", "unmute", &lucide::VOLUME_X)
    } else {
        button("mute", "mute", &VOLUME)
    }
    .on_press(move |app: &mut App| {
        if let Some(player) = of(app, &mute.0, &mute.1).and_then(|v| v.player.clone()) {
            player.set_muted(!player.muted());
        }
    });
    let time = format!("{} / {}", clock(now), clock(end));
    row()
        .w_full()
        .h(BAR)
        .items_center()
        .gap(6.0)
        .px(8.0)
        .fill(Color::srgb(0x000000).alpha(0.6))
        .child(play)
        .child(text(time).font(type_::UI).color(white).nowrap())
        .child(scrub(key, path, now, end, (width - 190.0).max(20.0)))
        .child(mute)
}

fn scrub(key: &str, path: &str, now: f64, end: f64, width: f32) -> El {
    const TALL: f32 = 20.0;
    let white = Color::srgb(0xffffff);
    let done = if end > 0.0 { (now / end) as f32 * width } else { 0.0 };
    let line = |w: f32, ink| {
        el().absolute(0.0, (TALL - 4.0) / 2.0)
            .size(w, 4.0)
            .radius(2.0)
            .fill(ink)
    };
    let at = owned(key, path);
    el().key("scrub")
        .role("slider")
        .label("video time scrubber")
        .range_value(now, 0.0, end.max(1e-6))
        .size(width, TALL)
        .cursor(Cursor::Pointer)
        .child(line(width, white.alpha(0.3)))
        .child(line(done, white))
        .on_drag(move |app: &mut App, event: &mut Drag, tx: &mut Tx| {
            let Some(video) = of(app, &at.0, &at.1) else { return };
            let to = f64::from((event.x / width).clamp(0.0, 1.0)) * video.learn();
            tx.instant();
            if event.phase == Phase::Down {
                video.plays_on = video.player.as_ref().is_some_and(Player::is_playing);
            }
            // Held still while it plays, it has gone on from where it was pressed.
            let gone_on =
                |p: &Player| matches!(p.state(), PlayerState::Playing | PlayerState::Ended) && !p.is_seeking();
            let gone_on = video.owed.is_none() && video.player.as_ref().is_some_and(gone_on);
            let held = video.drag.filter(|_| event.phase != Phase::Up || !gone_on);
            if let Some(to) = sought(held, event.phase, to) {
                video.owed = Some(to);
                video.drag = Some(to);
            }
            if event.phase == Phase::Up {
                video.drag = None;
            }
            tick(app, &at.0, &at.1);
        })
}

#[cfg(test)]
mod tests {
    use super::{Spot, clock, sought};
    use rune::Phase;

    #[test]
    fn a_click_seeks_once_and_a_drag_lands_exactly_where_it_is_let_go() {
        let spot = |at, exact| Some(Spot { at, exact });
        assert_eq!(sought(None, Phase::Down, 8.0), spot(8.0, true));
        assert_eq!(sought(spot(8.0, true), Phase::Move, 8.0), None);
        assert_eq!(sought(spot(8.0, true), Phase::Up, 8.0), None);
        assert_eq!(sought(spot(8.0, true), Phase::Move, 5.0), spot(5.0, false));
        assert_eq!(sought(spot(5.0, false), Phase::Move, 5.0), None);
        assert_eq!(sought(spot(5.0, false), Phase::Up, 5.0), spot(5.0, true));
        assert_eq!(sought(spot(5.0, false), Phase::Up, 2.0), spot(2.0, true));
    }

    #[test]
    fn a_clock_reads_as_a_browsers_does() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(67.9), "1:07");
        assert_eq!(clock(3727.0), "1:02:07");
    }
}
