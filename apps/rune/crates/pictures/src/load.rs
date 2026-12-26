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

use rune::{GpuBudget, Image, ImageCache, Tx};
use ui_base::store::time::now_millis;
use ui_base::{App, json};

use crate::cache::{Cache, REFUSED_KEY, Source, View};
use crate::near::{self, Root};
use crate::size::{STORE_KEY, Sizes};
use crate::source::{self, Picture};
use crate::thumbnail::Thumbs;
use crate::viewer::{self, Viewer};
use crate::{Size, header_size};

/// Sizes learned within this of each other are saved once.
const SAVE_AFTER_MS: u64 = 1000;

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
    copies: HashMap<String, Copy>,
    /// Pictures just sent, oldest first, by where they were archived ([`carry`]).
    carried: VecDeque<(String, Image)>,
    pics: HashMap<String, Pic>,
    decoder: Option<Arc<ImageCache>>,
    /// Sizes and refusals from earlier launches are in.
    loaded: bool,
    probing: bool,
    saving: bool,
    /// When the next look for pictures kept too long is due.
    sweep: Option<i64>,
    version: u64,
    #[cfg(test)]
    held_reads: bool,
    /// Work a test is holding back, as a slow disk or server would.
    #[cfg(test)]
    held_work: Option<VecDeque<Work>>,
}

#[cfg(test)]
type Work = Box<dyn FnOnce(&mut App)>;

/// One mounted copy of a picture.
pub(crate) struct Copy {
    pub(crate) key: String,
    pub(crate) root: Option<String>,
    rect: Option<[f32; 4]>,
    view: View,
    /// Neither route found it a picture. Its own, since a file named before it
    /// was written is asked for afresh where it is named again.
    failed: bool,
}

/// What is held of one picture, whatever shows it.
#[derive(Default)]
struct Pic {
    url: Option<Arc<str>>,
    /// What came from its web address, kept so going far and coming back does
    /// not download it again.
    body: Option<Arc<[u8]>>,
    /// The pixels on screen, and what they were decoded from. The old ones stay
    /// until new ones have decoded.
    image: Option<(Source, Image)>,
    decoding: Option<Source>,
    /// A read of its file, or of its web address, is on its way.
    reading: bool,
    /// It drew since anything last failed to find it. A copy that failed before
    /// then says so of itself alone.
    came: bool,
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
}

/// What to draw for picture `key`.
pub fn shown<'a>(app: &'a App, key: &str) -> Drawn<'a> {
    let held = app.part::<Pictures>();
    let decoded = held.and_then(|p| Some(&p.pics.get(key)?.image.as_ref()?.1));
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
    }
}

/// What the picture `key` drawn as `id` is mounted as. Another picture in the
/// same place is another copy, or the first one's hold would outlive it.
pub(crate) fn copy_id(id: &str, key: &str) -> String {
    format!("picture/{id}/{key}")
}

/// Whether copy `id` found no picture.
pub(crate) fn copy_failed(app: &App, id: &str) -> bool {
    let copy = app.part::<Pictures>().and_then(|p| p.copies.get(id));
    copy.is_some_and(|c| c.failed)
}

/// Moves whenever any picture would draw differently, for a row's `memo` version.
pub fn version(app: &App) -> u64 {
    app.part::<Pictures>().map_or(0, |p| p.version)
}

impl Pictures {
    fn plan(&mut self, now: i64) -> Vec<String> {
        let sizes = &self.sizes;
        self.cache.plan(now, |key| sizes.known(key))
    }

    /// Copies' distances as they are now: they move with every scroll, which
    /// changes no picture's tier by itself.
    fn measure(&mut self, now: i64) {
        for (id, copy) in &mut self.copies {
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
        let mut copies = self.copies.values().filter(|c| c.key == key).peekable();
        copies.peek().is_some() && copies.all(|c| c.failed)
    }
}

/// Gives the GPU room for every drawn picture. Rune's own cap is 48MB, two Retina
/// screenshots, and past it one still being uploaded is let go again every frame
/// and never shows. A snapshot draws once, before a budgeted upload would land.
fn make_room(app: &App) {
    /// For what else the app draws: avatars, icons and stills.
    const OTHERS: usize = 48 * 1024 * 1024;
    let Some(pictures) = app.handle().and(app.part::<Pictures>()) else {
        return;
    };
    let drawn = pictures.cache.drawn_bytes(|key| pictures.sizes.known(key));
    // A picture's smaller copies of itself come to a third of it.
    let resident = (drawn + drawn / 3 + OTHERS) as u64;
    ImageCache::set_gpu_budget(Some(GpuBudget { resident, volatile: 0 }));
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

/// Copy `id` of `picture` came on the page, `view` saying where until a layout
/// in `root` does. `probe` asks its size while it is unknown, for one whose
/// place on the page depends on it.
pub(crate) fn mount(app: &mut App, picture: &Picture, id: &str, root: Option<&Root>, view: View, probe: bool) {
    load_saved(app);
    let key = &picture.key;
    // One read through `read_file` may have been rewritten since.
    let recheck = app.part_mut::<Pictures>().cache.cached(key).is_some_and(|c| c.recheck);
    hold(app, picture, id, root, view, probe);
    if recheck && app.part_mut::<Pictures>().cache.wants_bytes(key) {
        read(app, key);
    }
}

/// [`mount`], without asking again for a file already read: the viewer's copies
/// are of what the page shows.
pub(crate) fn hold(app: &mut App, picture: &Picture, id: &str, root: Option<&Root>, view: View, probe: bool) {
    load_saved(app);
    let now = now(app);
    let key = &picture.key;
    let pictures = app.part_mut::<Pictures>();
    pictures.pic(key).url = picture.url.clone();
    pictures.cache.hold(key, id, now);
    pictures.cache.see(key, id, view, 0.0, now);
    let copy = Copy {
        key: key.clone(),
        root: root.map(|r| r.0.clone()),
        rect: None,
        view,
        failed: false,
    };
    let failed = pictures.all_failed(key);
    pictures.copies.insert(id.into(), copy);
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
    let Some(copy) = pictures.copies.get(id) else { return };
    let key = copy.key.clone();
    let failed = pictures.all_failed(&key);
    pictures.copies.remove(id);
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
    let Some(copy) = app.part_mut::<Pictures>().copies.get_mut(id) else {
        return false;
    };
    copy.rect = Some(rect);
    moved(app, |of, _| of == id)
}

/// Judges the copies `which` picks again, after they or their scroller moved.
/// True where that changed any picture.
pub(crate) fn moved(app: &mut App, which: impl Fn(&str, &Copy) -> bool) -> bool {
    let pictures = app.part_mut::<Pictures>();
    let crossed = pictures
        .copies
        .iter()
        .filter(|(id, copy)| which(id, copy))
        .any(|(_, copy)| {
            let root = copy.root.as_ref().and_then(|root| pictures.roots.get(root));
            let Some((rect, root)) = copy.rect.zip(root) else {
                return false;
            };
            near::place(rect, *root, copy.view).0 != copy.view
        });
    let before = pictures.version;
    if crossed {
        settle(app);
    }
    app.part_mut::<Pictures>().version != before
}

/// Where a copy with no scroller of its own sits: the viewer's.
pub(crate) fn see(app: &mut App, id: &str, view: View) {
    let now = now(app);
    let pictures = app.part_mut::<Pictures>();
    if let Some(copy) = pictures.copies.get_mut(id) {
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
    let has = pic.image.as_ref().is_some_and(|(of, _)| *of == source);
    if drawn && !has && pic.decoding.as_ref() != Some(&source) {
        decode(app, key, source);
    }
}

/// Decodes `key` from `source`, off the UI thread.
fn decode(app: &mut App, key: &str, source: Source) {
    let (decoder, wire) = (decoder(app), app.wire().clone());
    let pictures = app.part_mut::<Pictures>();
    let held = pictures.cache.bytes(&source);
    let pic = pictures.pic(key);
    let held = held.or_else(|| pic.body.clone());
    pic.decoding = Some(source.clone());
    let (path, url) = (key.to_string(), pic.url.clone());
    let work = move || {
        let bytes: Arc<[u8]> = match (held, url) {
            (Some(held), _) => held,
            (None, Some(url)) => source::data_url_bytes(&url)?.into(),
            (None, None) => source::read_own(&wire, &path, || true)?,
        };
        source::decode(&decoder, bytes)
    };
    let key = key.to_string();
    background(app, work, move |app, image, _| decoded(app, &key, source, image));
}

fn decoded(app: &mut App, key: &str, source: Source, image: Option<Image>) {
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
    if let Some([w, h]) = image.intrinsic_size() {
        note(app, key, Size::new(w.round() as u32, h.round() as u32));
    }
    let pictures = app.part_mut::<Pictures>();
    pictures.pic(key).came = true;
    if source == Source::File {
        pictures.cache.remember(key);
    }
    if pictures.cache.is_drawn(key) && pictures.cache.is_live(key, &source) {
        pictures.pic(key).image = Some((source, image));
        pictures.carried.retain(|(path, _)| path != key);
        pictures.touch();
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
    for copy in pictures.copies.values_mut().filter(|c| c.key == key) {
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
