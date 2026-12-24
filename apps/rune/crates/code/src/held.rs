//! Work done on a text once and kept: its lines, its diff and its colours.
//!
//! A short text is worked out where it is asked for, so it is drawn whole on
//! its first frame. A long one is laid out there and coloured by a worker
//! (`DiffWorkerPool`): whoever asked draws it plain until [`version`] moves.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use rune_highlights::Lang;

use crate::highlight::{MAX_LINES, Paint, of_file, tagged};
use crate::hunks::{FileDiff, Text};
use crate::rows::{Cell, Kind, Opened, Row, rows};
use crate::sides::{ReadRange, Sides};
use crate::words::marks;

/// Longer than this goes to a worker. A millisecond or so in a release build.
const AT_ONCE: usize = 16 * 1024;
/// How much of each kind is kept, oldest out first.
const KEPT_BYTES: usize = 16 << 20;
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

    /// Names a diff.
    pub fn sides(sides: &Sides) -> Key {
        Key::new(&sides.path, sides.old.as_deref(), &sides.new)
    }

    /// Names a read.
    pub fn range(range: &ReadRange) -> Key {
        Key::new(&range.path, None, &range.text)
    }

    /// Names the content alone.
    pub fn content(&self) -> u64 {
        self.hash
    }

    fn size(&self) -> usize {
        self.sizes.0.unwrap_or(0) + self.sizes.1
    }
}

type Marks = Vec<Range<usize>>;

/// Something drawn at once in the theme's plain text, then in its colours.
trait Work: Send + Sync + 'static {
    fn coloured(&self) -> Self;
}

/// A diff ready to draw.
#[derive(Debug)]
pub(crate) struct Edit {
    pub diff: Arc<FileDiff>,
    lang: Option<Lang>,
    pub old: Paint,
    pub new: Paint,
    /// The changed words of each pair of lines, by the new one.
    words: HashMap<usize, (Marks, Marks)>,
    /// Whether the colours and the words are in.
    pub coloured: bool,
}

impl Edit {
    /// The lines and folds of `sides`, with no colours yet.
    pub fn plain(sides: &Sides) -> Edit {
        Edit {
            diff: Arc::new(FileDiff::new(sides.old.as_deref(), &sides.new)),
            lang: of_file(&sides.path),
            old: Paint::default(),
            new: Paint::default(),
            words: HashMap::new(),
            coloured: false,
        }
    }

    /// The changed words of the old line and of the new one it is paired with.
    pub fn words(&self, new: usize) -> Option<&(Marks, Marks)> {
        self.words.get(&new)
    }
}

impl Work for Edit {
    fn coloured(&self) -> Edit {
        let diff = &self.diff;
        let mut words = HashMap::new();
        for row in rows(diff, false, &Opened::default()) {
            let Row::One(Cell::Line(line)) = row else { continue };
            if let (Kind::Added, Some(new), Some(old)) = (line.kind, line.new, line.partner) {
                words.insert(new, marks(diff.old.line(old).1, diff.new.line(new).1));
            }
        }
        let lang = self.lang.filter(|_| diff.total_lines() <= MAX_LINES);
        Edit {
            old: Paint::of_file(lang, &diff.old.text),
            new: Paint::of_file(lang, &diff.new.text),
            diff: diff.clone(),
            lang,
            words,
            coloured: true,
        }
    }
}

/// A text ready to draw.
#[derive(Debug)]
pub(crate) struct Code {
    pub text: Arc<Text>,
    lang: Option<Lang>,
    /// A fence has none of a file's limits.
    fence: bool,
    pub paint: Paint,
    /// Whether the colours are in.
    pub coloured: bool,
}

impl Code {
    fn plain(text: &str, lang: Option<Lang>, fence: bool) -> Code {
        Code {
            text: Arc::new(Text::new(text)),
            lang,
            fence,
            paint: Paint::default(),
            coloured: false,
        }
    }
}

impl Work for Code {
    fn coloured(&self) -> Code {
        let paint = if self.fence {
            Paint::new(self.lang, &self.text.text)
        } else {
            let lang = self.lang.filter(|_| self.text.len() <= MAX_LINES);
            Paint::of_file(lang, &self.text.text)
        };
        Code {
            text: self.text.clone(),
            paint,
            coloured: true,
            ..*self
        }
    }
}

struct Shelf<T> {
    held: Mutex<HashMap<Key, Slot<T>>>,
}

struct Slot<T> {
    value: Arc<T>,
    /// A worker has it.
    busy: bool,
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

pub(crate) fn edit(sides: &Sides) -> Arc<Edit> {
    EDITS.get(Key::sides(sides), usize::MAX, || Edit::plain(sides))
}

pub(crate) fn code(range: &ReadRange) -> Arc<Code> {
    CODES.get(Key::range(range), usize::MAX, || {
        Code::plain(&range.text, of_file(&range.path), false)
    })
}

/// A Markdown fence. `tag` is its info string, a language and not a file name.
pub(crate) fn fence(tag: &str, code: &str) -> Arc<Code> {
    let tag = tag.trim().to_lowercase();
    FENCES.get(Key::new(&tag, None, code), KEPT_FENCES, || {
        Code::plain(code, tagged(&tag), true)
    })
}

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Shelf { held: Mutex::default() }
    }
}

impl<T: Work> Shelf<T> {
    fn get(&'static self, key: Key, count: usize, plain: impl FnOnce() -> T) -> Arc<T> {
        let used = CLOCK.fetch_add(1, Ordering::Relaxed);
        if let Some(slot) = self.lock().get_mut(&key) {
            slot.used = used;
            return slot.value.clone();
        }
        let plain = plain();
        if key.size() <= AT_ONCE {
            let value = Arc::new(plain.coloured());
            self.keep(key, value.clone(), false, used, count);
            return value;
        }
        let plain = Arc::new(plain);
        self.keep(key.clone(), plain.clone(), true, used, count);
        let work = plain.clone();
        let sent = JOBS.send(Box::new(move || {
            // A text that cannot be coloured stays plain.
            let done = catch_unwind(AssertUnwindSafe(|| work.coloured()));
            let landed = done.is_ok();
            if let Some(slot) = self.lock().get_mut(&key) {
                slot.busy = false;
                if let Ok(done) = done {
                    slot.value = Arc::new(done);
                }
            }
            if !landed {
                return;
            }
            LANDED.fetch_add(1, Ordering::Release);
            if let Some(wake) = WAKE.get() {
                wake();
            }
        }));
        if sent.is_err() {
            log::error!("the code workers are gone");
        }
        plain
    }

    fn keep(&self, key: Key, value: Arc<T>, busy: bool, used: u64, count: usize) {
        let mut held = self.lock();
        make_room(&mut held, KEPT_BYTES.saturating_sub(key.size()), count);
        held.insert(key, Slot { value, busy, used });
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Key, Slot<T>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Drops the longest unused until what is left fits. One a worker has stays.
fn make_room<T>(held: &mut HashMap<Key, Slot<T>>, bytes: usize, count: usize) {
    let mut total: usize = held.keys().map(Key::size).sum();
    while total > bytes || held.len() >= count {
        let idle = held.iter().filter(|(_, slot)| !slot.busy);
        let Some(oldest) = idle.min_by_key(|(_, slot)| slot.used).map(|(key, _)| key.clone()) else {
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
    fn a_long_texts_colours_land_later() {
        let long = "let a = 1;\n".repeat(AT_ONCE / 8);
        let range = ReadRange {
            path: "long.rs".into(),
            text: long,
            start_line: 1,
        };
        let before = version();
        let plain = code(&range);
        assert!(!plain.coloured);
        assert_eq!(plain.text.len(), AT_ONCE / 8, "its lines are there at once");
        for _ in 0..1000 {
            let code = code(&range);
            if code.coloured {
                assert!(version() > before);
                assert!(code.paint.on(0..11).count() > 0);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("it never landed");
    }

    #[test]
    fn the_longest_unused_goes_first() {
        let slot = |used| Slot {
            value: Arc::new(()),
            busy: false,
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
