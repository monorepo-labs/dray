//! Tool calls in the transcript: one row each, grouped runs, subagents, what
//! each opens to, and the call still being written.
//!
//! `call` says what a row says, `rows` draws it and `bodies` what is under it.

mod bodies;
mod call;
mod rows;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{El, Tx};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::turns::Item;
use ui_base::{App, Part, Place};
use ui_code::{Counts, EditsOpen, Opened, Press, Sides, count_changes};

use rows::How;

/// Between a row and what is under it (`gap-1.5`).
const GAP: f32 = 6.0;

pub struct Tools;

/// What the reader opened.
#[derive(Default)]
struct State {
    /// The visit all this is of. Left and come back to, a chat starts folded.
    visit: u64,
    /// Rows by what the reader last did to them. Not one they never touched.
    open: HashMap<String, bool>,
    /// The folds and long lines opened in each row's code.
    inside: HashMap<String, Opened>,
    /// Which of a patch's files are open, by row.
    edits: HashMap<String, EditsOpen>,
    /// How wide the boxes are that have a word longer than their lines.
    short: HashMap<String, f32>,
    /// What a row nobody touched has open.
    none: (Opened, EditsOpen),
    /// Moves with any of the above: part of an open row's `memo` version.
    touched: u64,
    /// What each edit changed, by event: a diff each, and a row is drawn often.
    counts: RefCell<HashMap<String, Counts>>,
}

impl State {
    fn is_open(&self, key: &str, unless: bool) -> bool {
        self.open.get(key).copied().unwrap_or(unless)
    }

    /// Shuts every row again.
    fn fold_all(&mut self) {
        self.touched += 1;
        self.open.clear();
        self.inside.clear();
        self.edits.clear();
        self.short.clear();
    }

    /// Box `key` has a word too long for it, at this width, or none. True where
    /// that is news.
    fn fit(&mut self, key: &str, short: Option<f32>) -> bool {
        if self.short.get(key).copied() == short {
            return false;
        }
        match short {
            Some(wide) => drop(self.short.insert(key.into(), wide)),
            None => drop(self.short.remove(key)),
        }
        self.touched += 1;
        true
    }

    /// A row that shuts forgets what was opened in it.
    fn set_open(&mut self, key: &str, open: bool) {
        self.touched += 1;
        self.open.insert(key.into(), open);
        if !open {
            self.inside.remove(key);
            self.edits.remove(key);
        }
    }

    fn opened(&self, key: &str) -> &Opened {
        self.inside.get(key).unwrap_or(&self.none.0)
    }

    fn press(&mut self, key: &str, press: Press) {
        self.touched += 1;
        self.inside.entry(key.into()).or_default().press(press);
    }

    fn edits(&self, key: &str) -> &EditsOpen {
        self.edits.get(key).unwrap_or(&self.none.1)
    }

    fn toggle(&mut self, key: &str, edit: &str) {
        self.touched += 1;
        self.edits.entry(key.into()).or_default().toggle(edit);
    }

    fn count(&self, event: &str, sides: &Sides) -> Counts {
        if let Some(known) = self.counts.borrow().get(event) {
            return *known;
        }
        let changes = count_changes(sides);
        self.counts.borrow_mut().insert(event.into(), changes);
        changes
    }
}

/// Reads calls whole that a first read cut short (`completeCall`).
fn ask(app: &mut App, session: &str, calls: impl IntoIterator<Item = String>) {
    app.chats(|store| calls.into_iter().for_each(|call| store.complete_call(session, &call)));
}

impl Part for Tools {
    fn id(&self) -> &'static str {
        "tools"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn moved(&self, app: &mut App, _: &mut Tx) {
        let visit = app.nav.visit;
        let state = app.part_mut::<State>();
        if std::mem::replace(&mut state.visit, visit) != visit {
            state.fold_all();
        }
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Work(session, turns, item) => match item {
                Item::Group(group) => rows::group(app, session, turns, item, group),
                Item::Event(event) => {
                    let call_id = match &event.payload {
                        P::ToolCallStarted { call_id, .. } => call_id,
                        // An edit no call made has no row to stand under.
                        P::FileEdits { call_id, edits } if call_id.as_deref().is_none_or(str::is_empty) => {
                            return rows::patch(app, turns.item_stamp(item), &event.id, edits);
                        }
                        _ => return None,
                    };
                    // One of a run's own is already in that run.
                    let run = turns.run(call_id).filter(|r| !r.inline && event.subagent.is_none());
                    match run {
                        Some(run) => Some(rows::run(app, session, run)),
                        None => rows::call(app, session, turns, event, "", How::default()),
                    }
                }
            },
            Place::OpenCall(session, turns, event) => {
                let how = How {
                    opened: true,
                    bare: false,
                };
                rows::call(app, session, turns, event, "alone/", how)
            }
            Place::LiveCall(name, json) => Some(rows::live(app, name, json)),
            _ => None,
        }
    }
}
