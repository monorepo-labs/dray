//! Small square stills of pictures and recordings, for lists of them
//! (`lib/thumbnail.ts`). What stays is the still, never the full-size decode.
//!
//! One at a time, so a long list holds one full-size picture at most. React
//! seeks a `<video>` about to find its first frame (`lib/firstFrame.ts`), since
//! WebKit paints none by itself; the decoder here answers the nearest one.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune::{El, Image, MediaInfo, Pixels, PlayerState, SurfaceFit, Thumbnails, Tx, el};
use ui_base::{App, json};

use crate::clip::{clip_now, source_now};
use crate::load::{Pictures, background, decoder};
use crate::player::Player;
use crate::rested::{self, FIRST_FRAME, decoded, has_frame, still_of};
use crate::{Media, source};

/// How long one may take before it is given up.
const GIVE_UP: Duration = Duration::from_secs(8);
/// Stills are made for a display of two pixels a point.
const SCALE: f32 = 2.0;

/// Every still asked for, and the one being made.
#[derive(Default)]
pub(crate) struct Thumbs {
    held: HashMap<String, Thumb>,
    waiting: VecDeque<String>,
    /// The one of `waiting` being made.
    making: bool,
}

struct Thumb {
    media: Media,
    side: f32,
    /// Made at once and never given up, as a `<video>` in a chat loads by itself.
    alone: bool,
    users: usize,
    /// Set once nothing shows it, which stops the work.
    dropped: Arc<AtomicBool>,
    /// A picture's bytes, where they are here already.
    bytes: Option<Arc<[u8]>>,
    /// `None` until it is done; then the still, or nothing where it failed.
    done: Option<Option<Still>>,
}

#[derive(Clone)]
enum Still {
    Picture(Image),
    Frame(Pixels),
    /// Rune makes no stills of a video on Linux, so there a player stands paused
    /// on its first frame, as React's `<video>` does, till one is made of that.
    Paused(Player),
}

impl Still {
    fn on(&self, e: El) -> El {
        match self {
            Still::Picture(image) => e.pixels_fit(image.pixels(), SurfaceFit::Fill),
            Still::Frame(pixels) => e.pixels_fit(pixels, SurfaceFit::Fill),
            Still::Paused(player) => player.show(e, SurfaceFit::Fill),
        }
    }
}

/// A still of `media`, `side` points square and cropped to fill it, made once it
/// is on the page and let go when it leaves. Also whether it is done, drawn or
/// not, which is when a pulse behind it stops. `id` names this copy on the page.
pub fn small_thumb(app: &App, id: &str, media: &Media, side: f32) -> (El, bool) {
    still(app, id, media, side, false)
}

/// [`small_thumb`], or, `alone`, one that waits for no other and is not given up.
pub(crate) fn still(app: &App, id: &str, media: &Media, side: f32, alone: bool) -> (El, bool) {
    let queue = if alone { "alone" } else { "small" };
    let name = format!("{queue}/{side}/{}", media.path());
    let thumb = app.part::<Pictures>().and_then(|p| p.thumbs.held.get(&name));
    let done = thumb.and_then(|t| t.done.as_ref());
    let still = done.and_then(|still| still.as_ref());
    let opening =
        matches!(still, Some(Still::Paused(p)) if app.handle().is_some() && p.state() == PlayerState::Loading);
    let (mounted, gone) = (media.clone(), name.clone());
    let e = el()
        .key(format!("thumb/{id}/{name}"))
        .size(side, side)
        .on_mount(move |app: &mut App, _: &mut Tx| ask(app, &name, &mounted, side, alone))
        .on_unmount(move |app: &mut App, _: &mut Tx| drop_one(app, &gone));
    let e = match still {
        Some(still) => still.on(e),
        None => e,
    };
    (e, done.is_some() && !opening)
}

fn ask(app: &mut App, name: &str, media: &Media, side: f32, alone: bool) {
    let pictures = app.part_mut::<Pictures>();
    let bytes = media.picture().and_then(|p| pictures.bytes(&p.key));
    let thumbs = &mut pictures.thumbs;
    let new = !thumbs.held.contains_key(name);
    let thumb = thumbs.held.entry(name.into()).or_insert_with(|| {
        if !alone {
            thumbs.waiting.push_back(name.into());
        }
        Thumb {
            media: media.clone(),
            side,
            alone,
            users: 0,
            dropped: Arc::default(),
            bytes,
            done: None,
        }
    });
    thumb.users += 1;
    match alone {
        true if new => make(app, name.into()),
        true => {}
        false => make_next(app),
    }
}

fn drop_one(app: &mut App, name: &str) {
    let thumbs = &mut app.part_mut::<Pictures>().thumbs;
    let Some(thumb) = thumbs.held.get_mut(name) else { return };
    thumb.users -= 1;
    if thumb.users == 0 {
        thumb.dropped.store(true, Ordering::Relaxed);
        thumbs.held.remove(name);
        thumbs.waiting.retain(|n| n != name);
    }
}

fn make_next(app: &mut App) {
    let thumbs = &mut app.part_mut::<Pictures>().thumbs;
    if thumbs.making {
        return;
    }
    if let Some(name) = thumbs.waiting.pop_front() {
        thumbs.making = true;
        make(app, name);
    }
}

fn make(app: &mut App, name: String) {
    let (decoder, wire) = (decoder(app), app.wire().clone());
    let thumbs = &mut app.part_mut::<Pictures>().thumbs;
    let thumb = thumbs.held.get_mut(&name).expect("it was asked for");
    let (media, side, alone) = (thumb.media.clone(), thumb.side, thumb.alone);
    let held = thumb.bytes.take();
    // One not Dray's own is the server's to read, as in a chat.
    let elsewhere = media.picture().filter(|p| p.url.is_none() && held.is_none());
    let elsewhere = elsewhere.map(|p| p.key.clone());
    let dropped = thumb.dropped.clone();
    let mine = dropped.clone();
    let work = move || {
        let until = Instant::now() + GIVE_UP;
        let held_by = dropped.clone();
        let wanted = move || !held_by.load(Ordering::Relaxed) && (alone || Instant::now() < until);
        // True once `ready`, false on giving up or being let go.
        let wait = |ready: &dyn Fn() -> bool| {
            while !ready() {
                if !wanted() {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            true
        };
        let still = || match &media {
            Media::Picture(picture) => {
                let read = || match &picture.url {
                    Some(url) => source::read_url(url, GIVE_UP, || dropped.load(Ordering::Relaxed)).map(Into::into),
                    None => source::read_own(&wire, &picture.key, wanted.clone()),
                };
                let bytes = held.or_else(read)?;
                let image = if source::moves(&bytes) {
                    decoder.load(bytes)
                } else {
                    decoder.load_resized_with_limits(bytes, [side, side], SCALE, SurfaceFit::Fill, source::limits())
                };
                image.wait().is_ok().then_some(Still::Picture(image))
            }
            Media::Video(path) => {
                if cfg!(target_os = "linux") && !ui_decoder::alone() {
                    // It opens its file only once it is drawn.
                    return Some(Still::Paused(clip_now(&wire, path, wanted.clone()).ok()?.silent()));
                }
                let file = source_now(&wire, path, wanted.clone()).ok()?;
                let info = MediaInfo::probe(file.clone()).ok();
                let ends = info.as_ref().and_then(|info| info.duration);
                let at = ends.map_or(FIRST_FRAME, |end| FIRST_FRAME.min(end / 2.0));
                let (w, h) = covering(info.and_then(|info| info.natural_size).unwrap_or((2, 1)), side);
                let frames = Thumbnails::request(file.clone()).at(at).max_size(w.max(h)).start();
                let drawn = wait(&|| frames.is_done());
                if let Some(frame) = frames.frame(0).filter(|f| drawn && f.error().is_none()) {
                    return Some(Still::Frame(frame.pixels().clone()));
                }
                let still = decoded(file, 0.0, |of| covering(of, side), wanted.clone())?;
                Some(Still::Frame(rested::pixels(&still)))
            }
        };
        (still(), wanted())
    };
    background(app, work, move |app, (still, wanted), _| {
        let pictures = app.part_mut::<Pictures>();
        if !alone {
            pictures.thumbs.making = false;
        }
        // Given up is no refusal, and asking again would only bring it twice.
        if let Some(path) = elsewhere.filter(|_| still.is_none() && wanted) {
            read_file(app, name, path, mine);
            return make_next(app);
        }
        let paused = match &still {
            Some(Still::Paused(player)) => Some(player.clone()),
            _ => None,
        };
        // Let go and asked for again is another still, still waiting its turn.
        if let Some(thumb) = pictures
            .thumbs
            .held
            .get_mut(&name)
            .filter(|t| Arc::ptr_eq(&t.dropped, &mine))
        {
            thumb.done = Some(still);
        }
        pictures.touch();
        if let Some(player) = paused {
            let_go(app, name, player, side, mine);
        }
        make_next(app);
    });
}

/// Has the server read the picture at `path` for still `name`, then makes it next.
fn read_file(app: &mut App, name: String, path: String, dropped: Arc<AtomicBool>) {
    app.call("read_file", json!({ "path": path }), move |app, reply, _| {
        let url = source::picture_reply(&reply).map(String::from);
        let work = move || url.and_then(|url| source::data_url_bytes(&url));
        background(app, work, move |app, bytes, _| {
            let pictures = app.part_mut::<Pictures>();
            let thumbs = &mut pictures.thumbs;
            let thumb = thumbs.held.get_mut(&name);
            let Some(thumb) = thumb.filter(|t| Arc::ptr_eq(&t.dropped, &dropped)) else {
                return;
            };
            match bytes {
                Some(bytes) => {
                    thumb.bytes = Some(bytes.into());
                    thumbs.waiting.push_front(name);
                }
                None => thumb.done = Some(None),
            }
            pictures.touch();
            make_next(app);
        });
    });
}

/// The size of a picture of shape `of` that just covers a box `side` points
/// square: its short side reaches across, and `max_size` caps the long one.
fn covering((w, h): (u32, u32), side: f32) -> (u32, u32) {
    let k = side * SCALE / w.min(h).max(1) as f32;
    let px = |n: u32| (n as f32 * k).ceil() as u32;
    (px(w), px(h))
}

/// Puts a still in the place of `player`, now on the page, once it has its first
/// frame. One that has none stops pulsing.
fn let_go(app: &App, name: String, player: Player, side: f32, dropped: Arc<AtomicBool>) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        let mut opened = None;
        // One with sound alone opens, and never has a frame.
        let mut waits = || match player.state() {
            PlayerState::Loading => true,
            PlayerState::Failed(_) => false,
            _ => !has_frame(&player) && opened.get_or_insert_with(Instant::now).elapsed() < GIVE_UP,
        };
        while waits() {
            if dropped.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let known = player.natural_size().map(|of| (of, None));
        let still = known.and_then(|_| still_of(&player, move |of| covering(of, side), known)());
        handle.update(move |app, _| {
            let pictures = app.part_mut::<Pictures>();
            let thumb = pictures.thumbs.held.get_mut(&name);
            if let (Some(thumb), Some(still)) = (thumb.filter(|t| Arc::ptr_eq(&t.dropped, &dropped)), still) {
                thumb.done = Some(Some(Still::Frame(rested::pixels(&still.0))));
            }
            pictures.touch();
        });
    });
}

#[cfg(test)]
#[path = "tests/thumbnail.rs"]
mod tests;
