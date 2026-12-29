//! What reading Markdown leaves behind: folds turned over, copies just made,
//! fences still growing. Held on the app, changed only in handlers.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::Tx;
use ui_base::{App, json};
use ui_code::Fences;
use ui_text::open_link::LinkQuestion;

use crate::render::OpenFile;

/// How long a copy shows its check.
const COPIED: Duration = Duration::from_secs(2);

thread_local! {
    /// Where each message on screen opens files, as it was last drawn with. A
    /// drawing outlives the frame it was made in, so its links ask here.
    static OPENERS: RefCell<HashMap<String, OpenFile>> = RefCell::default();
}

/// Has the links of the message `key` open files with `open`, however long ago
/// they were drawn.
pub fn opens_with(key: &str, open: OpenFile) -> OpenFile {
    OPENERS.with_borrow_mut(|all| all.insert(key.into(), open));
    let key = key.to_string();
    std::rc::Rc::new(move |app, path, line, tx| {
        let open = OPENERS.with_borrow(|all| all.get(&key).cloned());
        if let Some(open) = open {
            open(app, path, line, tx);
        }
    })
}

/// Everything the crate keeps between draws.
#[derive(Default)]
pub struct Reading {
    /// `<details>` that stand other than their text has them.
    turned: HashSet<String>,
    /// What was copied last, which copy it was, and the block it came from.
    copied: Option<(String, u64, String)>,
    copies: u64,
    /// By the message's key.
    pub fences: HashMap<String, Growing>,
    /// The table whose copy menu is up.
    pub menu: Option<Menu>,
    /// The link waiting on an answer.
    pub question: LinkQuestion,
    /// How many sections of a document are drawn.
    pub sections: HashMap<String, usize>,
    /// Files the server says are recordings.
    films: HashSet<String>,
    /// How wide each message with a web picture was laid out, by its key.
    /// With it the most it was given.
    widths: HashMap<String, (f32, f32)>,
    /// How often each message's own part of this has changed, by its key.
    changes: HashMap<String, u64>,
    /// Where the reader left the code and tables they scrolled: by message, then
    /// by which of its blocks it is.
    scrolled: HashMap<String, HashMap<String, [f32; 2]>>,
}

/// A table's open copy menu: up while the pointer or the focus is in it.
pub struct Menu {
    pub id: String,
    pub cells: Vec<Vec<String>>,
    pub over: bool,
    pub within: bool,
}

/// The fences of a message still arriving, and whether a timer is on them.
#[derive(Default)]
pub struct Growing {
    pub fences: Fences,
    pub timed: bool,
}

/// The message holding the block `id`.
fn message_of(id: &str) -> &str {
    id.rsplit_once('/').map_or(id, |(message, _)| message)
}

impl Reading {
    /// Whether the fold `id`, open by default or not, is open now.
    pub fn is_open(&self, id: &str, by_default: bool) -> bool {
        by_default != self.turned.contains(id)
    }

    /// Has the message holding the block `id` drawn again.
    pub fn touch(&mut self, id: &str) {
        self.touch_message(message_of(id));
    }

    pub fn touch_message(&mut self, key: &str) {
        *self.changes.entry(key.into()).or_default() += 1;
    }

    /// Moves whenever anything the message `key` reads here does.
    pub fn version(&self, key: &str) -> u64 {
        self.changes.get(key).copied().unwrap_or_default()
    }

    /// How wide the message `key` was last laid out, where it had to say.
    pub fn width(&self, key: &str) -> f32 {
        self.widths.get(key).map_or(f32::INFINITY, |(width, _)| *width)
    }

    /// The most room the message `key` was given as it was last measured.
    pub fn given(&self, key: &str) -> Option<f32> {
        self.widths.get(key).map(|(_, given)| *given)
    }

    /// The message `key` was laid out `width` wide, of the `given` it may take. True where
    /// that is news.
    pub fn laid_out(&mut self, key: &str, width: f32, given: f32) -> bool {
        // A layout moves by less than a pixel for no reason of the reader's.
        let width = width.floor();
        if self.width(key) == width && self.given(key) == Some(given) {
            return false;
        }
        self.widths.insert(key.into(), (width, given));
        true
    }

    /// Whether the file at `path` is known to be a recording.
    pub fn plays(&self, path: &str) -> bool {
        self.films.contains(path)
    }

    /// The message `key` left the screen: only the folds the reader turned
    /// stay. Those of one still arriving go, as the next one takes its key. True
    /// where something else on screen goes with it.
    pub fn forget(&mut self, key: &str, live: bool) -> bool {
        if live {
            self.turned.retain(|id| message_of(id) != key);
        }
        let menu = self.menu.take_if(|m| message_of(&m.id) == key);
        let opener = OPENERS.with_borrow_mut(|all| all.remove(key));
        self.changes.remove(key);
        self.fences.remove(key);
        // The next draw puts it back where the message only moved.
        live || menu.is_some() || opener.is_some()
    }

    /// The reader scrolled the block `nth` of `message` to `at`.
    pub fn scroll(&mut self, message: &str, nth: &str, at: [f32; 2]) {
        if at != [0.0; 2] {
            let boxes = self.scrolled.entry(message.into()).or_default();
            boxes.insert(nth.into(), at);
        } else if let Some(boxes) = self.scrolled.get_mut(message) {
            boxes.remove(nth);
        }
    }

    /// Where the reader left the block `nth` of `message`, where they moved it.
    pub fn scrolled(&self, message: &str, nth: &str) -> Option<[f32; 2]> {
        self.scrolled.get(message)?.get(nth).copied()
    }

    /// The message `from` is called `to` from now on.
    pub fn renamed(&mut self, from: &str, to: &str) {
        if let Some(boxes) = self.scrolled.remove(from) {
            self.scrolled.insert(to.into(), boxes);
        }
    }

    pub fn turn(&mut self, id: &str) {
        if !self.turned.remove(id) {
            self.turned.insert(id.into());
        }
        self.touch(id);
    }

    pub fn is_copied(&self, id: &str) -> bool {
        self.copied.as_ref().is_some_and(|(copied, ..)| copied == id)
    }
}

/// Has every fold and every block that scrolls stand as its text has it, as in a
/// chat left and come back to.
pub fn fold_all(app: &mut App) {
    let reading = app.part_mut::<Reading>();
    reading.scrolled.clear();
    for id in std::mem::take(&mut reading.turned) {
        reading.touch(&id);
    }
}

/// A message naming a video at `path` came on screen. The server says whether
/// it is one. A refusal is not kept, so a file written later still plays.
pub fn admit(app: &mut App, path: &str) {
    if app.part_mut::<Reading>().plays(path) {
        return;
    }
    let asked = path.to_string();
    app.call("read_file", json!({ "path": path }), move |app, reply, _| {
        if reply.is_ok_and(|body| body["kind"] == "video") {
            app.part_mut::<Reading>().films.insert(asked);
        }
    });
}

/// Copies `text` from the block `block`, and shows `id`'s check for two seconds.
pub fn copy(app: &mut App, block: &str, id: &str, text: String, tx: &mut Tx) {
    tx.copy(text);
    let reading = app.part_mut::<Reading>();
    reading.copies += 1;
    if let Some((_, _, before)) = reading.copied.take() {
        reading.touch(&before);
    }
    reading.touch(block);
    let mine = reading.copies;
    reading.copied = Some((id.into(), mine, block.into()));
    later(app, COPIED, move |app, _| {
        let reading = app.part_mut::<Reading>();
        if let Some((_, _, block)) = reading.copied.take_if(|(_, copy, _)| *copy == mine) {
            reading.touch(&block);
        }
    });
}

/// Runs `f` on the app after `wait`. Never, in a snapshot.
pub fn later(app: &App, wait: Duration, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        handle.update(f);
    });
}
