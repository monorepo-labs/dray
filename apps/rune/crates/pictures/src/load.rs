//! Reading pictures, decoding them, and telling the budget where each one sits
//! (`hooks/usePictureView.ts`, and the reading half of `ProofImage.tsx`).
//!
//! A file in one of Dray's own folders is read from disk, or over `/file` where
//! it is another machine's. Any other is refused there, remembered as refused,
//! and read through its server's `read_file`.
//!
//! Every step ends in [`settle`]: it plans the budget again and moves each
//! picture whose tier changed one step on ([`advance`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use rune::{El, GpuBudget, Image, ImageCache, SurfaceFit, Transition, Tx, el};
use ui_base::store::time::now_millis;
use ui_base::{App, json};

use crate::cache::{Cache, REFUSED_KEY, Source, View};
use crate::near::{self, Root};
use crate::size::{STORE_KEY, Seen, Sizes};
use crate::source::{self, Need, Picture, SPARE};
use crate::thumbnail::Thumbs;
use crate::viewer::{self, Viewer};
use crate::{Room, Size, header_size};

/// Sizes learned within this of each other are saved once.
const SAVE_AFTER_MS: u64 = 1000;
/// How long a copy that only asks goes on doing so once the size is known: what
/// draws the picture comes in the next frame, and it would be read twice between.
const HANDS_OVER_MS: i64 = 1000;
/// How long a picture's room has to stay as it is for it to be decoded again: a
/// pane being dragged asks for another size with every frame.
const HOLDS_STILL_MS: i64 = 250;

/// The most memory the pictures in view may take while the window is hidden.
const HELD_BYTES: usize = 64 * 1024 * 1024;

/// What this app remembers of its pictures, held by `App::part_mut`.
#[derive(Default)]
pub struct Pictures {
    pub(crate) cache: Cache,
    pub(crate) sizes: Sizes,
    pub(crate) thumbs: Thumbs,
    pub(crate) viewer: Viewer,
    /// What each viewer keeps read, by its key ([`viewer::keep`]).
    pub(crate) kept: HashMap<&'static str, HashSet<String>>,
    /// Each scroller's box, by its key.
    pub(crate) roots: HashMap<String, [f32; 4]>,
    copies: Copies,
    /// Pictures just sent, oldest first, by where they were archived ([`carry`]).
    carried: VecDeque<(String, Image)>,
    pics: HashMap<String, Pic>,
    decoder: Option<Arc<ImageCache>>,
    /// Sizes and refusals from earlier launches are in.
    loaded: bool,
    probing: bool,
    saving: bool,
    /// A copy is being made ([`copies`]), or due to be.
    copying: bool,
    /// When a picture last came in.
    landed: i64,
    /// When the next look for pictures kept too long is due.
    sweep: Option<i64>,
    version: u64,
    #[cfg(test)]
    held_reads: bool,
    /// Whether a test has a graphics card draw.
    #[cfg(test)]
    gpu: bool,
    /// Work a test is holding back, as a slow disk or server would.
    #[cfg(test)]
    held_work: Option<VecDeque<Work>>,
}

#[cfg(test)]
type Work = Box<dyn FnOnce(&mut App)>;

/// Every mounted copy, by its id, and what the window draws them with.
struct Copies {
    all: HashMap<String, Copy>,
    seen: Seen,
}

impl Default for Copies {
    fn default() -> Copies {
        let seen = Seen {
            density: 2.0,
            window: (0.0, 0.0),
        };
        let all = HashMap::new();
        Copies { all, seen }
    }
}

impl Copies {
    /// The room of each copy of `key`, once laid out no wider than that made it.
    /// What only asks draws none, so it counts where nothing else does.
    fn rooms(&self, key: &str) -> Vec<Room> {
        let of = |asks: bool| {
            let of = self.all.values().filter(move |c| c.key == key && c.asks == asks);
            of.map(Copy::laid_room).collect::<Vec<_>>()
        };
        let drawn = of(false);
        if drawn.is_empty() { of(true) } else { drawn }
    }

    /// What `key` has to be for the copies of it there are. `None` while its size
    /// is unknown, or with no copy to say.
    fn need(&self, sizes: &Sizes, key: &str) -> Option<Need> {
        let rooms = self.rooms(key);
        let size = sizes.known(key).filter(|_| !rooms.is_empty())?;
        Some(source::needed(&rooms, size, self.seen))
    }

    /// The pictures drawn no more than `off` points from the view they are in, as laid
    /// out last. A viewer's next is as near as any not in view.
    fn within(&self, roots: &HashMap<String, [f32; 4]>, off: f32) -> HashSet<String> {
        let near = |c: &&Copy| match &c.root {
            None => c.view == View::Visible || off > 0.0 && c.view == View::Viewing,
            Some(root) => c.rect.zip(roots.get(root)).is_some_and(|(rect, root)| {
                let (view, from) = near::place(rect, *root, c.view);
                view != View::Hidden && from <= off
            }),
        };
        let drawn = self.all.values().filter(|c| !c.asks);
        drawn.filter(near).map(|c| c.key.clone()).collect()
    }
}

/// One mounted copy of a picture.
pub(crate) struct Copy {
    pub(crate) key: String,
    pub(crate) root: Option<String>,
    rect: Option<[f32; 4]>,
    view: View,
    room: Room,
    /// Asks for the picture and draws none: what does has a copy of its own as
    /// soon as the size is known.
    asks: bool,
    /// For one that asks: when the size came. `None` till then.
    told: Option<i64>,
    /// Drawn round the picture, inside its box.
    border: f32,
    /// Neither route found it a picture. Its own, since a file named before it
    /// was written is asked for afresh where it is named again.
    failed: bool,
}

impl Copy {
    fn laid_room(&self) -> Room {
        match (self.room, self.rect) {
            (Room::Within(w, h), Some([_, _, laid, _])) if laid > self.border * 2.0 => {
                Room::Within(w.min(laid - self.border * 2.0), h)
            }
            (room, _) => room,
        }
    }
}

/// What is held of one picture, whatever shows it.
#[derive(Default)]
struct Pic {
    url: Option<Arc<str>>,
    /// What came from its web address, kept so going far and coming back does
    /// not download it again.
    body: Option<Arc<[u8]>>,
    /// The pixels on screen. The old ones stay until new ones have decoded.
    image: Option<Pixels>,
    decoding: Option<Source>,
    /// It comes in its own size alone, as an animation does.
    one_size: bool,
    resizing: Resizing,
    /// A read of its file, or of its web address, is on its way.
    reading: bool,
    /// It drew since anything last failed to find it. A copy that failed before
    /// then says so of itself alone.
    came: bool,
}

/// A picture's pixels, with what they were decoded from and how large beside it.
struct Pixels {
    of: Source,
    image: Image,
    scale: Option<f32>,
    mips: bool,
    /// What it was decoded from, for another size of it.
    bytes: Arc<[u8]>,
    /// What it could not be decoded again for, so what there is has to do.
    stuck: Option<Need>,
    /// [`source::Decoded::gpu_only`].
    gpu_only: bool,
    /// A small copy, drawn while `bare`. Made once no picture is on its way ([`copies`]).
    small: Option<rune::Pixels>,
    /// All of it, drawn in place of `small`. Only while the window is hidden, for a
    /// picture that was in view, and until the graphics card has `image` again.
    held: Option<rune::Pixels>,
    /// The graphics card has none of `image`: let go of with the window hidden, or
    /// not up yet. Drawn, it would be an empty box until that is.
    bare: bool,
    /// The window was hidden since it was last asked for. macOS may have taken it, and
    /// only asking finds that out.
    unsure: bool,
}

impl Pixels {
    /// Whether they do for `need`. A little too many do, so a copy coming and
    /// going has none decoded again for it.
    fn does(&self, need: Option<Need>) -> bool {
        let (Some(has), Some(needs)) = (self.scale, need) else {
            return true;
        };
        let enough = has >= needs.scale * 0.99 && has <= needs.scale * SPARE;
        self.stuck == need || enough && (self.mips || !needs.varied)
    }
}

/// When a picture on screen is decoded again for another size.
#[derive(Default)]
struct Resizing {
    /// What it was last asked to be, when, and whether that was at rest before.
    asked: Option<(Option<Need>, i64, bool)>,
}

#[derive(Debug, PartialEq)]
enum When {
    Now,
    /// In this many ms, should nothing change again.
    In(i64),
    /// Once the time already set for it comes.
    Then,
}

impl Resizing {
    /// At once for the first change, as when a viewer opens, then only once the
    /// changes stop.
    fn when(&mut self, need: Option<Need>, now: i64) -> When {
        let rested = |at: i64| now - at >= HOLDS_STILL_MS;
        match self.asked {
            Some((asked, at, first)) if asked == need => match first || rested(at) {
                true => When::Now,
                false => When::Then,
            },
            last => {
                let first = last.is_none_or(|(_, at, _)| rested(at));
                self.asked = Some((need, now, first));
                if first { When::Now } else { When::In(HOLDS_STILL_MS) }
            }
        }
    }
}

impl Pic {
    /// Its web address, where it has one.
    fn web(&self) -> Option<Arc<str>> {
        self.url.clone().filter(|url| !url.starts_with("data:"))
    }
}

/// What to draw for a picture now.
pub struct Drawn<'a> {
    /// Its pixels, where it is drawn; otherwise a placeholder stands in.
    pub image: Option<&'a Image>,
    /// Its size, once learned.
    pub size: Option<Size>,
    /// Every copy on the page found no picture, and none has come since.
    pub failed: bool,
    /// [`Pixels::bare`].
    bare: bool,
    small: Option<&'a rune::Pixels>,
    held: Option<&'a rune::Pixels>,
    /// Nobody can see the window.
    unseen: bool,
}

impl Drawn<'_> {
    /// What to draw of it, once it is in.
    pub fn layers(&self) -> Option<Layers> {
        let whole = self.image?.pixels();
        // Drawn out of sight it would be read again, which Rune lets go of at once
        // there, on and on.
        if self.bare && self.unseen {
            return self.small.map(|small| Layers {
                pixels: small.clone(),
                over: None,
            });
        }
        let copy = self.held.or(self.small).filter(|_| self.bare);
        Some(Layers {
            pixels: copy.unwrap_or(whole).clone(),
            over: copy.map(|_| whole.clone()),
        })
    }
}

/// A picture as it can be drawn now: while the graphics card has none of it, a
/// copy, under the picture itself. That draws nothing yet, but being drawn is what
/// has it read again, and the window drawn once it is.
#[derive(Clone)]
pub struct Layers {
    pixels: rune::Pixels,
    over: Option<rune::Pixels>,
}

impl Layers {
    /// `e` filled with it as `fit` says, stretched where that says nothing.
    /// `corner` is the radius `e` has.
    pub fn on(&self, e: El, fit: Option<SurfaceFit>, corner: f32) -> El {
        let draws = |e: El, pixels| match fit {
            Some(fit) => e.pixels_fit(pixels, fit),
            None => e.pixels(pixels),
        };
        let over = self.over.as_ref().map(|whole| {
            let layer = el().absolute(0.0, 0.0).w_full().h_full().radius(corner);
            draws(layer, whole).transition(Transition::none())
        });
        draws(e, &self.pixels).children(over)
    }
}

/// What to draw for picture `key`.
pub fn shown<'a>(app: &'a App, key: &str) -> Drawn<'a> {
    let held = app.part::<Pictures>();
    let of = held.and_then(|p| p.pics.get(key)?.image.as_ref());
    let decoded = of.map(|pixels| &pixels.image);
    let carried = || {
        held?
            .carried
            .iter()
            .find(|(path, _)| path == key)
            .map(|(_, image)| image)
    };
    Drawn {
        image: decoded.or_else(carried),
        size: held.and_then(|p| p.sizes.known(key)),
        failed: held.is_some_and(|p| p.all_failed(key)),
        bare: of.is_some_and(|pixels| pixels.bare),
        small: of.and_then(|pixels| pixels.small.as_ref()),
        held: of.and_then(|pixels| pixels.held.as_ref()),
        unseen: app.out_of_sight(),
    }
}

/// What the picture `key` drawn as `id` is mounted as. Another picture in the
/// same place is another copy, or the first one's hold would outlive it.
pub(crate) fn copy_id(id: &str, key: &str) -> String {
    format!("picture/{id}/{key}")
}

/// Whether copy `id` found no picture.
pub(crate) fn copy_failed(app: &App, id: &str) -> bool {
    let copy = app.part::<Pictures>().and_then(|p| p.copies.all.get(id));
    copy.is_some_and(|c| c.failed)
}

/// Moves whenever any picture would draw differently, for a row's `memo` version.
pub fn version(app: &App) -> u64 {
    app.part::<Pictures>().map_or(0, |p| p.version)
}

impl Pictures {
    fn plan(&mut self, now: i64) -> Vec<String> {
        let Pictures {
            cache,
            sizes,
            pics,
            copies,
            ..
        } = self;
        cache.plan(now, |key| drawn_size(sizes, pics, copies, key))
    }

    /// Copies' distances as they are now: they move with every scroll, which
    /// changes no picture's tier by itself.
    fn measure(&mut self, now: i64) {
        let handing = |c: &Copy| c.asks && c.told.is_none_or(|at| now - at < HANDS_OVER_MS);
        // Only these need to know what draws them.
        let drawn: HashSet<String> = match self.copies.all.values().any(handing) {
            true => {
                let laid = self.copies.all.values().filter(|c| !c.asks && c.rect.is_some());
                laid.map(|c| c.key.clone()).collect()
            }
            false => HashSet::new(),
        };
        for (id, copy) in &mut self.copies.all {
            if copy.asks {
                if copy.told.is_none() && self.sizes.known(&copy.key).is_some() {
                    copy.told = Some(now);
                }
                let done = copy.told.is_some() && (!handing(copy) || drawn.contains(&copy.key));
                copy.view = if done { View::Far } else { View::Visible };
                self.cache.see(&copy.key, id, copy.view, 0.0, now);
            }
            let root = copy.root.as_ref().and_then(|root| self.roots.get(root));
            if let (Some(rect), Some(root)) = (copy.rect, root) {
                let (view, off) = near::place(rect, *root, copy.view);
                copy.view = view;
                self.cache.see(&copy.key, id, view, off, now);
            }
        }
    }

    pub(crate) fn touch(&mut self) {
        self.version += 1;
    }

    /// The bytes behind `key`, where a read of it left them here.
    pub(crate) fn bytes(&self, key: &str) -> Option<Arc<[u8]>> {
        let read = self.cache.cached(key).and_then(|c| self.cache.bytes(&c.source));
        read.or_else(|| self.pics.get(key)?.body.clone())
    }

    fn pic(&mut self, key: &str) -> &mut Pic {
        self.pics.entry(key.into()).or_default()
    }

    fn all_failed(&self, key: &str) -> bool {
        // The copy that found it may have gone, leaving only ones that hadn't.
        if self.pics.get(key).is_some_and(|p| p.came) {
            return false;
        }
        let mut copies = self.copies.all.values().filter(|c| c.key == key).peekable();
        copies.peek().is_some() && copies.all(|c| c.failed)
    }
}

/// The size `key` is held at, or would be.
fn drawn_size(sizes: &Sizes, pics: &HashMap<String, Pic>, copies: &Copies, key: &str) -> Option<Size> {
    let pic = pics.get(key);
    let held = pic.and_then(|pic| pic.image.as_ref()?.scale);
    // Whether it is held or not: at another price it would come and go.
    let whole = pic.is_some_and(|pic| pic.one_size).then_some(1.0);
    let need = copies.need(sizes, key).map(|need| need.scale);
    let scale = [need, held, whole].into_iter().flatten().reduce(f32::max);
    let scale = scale.unwrap_or(1.0);
    sizes.known(key).map(|size| size.scaled(scale))
}

/// Gives the GPU room for every drawn picture. Rune's own cap is 48MB, two Retina
/// screenshots, and past it one still being uploaded is let go again every frame
/// and never shows. A snapshot draws once, before a budgeted upload would land.
fn make_room(app: &App) {
    let Some(pictures) = app.handle().and(app.part::<Pictures>()) else {
        return;
    };
    let drawn = pictures
        .cache
        .drawn_bytes(|key| drawn_size(&pictures.sizes, &pictures.pics, &pictures.copies, key));
    ImageCache::set_gpu_budget(Some(budget(drawn)));
}

/// Room for `drawn` bytes of pictures on the graphics card.
///
/// As much may stay there with the window hidden, for the system to take as it likes:
/// macOS counts none of that as the app's, and has been seen to empty it in a second.
/// Elsewhere there is no such memory, and Rune lets it go.
fn budget(drawn: usize) -> GpuBudget {
    /// For what else the app draws: avatars, icons and stills.
    const OTHERS: usize = 48 * 1024 * 1024;
    // A picture's smaller copies of itself come to a third of it.
    let resident = (drawn + drawn / 3 + OTHERS) as u64;
    GpuBudget {
        resident,
        volatile: resident,
    }
}

/// Whether a graphics card draws the window. In a snapshot none does.
fn on_gpu(app: &App) -> bool {
    #[cfg(test)]
    if app.part::<Pictures>().is_some_and(|p| p.gpu) {
        return true;
    }
    app.handle().is_some() && !app.window.get().cpu_frame
}

/// Notes which pictures the graphics card has none of, before each frame. True
/// where that changed any.
pub(crate) fn see_gpu(app: &mut App) -> bool {
    let (gpu, seen) = (on_gpu(app), !app.out_of_sight());
    let next = app.window.get().size.1;
    let pictures = app.part_mut::<Pictures>();
    let hid = |pic: &Pic| pic.image.as_ref().is_some_and(|p| p.unsure || p.held.is_some());
    let near = match seen && pictures.pics.values().any(hid) {
        true => pictures.copies.within(&pictures.roots, next),
        false => HashSet::new(),
    };
    let (mut changed, mut waiting) = (false, false);
    for (key, pic) in &mut pictures.pics {
        let Some(pixels) = &mut pic.image else { continue };
        // What a scroll brings next goes with what is in view, ahead of being drawn. All
        // of them at once would have those in view wait for the rest.
        let near = near.contains(key.as_str());
        if pixels.unsure && near {
            pixels.unsure = false;
            if gpu {
                pixels.image.warm();
            }
        }
        let bare = gpu && pixels.gpu_only && (pixels.unsure || !pixels.image.is_resident());
        waiting |= bare && near;
        // With no copy to change to, the rows it is in need no drawing for it.
        let copied = pixels.small.is_some() || pixels.held.is_some();
        changed |= std::mem::replace(&mut pixels.bare, bare) != bare && copied;
        if seen && !(bare && near) {
            pixels.held = None;
        }
    }
    // A Mac may still have the rest, of chats left and panes hidden, so asking is cheap.
    if cfg!(target_os = "macos") && gpu && seen && !waiting {
        for pixels in pictures.pics.values_mut().filter_map(|pic| pic.image.as_mut()) {
            if std::mem::take(&mut pixels.unsure) {
                pixels.image.warm();
            }
        }
    }
    if changed {
        pictures.touch();
    }
    changed
}

/// The window came on screen, or went off it.
pub(crate) fn window_shown(app: &mut App, shown: bool) {
    if !on_gpu(app) {
        return;
    }
    let pictures = app.part_mut::<Pictures>();
    // What is drawn of each goes by it.
    pictures.touch();
    if shown {
        see_gpu(app);
        return;
    }
    for pixels in pictures.pics.values_mut().filter_map(|pic| pic.image.as_mut()) {
        pixels.unsure = true;
    }
    copies(app);
}

/// Makes the copies pictures are drawn by while the graphics card has none of them, one
/// after another: with the window hidden, whole ones of those in view, then a small one of
/// each. In sight it waits till pictures stop coming, or a flick would share the processor.
fn copies(app: &mut App) {
    let (gpu, hidden, now) = (on_gpu(app), app.out_of_sight(), now(app));
    let live = app.handle().is_some();
    let pictures = app.part_mut::<Pictures>();
    if !gpu || pictures.copying {
        return;
    }
    let in_view = match hidden {
        true => pictures.copies.within(&pictures.roots, 0.0),
        false => HashSet::new(),
    };
    if hidden {
        for (key, pic) in &mut pictures.pics {
            if let Some(pixels) = pic.image.as_mut().filter(|_| !in_view.contains(key)) {
                pixels.held = None;
            }
        }
    }
    let images = || {
        pictures
            .pics
            .iter()
            .filter_map(|(key, pic)| Some((key, pic.image.as_ref()?)))
    };
    let bytes = |(w, h): (u32, u32)| w as usize * h as usize * 4;
    let held = images().filter_map(|(_, pixels)| pixels.held.as_ref());
    let left = HELD_BYTES.saturating_sub(held.map(|held| bytes(held.size())).sum());
    let whole = images().find_map(|(key, pixels)| {
        let due = pixels.gpu_only && pixels.held.is_none() && in_view.contains(key);
        let size = pixels.image.size().filter(|[w, h]| due && bytes((*w, *h)) <= left)?;
        Some((key, pixels, Some(size)))
    });
    let small = || images().find(|(_, pixels)| pixels.gpu_only && pixels.small.is_none());
    let Some((key, pixels, size)) = whole.or_else(|| small().map(|(key, pixels)| (key, pixels, None))) else {
        return;
    };
    let (key, id, bytes) = (key.clone(), pixels.image.id(), pixels.bytes.clone());
    let busy = pictures.pics.values().any(|pic| pic.decoding.is_some()) || now - pictures.landed < HOLDS_STILL_MS;
    pictures.copying = true;
    if live && !hidden && busy {
        return later(app, HOLDS_STILL_MS as u64, |app| {
            app.part_mut::<Pictures>().copying = false;
            copies(app);
            false
        });
    }
    let land = move |app: &mut App, copy: Option<rune::Pixels>, _: &mut Tx| {
        let hidden = app.out_of_sight();
        let pictures = app.part_mut::<Pictures>();
        pictures.copying = false;
        let (pic, made) = (pictures.pics.get_mut(&key), copy.is_some());
        if let Some(pixels) = pic.and_then(|pic| pic.image.as_mut()).filter(|p| p.image.id() == id) {
            match size {
                // Back already, it may still be missing.
                Some(_) if hidden || pixels.bare => pixels.held = copy.or_else(|| pixels.small.clone()),
                Some(_) => {}
                None => pixels.small = copy,
            }
            // Not to be tried again and again.
            pixels.gpu_only &= made || pixels.small.is_some();
            if pixels.bare {
                pictures.touch();
            }
        }
        copies(app);
    };
    let work = move || match size {
        Some(size) => source::copy(&bytes, size),
        None => source::small(&bytes),
    };
    background(app, work, land);
}

pub(crate) fn now(app: &App) -> i64 {
    if app.handle().is_some() { now_millis() } else { app.now }
}

/// Does `work` on a thread of its own and `land`s the answer on the UI's. A
/// snapshot, which has no window to come back to, does both at once.
pub(crate) fn background<T: Send + 'static>(
    app: &mut App,
    work: impl FnOnce() -> T + Send + 'static,
    land: impl FnOnce(&mut App, T, &mut Tx) + Send + 'static,
) {
    let Some(handle) = app.handle() else {
        #[cfg(test)]
        if let Some(held) = &mut app.part_mut::<Pictures>().held_work {
            return held.push_back(Box::new(move |app| land(app, work(), &mut Tx::default())));
        }
        return land(app, work(), &mut Tx::default());
    };
    std::thread::spawn(move || {
        let done = work();
        handle.update(move |app, tx| land(app, done, tx));
    });
}

/// Runs `then` in `ms`. A snapshot has no later, so there it never does.
pub(crate) fn later(app: &App, ms: u64, then: impl FnOnce(&mut App) -> bool + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        handle.update_if(move |app, _| then(app));
    });
}

pub(crate) fn decoder(app: &mut App) -> Arc<ImageCache> {
    let handle = app.handle();
    let pictures = app.part_mut::<Pictures>();
    let made = pictures.decoder.get_or_insert_with(|| {
        Arc::new(ImageCache::new(Arc::new(move || {
            if let Some(handle) = &handle {
                handle.update(|_, _| {});
            }
        })))
    });
    made.clone()
}

fn load_saved(app: &mut App) {
    if app.part_mut::<Pictures>().loaded {
        return;
    }
    let sizes = Sizes::load(app.prefs.get(STORE_KEY));
    let refused = app.prefs.get(REFUSED_KEY).cloned();
    let pictures = app.part_mut::<Pictures>();
    pictures.loaded = true;
    pictures.sizes = sizes;
    pictures.cache.load_refused(refused.as_ref());
    // A size known all along is news to what is already drawn.
    pictures.touch();
}

/// How a copy is drawn.
#[derive(Clone, Copy)]
pub(crate) struct Drawing {
    pub room: Room,
    /// Asks its size while it is unknown, for one whose place on the page
    /// depends on it.
    pub probe: bool,
    /// Draws none itself ([`Copy::asks`]).
    pub asks: bool,
    /// Drawn round the picture, inside its box.
    pub border: f32,
}

/// [`mount_in`], for one drawn whole.
#[cfg(test)]
pub(crate) fn mount(app: &mut App, picture: &Picture, id: &str, root: Option<&Root>, view: View, probe: bool) {
    let (room, asks, border) = (Room::Whole, false, 0.0);
    mount_in(
        app,
        picture,
        id,
        root,
        view,
        Drawing {
            room,
            probe,
            asks,
            border,
        },
    );
}

/// Copy `id` of `picture` came on the page, `view` saying where until a layout
/// in `root` does.
pub(crate) fn mount_in(app: &mut App, picture: &Picture, id: &str, root: Option<&Root>, view: View, drawing: Drawing) {
    load_saved(app);
    let key = &picture.key;
    // One read through `read_file` may have been rewritten since.
    let recheck = app.part_mut::<Pictures>().cache.cached(key).is_some_and(|c| c.recheck);
    hold(app, picture, id, root, view, drawing);
    if recheck && app.part_mut::<Pictures>().cache.wants_bytes(key) {
        read(app, key);
    }
}

/// [`mount_in`], without asking again for a file already read: the viewer's copies
/// are of what the page shows.
pub(crate) fn hold(
    app: &mut App,
    picture: &Picture,
    id: &str,
    root: Option<&Root>,
    view: View,
    Drawing {
        room,
        probe,
        asks,
        border,
    }: Drawing,
) {
    load_saved(app);
    see_display(app);
    let now = now(app);
    let key = &picture.key;
    let pictures = app.part_mut::<Pictures>();
    pictures.pic(key).url = picture.url.clone();
    pictures.cache.hold(key, id, now);
    pictures.cache.see(key, id, view, 0.0, now);
    let known = pictures.sizes.known(key).is_some();
    let copy = Copy {
        key: key.clone(),
        // Known all along, it has nothing to hand over.
        told: known.then_some(now - HANDS_OVER_MS),
        root: root.map(|r| r.0.clone()),
        rect: None,
        view,
        room,
        asks,
        border,
        failed: false,
    };
    let failed = pictures.all_failed(key);
    pictures.copies.all.insert(id.into(), copy);
    if failed {
        pictures.touch();
    }
    // One on the web is left until it is near, as a lazy `<img>` is.
    if probe && !picture.is_web() {
        pictures.sizes.learn(key, pictures.cache.distance(key));
    }
    settle(app);
    // Its tier may be what it was, with what filled it gone or given up on.
    advance(app, key);
    ask_sizes(app);
}

/// Copy `id` went from the page.
pub(crate) fn unmount(app: &mut App, id: &str) {
    let now = now(app);
    let pictures = app.part_mut::<Pictures>();
    let Some(copy) = pictures.copies.all.get(id) else {
        return;
    };
    let key = copy.key.clone();
    let failed = pictures.all_failed(&key);
    pictures.copies.all.remove(id);
    if pictures.all_failed(&key) != failed {
        pictures.touch();
    }
    let pic = pictures.pics.get(&key);
    let reading = pic.is_some_and(|p| p.reading || p.decoding.is_some());
    pictures.cache.release(&key, id, reading, now);
    if !pictures.cache.is_mounted(&key) {
        pictures.sizes.cancel(&key);
    }
    settle(app);
    advance(app, &key);
}

/// Copy `id` was laid out at `rect`. True where that changed any picture.
pub(crate) fn laid_out(app: &mut App, id: &str, rect: [f32; 4]) -> bool {
    let Some(copy) = app.part_mut::<Pictures>().copies.all.get_mut(id) else {
        return false;
    };
    let wide = |rect: Option<[f32; 4]>| rect.map(|[_, _, w, _]| w);
    let resized = wide(copy.rect.replace(rect)) != wide(copy.rect);
    let key = resized.then(|| copy.key.clone());
    let changed = moved(app, |of, _| of == id);
    if let Some(key) = key {
        advance(app, &key);
    }
    changed
}

/// Takes in what the window draws with, and decodes each picture again that needs
/// more or fewer of its pixels for it.
pub(crate) fn see_display(app: &mut App) {
    let facts = app.window.get();
    let pictures = app.part_mut::<Pictures>();
    let mut seen = pictures.copies.seen;
    // Not known until the first frame.
    if facts.scale > 0.0 {
        (seen.density, seen.window) = (facts.scale, facts.size);
    }
    if std::mem::replace(&mut pictures.copies.seen, seen) == seen {
        return;
    }
    let mounted = pictures.pics.keys().filter(|key| pictures.cache.is_mounted(key));
    let mounted: Vec<_> = mounted.cloned().collect();
    mounted.iter().for_each(|key| advance(app, key));
}

/// Judges the copies `which` picks again, after they or their scroller moved.
/// True where that changed any picture.
pub(crate) fn moved(app: &mut App, which: impl Fn(&str, &Copy) -> bool) -> bool {
    let before = app.part_mut::<Pictures>().version;
    see_display(app);
    let pictures = app.part_mut::<Pictures>();
    let crossed = pictures
        .copies
        .all
        .iter()
        .filter(|(id, copy)| which(id, copy))
        .any(|(_, copy)| {
            let root = copy.root.as_ref().and_then(|root| pictures.roots.get(root));
            let Some((rect, root)) = copy.rect.zip(root) else {
                return false;
            };
            near::place(rect, *root, copy.view).0 != copy.view
        });
    if crossed {
        settle(app);
    }
    copies(app);
    app.part_mut::<Pictures>().version != before
}

/// Where a copy with no scroller of its own sits: the viewer's.
pub(crate) fn see(app: &mut App, id: &str, view: View) {
    let now = now(app);
    let pictures = app.part_mut::<Pictures>();
    if let Some(copy) = pictures.copies.all.get_mut(id) {
        copy.view = view;
        pictures.cache.see(&copy.key, id, view, 0.0, now);
    }
}

/// Has the web picture at `url` be `bytes`, for a scene that draws one with no
/// network. No bytes is one that isn't there.
pub fn supply(app: &mut App, url: &str, bytes: &[u8]) {
    app.part_mut::<Pictures>().pic(url).body = Some(bytes.into());
}

/// Lets the picture just sent, now archived at `path`, draw from what the
/// composer already drew it from, so sending it blanks nothing.
pub fn carry(app: &mut App, from: &Picture, path: &str) {
    if let Some(image) = shown(app, &from.key).image.cloned() {
        lend(app, path, image);
    }
}

/// Has the picture `key` draw as `image`, decoded elsewhere, until its own is.
pub fn lend(app: &mut App, key: &str, image: Image) {
    /// Each can be megabytes, and only a row just sent gains from one.
    const CARRIED_MAX: usize = 12;
    let pictures = app.part_mut::<Pictures>();
    pictures.carried.retain(|(k, _)| k != key);
    pictures.carried.push_back((key.into(), image));
    if pictures.carried.len() > CARRIED_MAX {
        pictures.carried.pop_front();
    }
    pictures.touch();
}

/// Plans the budget again and moves every picture it changed one step on.
pub(crate) fn settle(app: &mut App) {
    let now = now(app);
    let pictures = app.part_mut::<Pictures>();
    pictures.measure(now);
    let changed = pictures.plan(now);
    if !changed.is_empty() {
        pictures.touch();
        make_room(app);
    }
    for key in changed {
        advance(app, &key);
    }
    sweep(app, now);
}

/// Looks again when the next kept picture is due to go.
fn sweep(app: &mut App, now: i64) {
    let pictures = app.part_mut::<Pictures>();
    let due = pictures.cache.next_expiry();
    let armed = pictures.sweep;
    let Some(due) = due.filter(|due| armed.is_none_or(|at| *due < at)) else {
        return;
    };
    pictures.sweep = Some(due);
    later(app, (due - now).max(0) as u64, move |app| {
        let pictures = app.part_mut::<Pictures>();
        if pictures.sweep == Some(due) {
            pictures.sweep = None;
        }
        let before = pictures.version;
        settle(app);
        app.part_mut::<Pictures>().version != before
    });
}

/// Takes `key` one step towards what the budget says it should hold: lets its
/// pixels go, reads it, or decodes what was read.
fn advance(app: &mut App, key: &str) {
    let now = now(app);
    let pictures = app.part_mut::<Pictures>();
    #[cfg(test)]
    if pictures.held_reads {
        return;
    }
    let drawn = pictures.cache.is_drawn(key);
    let must_read = pictures.cache.needs_read(key);
    let cached = pictures.cache.cached(key).map(|c| c.source);
    let refused = pictures.cache.was_refused(key);
    let mounted = pictures.cache.is_mounted(key);
    let wants = pictures.cache.wants_bytes(key);
    let failed = pictures.all_failed(key);
    let needs = pictures.copies.need(&pictures.sizes, key);
    let Some(pic) = pictures.pics.get_mut(key) else { return };
    if !drawn {
        pic.image = None;
    }
    if !drawn && !mounted && !pic.reading && pic.decoding.is_none() {
        pictures.pics.remove(key);
        return;
    }
    // Nothing on the page asks for one only kept, so what it has is all it gets.
    if failed || (!mounted && cached.is_none()) {
        return;
    }
    if must_read && pic.url.is_none() {
        return read(app, key);
    }
    if let Some(url) = pic.web().filter(|_| pic.body.is_none()) {
        if wants {
            fetch(app, key, url);
        }
        return;
    }
    let direct = !pic.reading && (!refused || pic.url.is_some());
    let Some(source) = cached.or(direct.then_some(Source::File)) else {
        return;
    };
    let held = pic.image.as_ref().filter(|p| p.of == source);
    if !drawn || held.is_some_and(|p| p.does(needs)) || pic.decoding.as_ref() == Some(&source) {
        return;
    }
    let when = match held {
        Some(_) => pic.resizing.when(needs, now),
        None => When::Now,
    };
    match when {
        When::Then => {}
        // A snapshot has no later.
        When::In(ms) if app.handle().is_some() => {
            let key = key.to_string();
            later(app, ms as u64 + 20, move |app| {
                advance(app, &key);
                false
            });
        }
        When::Now | When::In(_) => decode(app, key, source),
    }
}

/// Decodes `key` from `source`, off the UI thread.
fn decode(app: &mut App, key: &str, source: Source) {
    // It may take more room than it did, drawn all the while.
    make_room(app);
    let gpu = app.handle().is_some() && on_gpu(app) && !app.out_of_sight();
    let (decoder, wire) = (decoder(app), app.wire().clone());
    let pictures = app.part_mut::<Pictures>();
    let held = pictures.cache.bytes(&source);
    let (rooms, seen) = (pictures.copies.rooms(key), pictures.copies.seen);
    let carried = pictures.carried.iter().any(|(path, _)| path == key);
    let pic = pictures.pic(key);
    let again = pic.image.as_ref().filter(|p| p.of == source);
    let held = held
        .or_else(|| pic.body.clone())
        .or_else(|| again.map(|p| p.bytes.clone()));
    // What is drawn stays up meanwhile. With nothing there, a copy is better than a wait.
    let waits = gpu && (carried || pic.image.is_some());
    pic.decoding = Some(source.clone());
    let (path, url) = (key.to_string(), pic.url.clone());
    let work = move || {
        let bytes: Arc<[u8]> = match (held, url) {
            (Some(held), _) => held,
            (None, Some(url)) => source::data_url_bytes(&url)?.into(),
            (None, None) => source::read_own(&wire, &path, || true)?,
        };
        let decoded = source::decode(&decoder, bytes, &rooms, seen)?;
        if waits && decoded.gpu_only {
            source::upload(&decoded.image);
        }
        Some(decoded)
    };
    let key = key.to_string();
    background(app, work, move |app, image, _| decoded(app, &key, source, image));
}

fn decoded(app: &mut App, key: &str, source: Source, image: Option<source::Decoded>) {
    let pictures = app.part_mut::<Pictures>();
    let pic = pictures.pic(key);
    if pic.decoding.as_ref() != Some(&source) {
        return;
    }
    pic.decoding = None;
    let from_url = pic.url.is_some();
    let known = pictures.cache.cached(key).map(|c| c.source);
    let mounted = pictures.cache.is_mounted(key);
    let Some(image) = image else {
        let needs = pictures.copies.need(&pictures.sizes, key);
        let held = pictures.pics.get_mut(key).and_then(|pic| pic.image.as_mut());
        // Asked for only at another scale.
        if let Some(held) = held.filter(|held| held.of == source) {
            held.stuck = needs;
            return;
        }
        pictures.touch();
        return match source {
            Source::File if from_url => fail(app, key),
            Source::File => {
                // One that drew before has moved: ask for it afresh. One that
                // never did is no file of Dray's own.
                if known.is_some() {
                    pictures.cache.forget(key);
                } else {
                    refuse(app, key);
                }
                // One its chat left meanwhile is asked for on coming back.
                if mounted { read(app, key) } else { advance(app, key) }
            }
            Source::Read(_) => {
                pictures.cache.forget(key);
                fail(app, key);
            }
        };
    };
    note(app, key, image.size);
    let (hidden, now) = (app.out_of_sight(), now(app));
    let pictures = app.part_mut::<Pictures>();
    let pic = pictures.pic(key);
    (pic.came, pic.one_size) = (true, image.scale.is_none());
    if source == Source::File {
        pictures.cache.remember(key);
    }
    if pictures.cache.is_drawn(key) && pictures.cache.is_live(key, &source) {
        let source::Decoded {
            image,
            scale,
            mips,
            bytes,
            gpu_only,
            ..
        } = image;
        let of = source;
        pictures.pic(key).image = Some(Pixels {
            of,
            image,
            scale,
            mips,
            bytes,
            stuck: None,
            gpu_only,
            small: None,
            held: None,
            bare: false,
            unsure: hidden,
        });
        pictures.carried.retain(|(path, _)| path != key);
        pictures.landed = now;
        pictures.touch();
        make_room(app);
        see_gpu(app);
        copies(app);
    }
    settle(app);
    // A newer read may have landed while this one decoded.
    advance(app, key);
}

/// Downloads `key` from its web address, unless that is on its way.
fn fetch(app: &mut App, key: &str, url: Arc<str>) {
    let pic = app.part_mut::<Pictures>().pic(key);
    if std::mem::replace(&mut pic.reading, true) {
        return;
    }
    let work = move || source::read_url(&url, source::PATIENCE, || false);
    let key = key.to_string();
    background(app, work, move |app, bytes, _| {
        let pic = app.part_mut::<Pictures>().pic(&key);
        pic.reading = false;
        match bytes {
            Some(bytes) => {
                let size = header_size(&bytes);
                pic.body = Some(bytes.into());
                note(app, &key, size);
                settle(app);
                advance(app, &key);
            }
            None => fail(app, &key),
        }
    });
}

/// Reads `key` through `read_file`, unless a read of it is on its way. What is
/// on screen stays unless the file's bytes changed.
fn read(app: &mut App, key: &str) {
    let pic = app.part_mut::<Pictures>().pic(key);
    if std::mem::replace(&mut pic.reading, true) {
        return;
    }
    let path = key.to_string();
    app.call("read_file", json!({ "path": key }), move |app, reply, _| {
        let url = source::picture_reply(&reply).map(String::from);
        let work = move || url.and_then(|url| source::data_url_bytes(&url));
        background(app, work, move |app, bytes, _| landed(app, &path, bytes));
    });
}

fn landed(app: &mut App, key: &str, bytes: Option<Vec<u8>>) {
    let pictures = app.part_mut::<Pictures>();
    pictures.pic(key).reading = false;
    match bytes {
        Some(bytes) => drop(pictures.cache.read(key, bytes.into())),
        // A recheck that found nothing leaves the picture as it was.
        None if pictures.cache.cached(key).is_some() => {}
        None => return fail(app, key),
    }
    settle(app);
    advance(app, key);
}

/// Neither route found a picture at `key`, for every copy on the page.
fn fail(app: &mut App, key: &str) {
    let pictures = app.part_mut::<Pictures>();
    let pic = pictures.pic(key);
    (pic.image, pic.came) = (None, false);
    for copy in pictures.copies.all.values_mut().filter(|c| c.key == key) {
        copy.failed = true;
    }
    pictures.touch();
    viewer::lost(app, key);
    advance(app, key);
}

fn refuse(app: &mut App, key: &str) {
    let pictures = app.part_mut::<Pictures>();
    pictures.cache.mark_refused(key);
    let refused = pictures.cache.save_refused();
    app.prefs.set(REFUSED_KEY, refused);
}

/// Records a size, and saves them all a moment later.
fn note(app: &mut App, key: &str, size: Option<Size>) {
    let Some(size) = size else { return };
    let pictures = app.part_mut::<Pictures>();
    if !pictures.sizes.note(key, size.w, size.h) {
        return;
    }
    pictures.touch();
    // What asked lets go, should nothing come to draw it.
    if pictures.copies.all.values().any(|c| c.asks && c.key == key) {
        later(app, HANDS_OVER_MS as u64 + 50, |app| {
            let before = version(app);
            settle(app);
            version(app) != before
        });
    }
    make_room(app);
    let pictures = app.part_mut::<Pictures>();
    if source::is_path(key) && !std::mem::replace(&mut pictures.saving, true) {
        later(app, SAVE_AFTER_MS, |app| {
            let pictures = app.part_mut::<Pictures>();
            pictures.saving = false;
            let sizes = source::paths_only(pictures.sizes.save());
            app.prefs.set(STORE_KEY, sizes);
            false
        });
    }
}

/// Asks the nearest picture of unknown size for it, then the next, one at a time.
pub(crate) fn ask_sizes(app: &mut App) {
    let pictures = app.part_mut::<Pictures>();
    if pictures.probing {
        return;
    }
    let Pictures { cache, sizes, pics, .. } = &mut *pictures;
    sizes.measure(|key| cache.distance(key));
    // One being decoded says its own size.
    let busy = |key: &str| pics.get(key).is_some_and(|p| p.decoding.is_some());
    let Some(key) = std::iter::from_fn(|| sizes.next()).find(|key| !busy(key)) else {
        return;
    };
    pictures.probing = true;
    let refused = pictures.cache.was_refused(&key);
    let url = pictures.pics.get(&key).and_then(|p| p.url.clone());
    let (path, wire) = (key.clone(), app.wire().clone());
    let work = move || match url {
        Some(url) => Some(source::data_url_size(&url)),
        None if refused => None,
        None => source::own_size(&wire, &path),
    };
    background(app, work, move |app, size, _| match size {
        Some(size) => asked(app, &key, size),
        None => {
            if !refused {
                refuse(app, &key);
                // Learned late, while the picture already wants its bytes.
                advance(app, &key);
            }
            app.call("read_file", json!({ "path": key }), move |app, reply, _| {
                let size = source::picture_reply(&reply).and_then(source::data_url_size);
                asked(app, &key, size);
            });
        }
    });
}

fn asked(app: &mut App, key: &str, size: Option<Size>) {
    let pictures = app.part_mut::<Pictures>();
    pictures.probing = false;
    match size {
        Some(_) => note(app, key, size),
        None => pictures.sizes.no_answer(key),
    }
    settle(app);
    ask_sizes(app);
}

#[cfg(test)]
#[path = "tests/load.rs"]
pub(crate) mod tests;
