//! Every recording of the chat, by the player it is in: asked for, loaded, playing.
//!
//! A player holds a decoded frame, 8 MB of a 1080p one, for as long as it lives.
//! So only those on screen and a little around it have one: the rest are put to
//! rest on a still of the frame they were on ([`Rested`]) and open again as they
//! come back. A chat that is left takes all of its own with it ([`settle`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rune::{El, PlayerState, SurfaceFit, el};
use ui_base::{App, Value, error_text, json};
use ui_pictures::{Rested, UNPLAYABLE};

use crate::film::{self, Player};
use crate::player::TALLEST;
use crate::{Spot, State, state};

/// How often the bar's time moves, as WebKit's `timeupdate` does.
const TICK: Duration = Duration::from_millis(250);
/// How far off screen a player stays open, in heights of the window: enough to
/// open one ahead of a scroll, and to rest none for a small one.
const AROUND: f32 = 0.5;
/// Players off screen that no still can be made of, kept so that scrolling back
/// shows them at once: a frame Linux decoded on the graphics card.
const KEPT: usize = 4;
/// Recordings scrolled past before their first frame that get their still at one
/// time. The rest wait for their turn, or a flick past forty would open forty.
const LATE: usize = 6;
/// Stills are made for a display of two pixels a point at most, times the zoom.
const SHARPEST: f32 = 2.0;

#[derive(Default)]
pub struct Clips {
    held: HashMap<String, Held>,
    /// Paths `read_file` let through, with the file each names.
    admitted: HashMap<String, String>,
    drawn: u64,
    ticking: bool,
    /// How high the window was in the last frame.
    window: f32,
    /// The player whose seek bar has the keyboard. It keeps the arrows.
    pub seeking: Option<String>,
}

struct Held {
    clip: Clip,
    /// When it last came on screen, by count.
    drawn: u64,
    /// Whether it is on the page. A list lets go of the rows scrolled away.
    shown: bool,
    /// Whether it is on screen, or [`AROUND`] it.
    near: bool,
    /// Whether it ever was. A long message has all of its own on the page at once.
    seen: bool,
    src: String,
    /// The chat it is in. React drops a chat's players when another opens.
    spot: Spot,
    /// Played or sought. Until then a player tells its poster's time, which is not quite 0.
    begun: bool,
    /// Where it was when its player was let go, and whether that was its end.
    at: f64,
    ended: bool,
    /// Pressed before its player was open.
    plays: bool,
    /// Its length in seconds, kept because GStreamer can forget it on the first seek.
    length: f64,
    /// Its file holds no picture, so its player is of sound: there is no frame to
    /// wait for, and none to keep a still of.
    sound: bool,
    /// Dray's player has it, as the system's can't.
    own: bool,
    /// Its box has been on the page.
    boxed: bool,
    /// Its picture's own size, once known.
    natural: Option<(u32, u32)>,
    /// What stands in for it while it has no player with a frame.
    still: Option<Rested>,
    /// One is being made. Its player stays until then.
    resting: bool,
    /// None could be made.
    unreadable: bool,
    /// Its player is being asked for its first frame, till this is dropped.
    bringing: Option<Arc<()>>,
    /// Its player would not open again, so the still stands till it is asked for anew.
    lost: bool,
    /// Why it was refused, where that is not its format.
    why: Option<String>,
    /// Its column's box, as last laid out.
    rect: Option<[f32; 4]>,
    room: Room,
}

/// Where a picture is drawn.
#[derive(Clone, Copy)]
struct Room {
    /// The most room it is given, and how sharp the display is.
    most: (f32, f32),
    scale: f32,
    /// A thumbnail this many points square, which needs a player only until it
    /// has a still.
    thumb: Option<f32>,
}

impl Room {
    /// Till it is laid out, which one flicked past may never be.
    fn new(thumb: Option<f32>) -> Room {
        Room {
            most: (f32::INFINITY, TALLEST),
            scale: SHARPEST,
            thumb,
        }
    }

    /// The pixels one of size `natural` takes there, and never more than it has.
    fn pixels(self, natural: (u32, u32)) -> (u32, u32) {
        let (w, h) = (natural.0 as f32, natural.1 as f32);
        let k = match self.thumb {
            Some(side) => side * self.scale / w.min(h),
            None => (self.most.0 / w).min(self.most.1 / h) * self.scale,
        };
        let px = |n: f32| (n * k.min(1.0)).round().max(1.0) as u32;
        (px(w), px(h))
    }
}

#[derive(Clone)]
pub enum Clip {
    Asking,
    /// Not a video, or not one this reader may have. Asked again next time it is drawn.
    Refused,
    /// A video, at this path, with no player.
    Resting(String),
    Opening,
    Ready(Player, String),
    /// Its player showed no picture, and another is being looked for.
    Looking,
}

/// What there is to draw of a recording.
pub struct View<'a> {
    pub natural: Option<(u32, u32)>,
    pub player: Option<&'a Player>,
    pub still: Option<&'a Rested>,
    pub sound: bool,
}

impl View<'_> {
    /// `e`, its corners rounded, with its picture in it: its player's, over the still till that has one.
    pub fn on(&self, e: El, fit: SurfaceFit, corner: f32) -> El {
        let e = e.radius(corner);
        let e = match self.still {
            Some(still) => still.on(e, fit, corner),
            None => e,
        };
        match (self.player.filter(|_| !self.sound), self.still) {
            (Some(player), None) => film::show(e, player, fit),
            (Some(player), Some(_)) => {
                let over = el().absolute(0.0, 0.0).w_full().h_full().radius(corner);
                e.child(film::show(over, player, fit))
            }
            (None, _) => e,
        }
    }
}

impl Held {
    fn player(&self) -> Option<&Player> {
        match &self.clip {
            Clip::Ready(player, _) if !broken(&self.clip) => Some(player),
            _ => None,
        }
    }

    /// Whether there is anything to draw of it. One whose file is asked about keeps
    /// the box it had, and gets none if it had none: it may turn out not to play.
    fn draws(&self) -> bool {
        match self.clip {
            Clip::Asking => false,
            Clip::Looking => self.boxed,
            _ => !broken(&self.clip),
        }
    }

    /// Writes down what its player has come to know.
    fn learn(&mut self) {
        let Some(player) = self.player() else { return };
        let (length, natural) = (known(player), player.natural_size());
        self.length = length.unwrap_or(self.length);
        self.natural = natural.or(self.natural);
    }

    /// Lets its player go, remembering where it was.
    fn close(&mut self) {
        self.learn();
        let Clip::Ready(player, path) = &self.clip else { return };
        if self.begun {
            self.at = player.time();
            // One opened again at its end is only paused there.
            self.ended |= player.state() == PlayerState::Ended;
        }
        self.clip = Clip::Resting(path.clone());
        (self.resting, self.bringing) = (false, None);
    }

    /// Whether its player is still to bring its first frame.
    fn late(&self) -> bool {
        self.bringing.is_some() && self.still.is_none() && self.player().is_some_and(|p| !film::has_frame(p))
    }

    /// Whether it was let go before its first frame, so there is nothing to show
    /// on the way back yet.
    fn owed(&self) -> bool {
        let bare = self.still.is_none() && !self.unreadable && !self.sound && self.room.thumb.is_none();
        bare && self.seen && !self.wanted() && matches!(self.clip, Clip::Resting(_))
    }

    /// Whether it is off screen, and on its way to its first still.
    fn owes(&self) -> bool {
        let opens = matches!(self.clip, Clip::Opening);
        let unseen = self.resting && self.player().is_some_and(|p| !film::has_frame(p));
        let plays = self.player().is_some_and(Player::is_playing);
        !self.wanted() && !plays && self.still.is_none() && (opens || unseen || self.late())
    }

    /// Whether any of it is in a window this high, where it is drawn.
    fn on_screen(&self, window: f32) -> bool {
        self.shown && self.rect.is_some_and(|[_, y, _, h]| y + h > 0.0 && y < window)
    }

    /// Whether it needs a player.
    fn wanted(&self) -> bool {
        match self.room.thumb {
            Some(_) => self.shown && self.still.is_none() && !self.sound,
            None => self.shown && self.near,
        }
    }
}

impl Clips {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn holds(&self, key: &str) -> bool {
        self.held.contains_key(key)
    }

    /// The player under `key`, unless its file turned out to hold no video.
    pub fn player(&self, key: &str) -> Option<&Player> {
        self.held.get(key)?.player()
    }

    /// What to draw under `key`: nothing till its path is known to be a video's.
    pub fn view(&self, key: &str) -> Option<View<'_>> {
        let held = self.held.get(key).filter(|h| h.draws())?;
        let player = held.player();
        Some(View {
            natural: player.and_then(Player::natural_size).or(held.natural),
            still: held.still.as_ref().filter(|_| !player.is_some_and(film::has_frame)),
            player,
            sound: held.sound,
        })
    }

    /// Whether `src` was tried and is no recording this reader can watch.
    pub fn broken(&self, src: &str) -> bool {
        self.held.values().any(|h| h.src == src && broken(&h.clip))
    }

    /// What the one under `key` says in place of its picture, where it can't be played.
    pub fn refusal(&self, key: &str) -> Option<&str> {
        let held = self.held.get(key).filter(|h| broken(&h.clip))?;
        Some(held.why.as_deref().unwrap_or(UNPLAYABLE))
    }

    /// Where it is and how long it is, in seconds.
    pub fn times(&self, key: &str) -> (f64, f64) {
        let Some(held) = self.held.get(key) else {
            return (0.0, 0.0);
        };
        let player = held.player();
        let at = match player {
            Some(player) if held.begun => player.time(),
            _ => held.at,
        };
        (at, player.and_then(known).unwrap_or(held.length))
    }

    /// Writes down the lengths and sizes that have come in.
    fn learn(&mut self) {
        self.held.values_mut().for_each(Held::learn);
    }

    /// Pauses it, or has it not play once it opens.
    pub fn pause(&mut self, key: &str) {
        let Some(held) = self.held.get_mut(key) else { return };
        held.plays = false;
        if let Some(player) = held.player() {
            player.pause();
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

    /// It would not open. One seen before goes on showing its still.
    fn refuse(&mut self, key: &str, why: Option<String>) {
        let Some(held) = self.held.get_mut(key) else { return };
        (held.plays, held.why) = (false, why);
        match (&held.clip, &held.still) {
            (Clip::Resting(_), Some(_)) => held.lost = true,
            _ => held.clip = Clip::Refused,
        }
    }

    /// Asks the server again for a file that would not play: one that restarted
    /// has forgotten which videos it opened.
    fn doubt(&mut self, key: &str) {
        if let Some(held) = self.held.get(key).filter(|h| broken(&h.clip)) {
            self.admitted.remove(&held.src);
        }
    }

    /// Lets go of the players off screen that have no still, past the [`KEPT`] that
    /// none could be made of and the [`LATE`] whose still is on its way.
    fn trim(&mut self, full: Option<&String>) {
        let idle = |h: &Held| h.unreadable && !h.wanted() && h.player().is_some_and(|p| !p.is_playing());
        self.close_past(KEPT, full, idle);
        self.close_past(LATE, full, Held::owes);
    }

    /// Those let go with nothing to show whose turn it is, the last drawn first:
    /// a scroll back comes to them first.
    fn due(&self) -> Vec<(String, String)> {
        let busy = self.held.values().filter(|h| h.owes()).count();
        let mut owed: Vec<_> = self.held.iter().filter(|(_, h)| h.owed()).collect();
        owed.sort_by_key(|(_, h)| std::cmp::Reverse(h.drawn));
        let paths = owed.into_iter().filter_map(|(key, h)| match &h.clip {
            Clip::Resting(path) => Some((key.clone(), path.clone())),
            _ => None,
        });
        paths.take(LATE.saturating_sub(busy)).collect()
    }

    /// Closes all that `which` picks but the `most` drawn last, and the one in full screen.
    fn close_past(&mut self, most: usize, full: Option<&String>, which: impl Fn(&Held) -> bool) {
        let small = self.held.iter_mut().filter(|(key, _)| Some(*key) != full);
        let mut picked: Vec<_> = small.map(|(_, held)| held).filter(|h| which(h)).collect();
        picked.sort_by_key(|h| std::cmp::Reverse(h.drawn));
        picked.into_iter().skip(most).for_each(Held::close);
    }
}

fn broken(clip: &Clip) -> bool {
    match clip {
        Clip::Asking | Clip::Resting(_) | Clip::Opening | Clip::Looking => false,
        Clip::Refused => true,
        Clip::Ready(player, _) => matches!(player.state(), PlayerState::Failed(_)),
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

/// Loads `src` for the player under `key`, which has just come on the page. A
/// recording plays straight away; `read_file` answers for any other path.
pub fn mount(app: &mut App, key: &str, src: &str) {
    mount_as(app, key, src, None);
}

/// [`mount`], for a thumbnail `side` points square.
pub fn mount_thumb(app: &mut App, key: &str, src: &str, side: f32) {
    mount_as(app, key, src, Some(side));
}

fn mount_as(app: &mut App, key: &str, src: &str, thumb: Option<f32>) {
    let spot = Spot::now(app);
    let clips = &mut app.part_mut::<State>().clips;
    clips.drawn += 1;
    let drawn = clips.drawn;
    clips.doubt(key);
    if let Some(held) = clips.held.get_mut(key) {
        held.drawn = drawn;
        held.shown = true;
        if held.lost {
            return ask(app, key, src);
        }
        if !broken(&held.clip) {
            return settle(app);
        }
    }
    // Near once it is laid out, which one asked for anew in its place may not be again.
    let rect = clips.held.get(key).and_then(|h| h.rect);
    let near = rect.is_some_and(|rect| near(rect, clips.window));
    let held = Held {
        clip: Clip::Asking,
        drawn,
        shown: true,
        near,
        seen: near,
        src: src.into(),
        spot,
        begun: false,
        at: 0.0,
        ended: false,
        plays: false,
        length: 0.0,
        sound: false,
        own: false,
        boxed: false,
        natural: None,
        still: None,
        resting: false,
        unreadable: false,
        bringing: None,
        lost: false,
        why: None,
        rect,
        room: Room::new(thumb),
    };
    clips.held.insert(key.into(), held);
    if is_recording(src) || is_url(src) {
        return found(app, key, src);
    }
    if let Some(real) = clips.admitted.get(src).cloned() {
        return found(app, key, &real);
    }
    ask(app, key, src);
}

/// Has the server say whether `src` is a video this reader may have.
fn ask(app: &mut App, key: &str, src: &str) {
    if is_recording(src) || is_url(src) {
        return found(app, key, src);
    }
    let (key, src) = (key.to_string(), src.to_string());
    app.call("read_file", json!({ "path": src }), move |app, reply, _| {
        let (body, why) = match reply {
            Ok(body) => (body, None),
            Err(e) => (Value::Null, Some(error_text(&e))),
        };
        match body["path"].as_str().filter(|_| body["kind"] == "video") {
            Some(real) => {
                app.part_mut::<State>().clips.admitted.insert(src, real.into());
                found(app, &key, real);
            }
            None => app.part_mut::<State>().clips.refuse(&key, why),
        }
    });
}

fn found(app: &mut App, key: &str, path: &str) {
    let clips = &mut app.part_mut::<State>().clips;
    clips.put(key, Clip::Resting(path.into()));
    if let Some(held) = clips.held.get_mut(key) {
        (held.lost, held.why) = (false, None);
    }
    settle(app);
}

/// Opens a player of `path` under `key`, where the last one was.
fn start(app: &mut App, key: &str, path: &str) {
    let clips = &mut app.part_mut::<State>().clips;
    clips.put(key, Clip::Opening);
    let own = clips.held.get(key).filter(|h| h.own).map(|h| h.at);
    let (key, of) = (key.to_string(), path.to_string());
    let then = move |app: &mut App, clip: Result<ui_pictures::Clip, String>| {
        let clips = &mut app.part_mut::<State>().clips;
        // Let go of meanwhile, or let go of and started again.
        let held = clips.held.get_mut(&key);
        let Some(held) = held.filter(|h| matches!(h.clip, Clip::Opening)) else {
            return;
        };
        let clip = match clip {
            Ok(clip) => clip,
            Err(why) => {
                held.clip = Clip::Resting(of);
                return clips.refuse(&key, Some(why));
            }
        };
        let player = if held.sound {
            film::open_sound(clip)
        } else {
            film::open(clip)
        };
        ready(app, &key, player, of);
    };
    match own {
        Some(at) => ui_pictures::clip_of_own(app, path, at, then),
        None => ui_pictures::clip(app, path, then),
    }
}

/// Puts `player`, of `path`, under `key`, where the last one was.
fn ready(app: &mut App, key: &str, player: Player, path: String) {
    let waker = crate::waker(app);
    let clips = &mut app.part_mut::<State>().clips;
    let Some(held) = clips.held.get_mut(key) else { return };
    player.set_muted(false);
    player.set_waker(waker);
    // Dray's player opens where it is to be.
    let there = player.is_own() && held.own;
    if held.begun && !there {
        player.seek(held.at);
    }
    (held.sound, held.own) = (player.is_audio(), player.is_own());
    let plays = std::mem::take(&mut held.plays);
    held.unreadable = false;
    held.clip = Clip::Ready(player.clone(), path);
    if !held.sound {
        let bringing = Arc::new(());
        let till = Arc::downgrade(&bringing);
        held.bringing = film::NEEDS_FRAME.then_some(bringing);
        let its = till.clone();
        let named = key.to_string();
        film::bring(app, &player, till, move |app| {
            let held = app.part_mut::<State>().clips.held.get_mut(&named);
            if let (Some(held), Some(_)) = (held, its.upgrade()) {
                held.bringing = None;
            }
            settle(app);
        });
    }
    if plays {
        toggle(app, key);
    }
    settle(app);
}

/// Looks for another player for each video that came to nothing with the one it has.
fn look_on(app: &mut App) {
    let clips = &mut app.part_mut::<State>().clips;
    let mut asked = Vec::new();
    for (key, held) in &mut clips.held {
        let Clip::Ready(player, path) = &held.clip else {
            continue;
        };
        // One with a still played before, so it is the file that went.
        if held.sound || held.still.is_some() || !film::came_to_nothing(player) {
            continue;
        }
        let (player, path) = (player.clone(), path.clone());
        held.plays |= player.is_playing();
        (held.resting, held.bringing) = (false, None);
        held.clip = Clip::Looking;
        asked.push((key.clone(), path, player));
    }
    for (key, path, player) in asked {
        let of = path.clone();
        film::another(app, &path, &player, move |app, player| {
            let held = app.part_mut::<State>().clips.held.get_mut(&key);
            let Some(held) = held.filter(|h| matches!(h.clip, Clip::Looking)) else {
                return;
            };
            match player {
                Some(player) => ready(app, &key, player, of),
                None => (held.clip, held.plays) = (Clip::Refused, false),
            }
        });
    }
}

/// Whether a box is in a window this high, or [`AROUND`] it.
fn near([_, y, _, h]: [f32; 4], window: f32) -> bool {
    let around = window * AROUND;
    y + h >= -around && y <= window + around
}

/// Judges every recording again once the window is another height, which moves
/// none of them.
fn resized(app: &mut App) {
    let window = app.window.get().size.1;
    let clips = &mut app.part_mut::<State>().clips;
    if std::mem::replace(&mut clips.window, window) == window {
        return;
    }
    for held in clips.held.values_mut() {
        held.near = held.rect.map_or(held.near, |rect| near(rect, window));
        held.seen |= held.near;
    }
    settle(app);
}

/// Where the player under `key` is laid out: its column's box in the window, and
/// the most room its picture takes. True where it came near the screen or went.
pub fn laid_out(app: &mut App, key: &str, rect: [f32; 4], room: (f32, f32), scale: f32) -> bool {
    let window = app.window.get().size.1;
    let sharpest = SHARPEST * app.zoom() as f32;
    let near = near(rect, window);
    let clips = &mut app.part_mut::<State>().clips;
    let Some(held) = clips.held.get_mut(key) else {
        return false;
    };
    held.rect = Some(rect);
    if rect[2] > 0.0 {
        held.room.most = (room.0.min(rect[2]), room.1);
        held.room.scale = scale.min(sharpest);
    }
    held.seen |= near;
    if std::mem::replace(&mut held.near, near) == near {
        return false;
    }
    if near && held.lost {
        let src = held.src.clone();
        ask(app, key, &src);
    }
    settle(app);
    true
}

/// It left the page: with its chat for good, by scrolling only until it is wanted again.
pub fn hide(app: &mut App, key: &str) {
    let here = state(app).clips.held.get(key).is_none_or(|h| h.spot.still(app));
    let clips = &mut app.part_mut::<State>().clips;
    clips.doubt(key);
    let held = &mut clips.held;
    if !here {
        held.remove(key);
    } else if let Some(held) = held.get_mut(key) {
        held.shown = false;
        // Gone before it was laid out is flicked past.
        held.seen |= held.rect.is_none();
    }
    settle(app);
}

/// Before each frame: lets go of the chat that was left, and of what a frame
/// that has come since makes needless.
pub fn frame(app: &mut App) {
    leave(app);
    resized(app);
    for held in app.part_mut::<State>().clips.held.values_mut() {
        held.boxed |= held.draws();
    }
    let mut held = state(app).clips.held.values();
    if held.any(|h| (h.still.is_some() || h.room.thumb.is_some()) && h.player().is_some_and(film::has_frame)) {
        settle(app);
    }
}

/// Lets go of what a chat the reader left had, on screen or scrolled past. What
/// is still on the page goes as it leaves it.
fn leave(app: &mut App) {
    let held = &state(app).clips.held;
    let left = held.iter().filter(|(_, h)| !h.shown && !h.spot.still(app));
    let left: Vec<_> = left.map(|(key, _)| key.clone()).collect();
    for key in left {
        app.part_mut::<State>().clips.held.remove(&key);
    }
}

/// Opens the players that are wanted, and puts to rest those that are not.
pub fn settle(app: &mut App) {
    app.part_mut::<State>().clips.learn();
    look_on(app);
    let state = app.part_mut::<State>();
    let full = state.full.as_ref().map(|full| full.key.clone());
    let clips = &mut state.clips;
    let (mut opens, mut rests) = (Vec::new(), Vec::new());
    let mut busy = clips.held.values().filter(|h| h.owes()).count();
    for (key, held) in &mut clips.held {
        let wanted = held.wanted() || full.as_ref() == Some(key);
        if !wanted && let Some(still) = &mut held.still {
            still.sleep();
        }
        if held.player().is_some_and(|p| p.is_playing() && film::has_frame(p)) {
            held.still = None;
        }
        let player = match &held.clip {
            Clip::Ready(_, path) if broken(&held.clip) && held.still.is_some() => {
                (held.clip, held.lost) = (Clip::Resting(path.clone()), true);
                continue;
            }
            Clip::Resting(path) if wanted && !held.lost => {
                opens.push((key.clone(), path.clone()));
                continue;
            }
            Clip::Ready(player, _) if !player.is_playing() && !broken(&held.clip) => player,
            _ => continue,
        };
        if held.sound {
            if !wanted {
                held.close();
            }
            continue;
        }
        let framed = film::has_frame(player);
        // A thumbnail's player has done its work once it has a frame.
        if wanted && !(framed && held.room.thumb.is_some()) {
            if framed {
                held.still = None;
            }
        } else if !framed && held.still.is_some() {
            held.close();
        } else if !framed && film::NEEDS_FRAME {
            if !held.late() {
                held.close();
                held.unreadable = true;
            }
        } else if !framed && !held.resting && busy >= LATE {
            held.close();
        } else if !held.resting && !held.unreadable {
            held.resting = true;
            busy += usize::from(!framed);
            rests.push((key.clone(), player.clone(), held.room));
        }
    }
    clips.trim(full.as_ref());
    opens.extend(clips.due());
    for (key, path) in opens {
        // Opening the one before may have seen to this one too.
        let held = crate::state(app).clips.held.get(&key);
        let due = |h: &Held| h.wanted() || h.owed() || full.as_ref() == Some(&key);
        if !held.is_some_and(|h| matches!(h.clip, Clip::Resting(_)) && due(h)) {
            continue;
        }
        wake(app, &key);
        start(app, &key, &path);
    }
    for (key, player, room) in rests {
        rest(app, key, player, room);
    }
}

/// Decodes the still under `key` whole, to stand in till its player has a frame.
fn wake(app: &mut App, key: &str) {
    let clips = &mut app.part_mut::<State>().clips;
    let Some(mut still) = clips.held.get_mut(key).and_then(|h| h.still.take()) else {
        return;
    };
    still.wake(app);
    if let Some(held) = app.part_mut::<State>().clips.held.get_mut(key) {
        held.still = Some(still);
    }
}

/// Swaps `player`, under `key`, for a still of the frame it is on.
fn rest(app: &mut App, key: String, player: Player, room: Room) {
    let of = player.clone();
    film::rest(
        app,
        &player,
        move |of| room.pixels(of),
        move |app, rest| {
            let clips = &mut app.part_mut::<State>().clips;
            let Some(held) = clips.held.get_mut(&key) else { return };
            // Let go of and opened again is another player.
            if !matches!(&held.clip, Clip::Ready(now, _) if now.is(&of)) {
                return;
            }
            held.resting = false;
            if held.room.thumb.is_none() && held.wanted() || of.is_playing() {
                return;
            }
            match rest {
                Some(rest) => {
                    held.still = Some(rest.still);
                    held.close();
                    held.natural = held.natural.or(Some(rest.natural));
                    if held.length == 0.0 {
                        held.length = rest.length.unwrap_or_default();
                    }
                }
                None => held.unreadable = true,
            }
            settle(app);
        },
    );
}

/// Plays or pauses it. At its end it plays from the start.
pub fn toggle(app: &mut App, key: &str) {
    let clips = &mut app.part_mut::<State>().clips;
    let Some(held) = clips.held.get_mut(key) else { return };
    let Some(player) = held.player().cloned() else {
        // Its player is on its way, and does it then.
        held.plays = !held.plays;
        if held.lost {
            let src = held.src.clone();
            ask(app, key, &src);
        }
        return;
    };
    let ended = std::mem::take(&mut held.ended);
    begin(app, key);
    if player.is_playing() {
        player.pause();
    } else {
        // One opened again at the end doesn't know that it is there.
        if ended {
            player.seek(0.0);
        }
        player.play();
        watch(app);
    }
}

/// Moves it to `at` seconds.
pub fn seek(app: &mut App, key: &str, at: f64) {
    begin(app, key);
    let clips = &mut app.part_mut::<State>().clips;
    let Some(held) = clips.held.get_mut(key) else { return };
    (held.at, held.ended) = (at, false);
    if let Some(player) = held.player() {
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
            let Ok(Some(unseen)) = asked.recv() else { return };
            unseen.iter().for_each(film::run_on);
        }
    });
}

/// Stops what the reader has left behind. While anything still plays, those of it
/// that nothing draws.
fn tick(app: &mut App) -> Option<Vec<Player>> {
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
    let window = clips.window;
    let playing = |h: &&Held| h.player().is_some_and(Player::is_playing);
    clips.ticking = clips.held.values().any(|h| playing(&h));
    let unseen = clips.held.values().filter(playing).filter(|h| !h.on_screen(window));
    let unseen = unseen.filter_map(|h| h.player().cloned()).collect();
    let more = clips.ticking.then_some(unseen);
    // One that ended off screen rests now.
    settle(app);
    more
}

/// Has the recording under `key` turn out not to open again.
#[cfg(test)]
pub fn lose(app: &mut App, key: &str) {
    let clips = &mut app.part_mut::<State>().clips;
    let held = clips.held.get_mut(key).unwrap();
    held.still = Some(Rested::blank((8, 8)));
    held.player().unwrap().fail();
    settle(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its still would be one pixel, drawn as a grey box.
    #[test]
    fn one_never_laid_out_has_a_still_all_the_same() {
        let (w, h) = Room::new(None).pixels((1920, 1080));
        assert_eq!(h as f32, TALLEST * SHARPEST);
        assert!(w > h);
    }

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
