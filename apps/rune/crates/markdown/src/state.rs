//! What reading Markdown leaves behind: folds turned over, copies just made,
//! fences still growing. Held on the app, changed only in handlers.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::Tx;
use ui_base::App;
use ui_code::Fences;
use ui_text::open_link::LinkQuestion;

use crate::picture::Shelf;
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
    pub pictures: Shelf,
    /// How often each message's own part of this has changed, by its key.
    changes: HashMap<String, u64>,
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

impl Reading {
    /// Whether the fold `id`, open by default or not, is open now.
    pub fn is_open(&self, id: &str, by_default: bool) -> bool {
        by_default != self.turned.contains(id)
    }

    /// Has the message holding the block `id` drawn again.
    pub fn touch(&mut self, id: &str) {
        let message = id.rsplit_once('/').map_or(id, |(message, _)| message);
        self.touch_message(message);
    }

    pub fn touch_message(&mut self, key: &str) {
        *self.changes.entry(key.into()).or_default() += 1;
    }

    /// Moves whenever anything the message `key` reads here does.
    pub fn version(&self, key: &str) -> (u64, u64) {
        (
            self.pictures.version,
            self.changes.get(key).copied().unwrap_or_default(),
        )
    }

    /// The message `key` left the screen: only the folds the reader turned
    /// stay. Those of one still arriving go, as the next one takes its key.
    pub fn forget(&mut self, key: &str, live: bool) {
        if live {
            let within = |id: &String| id.rsplit_once('/').is_some_and(|(message, _)| message == key);
            self.turned.retain(|id| !within(id));
        }
        OPENERS.with_borrow_mut(|all| all.remove(key));
        self.changes.remove(key);
        self.fences.remove(key);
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
