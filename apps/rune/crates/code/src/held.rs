//! Work done on a text once and kept: its lines, its diff and its colours.
//!
//! A short text is worked out where it is asked for, so it is drawn whole on
//! its first frame. A long one goes to a worker (`DiffWorkerPool`), and whoever
//! asked draws a stand-in until [`version`] moves.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use crate::highlight::{Paint, of_file, tagged};
use crate::hunks::{FileDiff, Text};
use crate::rows::{Cell, Kind, Opened, Row, rows};
use crate::sides::{ReadRange, Sides};
use crate::words::marks;

/// Longer than this goes to a worker. A millisecond or so in a release build.
const AT_ONCE: usize = 16 * 1024;
/// How much of each kind is kept, oldest out first.
const KEPT_BYTES: usize = 48 << 20;
/// Highlighted fences kept (`MAX_HIGHLIGHTS`).
const KEPT_FENCES: usize = 500;
const WORKERS: usize = 2;

/// Names a text by its path and its content, so two files called `index.ts` or
/// two versions of one never share colours.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    path: String,
    sizes: (Option<usize>, usize),
    hash: u64,
}

impl Key {
    fn new(path: &str, old: Option<&str>, new: &str) -> Key {
        let mut hash = DefaultHasher::new();
        (old, new).hash(&mut hash);
        Key {
            path: path.into(),
            sizes: (old.map(str::len), new.len()),
            hash: hash.finish(),
        }
    }

    pub fn sides(sides: &Sides) -> Key {
        Key::new(&sides.path, sides.old.as_deref(), &sides.new)
    }

    pub fn range(range: &ReadRange) -> Key {
        Key::new(&range.path, None, &range.text)
    }

    fn size(&self) -> usize {
        self.sizes.0.unwrap_or(0) + self.sizes.1
    }
}

type Marks = Vec<Range<usize>>;

/// A diff ready to draw.
#[derive(Debug)]
pub(crate) struct Edit {
    pub diff: FileDiff,
    pub old: Paint,
    pub new: Paint,
    /// The changed words of each pair of lines, by the new one.
    words: HashMap<usize, (Marks, Marks)>,
}

impl Edit {
    pub fn new(sides: &Sides) -> Edit {
        let lang = of_file(&sides.path);
        let diff = FileDiff::new(sides.old.as_deref(), &sides.new);
        let mut words = HashMap::new();
        for row in rows(&diff, false, &Opened::default()) {
            let Row::One(Cell::Line(line)) = row else { continue };
            if let (Kind::Added, Some(new), Some(old)) = (line.kind, line.new, line.partner) {
                words.insert(new, marks(diff.old.line(old).1, diff.new.line(new).1));
            }
        }
        Edit {
            old: Paint::new(lang, &diff.old.text),
            new: Paint::new(lang, &diff.new.text),
            diff,
            words,
        }
    }

    /// The changed words of the old line and of the new one it is paired with.
    pub fn words(&self, new: usize) -> Option<&(Marks, Marks)> {
        self.words.get(&new)
    }
}

/// A text ready to draw.
#[derive(Debug)]
pub(crate) struct Code {
    pub text: Text,
    pub paint: Paint,
}

struct Shelf<T> {
    held: Mutex<HashMap<Key, Slot<T>>>,
}

struct Slot<T> {
    /// `None` while a worker has it.
    ready: Option<Arc<T>>,
    used: u64,
}

static CLOCK: AtomicU64 = AtomicU64::new(0);
static LANDED: AtomicU64 = AtomicU64::new(0);
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static EDITS: LazyLock<Shelf<Edit>> = LazyLock::new(Shelf::default);
static CODES: LazyLock<Shelf<Code>> = LazyLock::new(Shelf::default);
static FENCES: LazyLock<Shelf<Code>> = LazyLock::new(Shelf::default);

/// Moves each time a worker finishes a text. Part of the `memo` version of
/// anything that draws code.
pub fn version() -> u64 {
    LANDED.load(Ordering::Acquire)
}

/// `wake` is called off the UI thread each time a worker finishes, and must
/// make the window draw again. The first one set stays.
pub fn on_ready(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

pub(crate) fn edit(sides: &Sides) -> Option<Arc<Edit>> {
    EDITS.get(Key::sides(sides), KEPT_BYTES, usize::MAX, || {
        let sides = sides.clone();
        move || Edit::new(&sides)
    })
}

pub(crate) fn code(range: &ReadRange) -> Option<Arc<Code>> {
    CODES.get(Key::range(range), KEPT_BYTES, usize::MAX, || {
        let range = range.clone();
        move || Code::new(Text::new(&range.text), of_file(&range.path))
    })
}

/// A Markdown fence. `tag` is its info string, a language and not a file name.
pub(crate) fn fence(tag: &str, code: &str) -> Option<Arc<Code>> {
    let tag = tag.trim().to_lowercase();
    FENCES.get(Key::new(&tag, None, code), KEPT_BYTES, KEPT_FENCES, || {
        let (tag, code) = (tag.clone(), code.to_string());
        move || Code::new(Text::new(&code), tagged(&tag))
    })
}

impl Code {
    fn new(text: Text, lang: Option<rune_highlights::Lang>) -> Code {
        let paint = Paint::new(lang, &text.text);
        Code { text, paint }
    }
}

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Shelf { held: Mutex::default() }
    }
}

impl<T: Send + Sync + 'static> Shelf<T> {
    fn get<J: FnOnce() -> T + Send + 'static>(
        &'static self,
        key: Key,
        bytes: usize,
        count: usize,
        job: impl FnOnce() -> J,
    ) -> Option<Arc<T>> {
        let used = CLOCK.fetch_add(1, Ordering::Relaxed);
        if let Some(slot) = self.lock().get_mut(&key) {
            slot.used = used;
            return slot.ready.clone();
        }
        let job = job();
        if key.size() <= AT_ONCE {
            let ready = Arc::new(job());
            self.keep(key, Some(ready.clone()), used, bytes, count);
            return Some(ready);
        }
        self.keep(key.clone(), None, used, bytes, count);
        let sent = JOBS.send(Box::new(move || {
            // A text that cannot be worked out is dropped, and drawn plain for good.
            let Ok(done) = catch_unwind(AssertUnwindSafe(job)) else {
                return;
            };
            if let Some(slot) = self.lock().get_mut(&key) {
                slot.ready = Some(Arc::new(done));
            }
            LANDED.fetch_add(1, Ordering::Release);
            if let Some(wake) = WAKE.get() {
                wake();
            }
        }));
        if sent.is_err() {
            log::error!("the code workers are gone");
        }
        None
    }

    fn keep(&self, key: Key, ready: Option<Arc<T>>, used: u64, bytes: usize, count: usize) {
        let mut held = self.lock();
        make_room(&mut held, bytes.saturating_sub(key.size()), count);
        held.insert(key, Slot { ready, used });
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Key, Slot<T>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Drops the longest unused until what is left fits. One a worker has stays.
fn make_room<T>(held: &mut HashMap<Key, Slot<T>>, bytes: usize, count: usize) {
    let mut total: usize = held.keys().map(Key::size).sum();
    while total > bytes || held.len() >= count {
        let ready = held.iter().filter(|(_, slot)| slot.ready.is_some());
        let Some(oldest) = ready.min_by_key(|(_, slot)| slot.used).map(|(key, _)| key.clone()) else {
            return;
        };
        total -= oldest.size();
        held.remove(&oldest);
    }
}

type Job = Box<dyn FnOnce() + Send>;

static JOBS: LazyLock<Sender<Job>> = LazyLock::new(|| {
    let (send, receive) = channel::<Job>();
    let receive = Arc::new(Mutex::new(receive));
    for n in 0..WORKERS {
        let receive: Arc<Mutex<Receiver<Job>>> = receive.clone();
        let run = move || {
            loop {
                let next = receive.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok(job) = next else { return };
                job();
            }
        };
        if let Err(e) = std::thread::Builder::new().name(format!("code-{n}")).spawn(run) {
            log::error!("no thread to highlight code on: {e}");
        }
    }
    send
});

#[cfg(test)]
mod tests {
    use super::*;

    fn sides(path: &str, old: Option<&str>, new: &str) -> Sides {
        Sides {
            path: path.into(),
            old: old.map(Into::into),
            new: new.into(),
        }
    }

    #[test]
    fn keyed_on_the_whole_path_and_the_content() {
        let key = |path, text| Key::sides(&sides(path, None, text));
        let a = key("src/a/index.ts", "one");
        assert_ne!(a, key("src/b/index.ts", "one"));
        assert_ne!(a, key("src/a/index.ts", "one\ntwo"));
        assert_eq!(a, key("src/a/index.ts", "one"));
        assert_ne!(
            a,
            Key::sides(&sides("src/a/index.ts", Some(""), "one")),
            "a file made is not one filled"
        );
    }

    #[test]
    fn a_long_text_lands_later() {
        let long = "let a = 1;\n".repeat(AT_ONCE / 8);
        let range = ReadRange {
            path: "long.rs".into(),
            text: long,
            start_line: 1,
        };
        let before = version();
        assert!(code(&range).is_none());
        for _ in 0..1000 {
            if let Some(code) = code(&range) {
                assert!(version() > before);
                assert_eq!(code.text.len(), AT_ONCE / 8);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("it never landed");
    }

    #[test]
    fn the_longest_unused_goes_first() {
        let slot = |used| Slot {
            ready: Some(Arc::new(())),
            used,
        };
        let key = |n: usize| Key::new(&n.to_string(), None, "x");
        let mut held: HashMap<_, _> = (0..4).map(|n| (key(n), slot(10 - n as u64))).collect();
        make_room(&mut held, usize::MAX, 3);
        assert_eq!(held.len(), 2);
        assert!(held.contains_key(&key(0)) && held.contains_key(&key(1)));
        make_room(&mut held, 1, usize::MAX);
        assert_eq!(held.keys().next(), Some(&key(0)));
    }
}
