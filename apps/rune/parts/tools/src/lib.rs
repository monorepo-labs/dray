//! Tool calls in the transcript: one row each, grouped runs, subagents, what
//! each opens to, and the call still being written.
//!
//! `call` says what a row says, `rows` draws it, `bodies` what is under it, and
//! `streaming` reads a call before it is whole.

mod bodies;
mod call;
mod rows;
mod streaming;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use rune::{El, Tx};
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
use ui_base::turns::{Event, Item};
use ui_base::{App, Part, Place, json};
use ui_code::diff::{self, DiffState};
use ui_code::{Changes, Lines, ReadRange, Sides, count_changes, edit_sides};

use rows::How;

/// Between a row and what is under it (`gap-1.5`).
const GAP: f32 = 6.0;
/// How long asks for whole calls gather before one goes out.
const BATCH: f64 = 0.016;

pub struct Tools;

/// What the reader opened, and what that takes to draw.
#[derive(Default)]
struct State {
    /// Rows by what the reader last did to them. Not one they never touched.
    open: HashMap<String, bool>,
    diffs: HashMap<String, DiffState>,
    codes: HashMap<String, Lines>,
    /// What each edit changed, by event: a diff each, and a row is drawn often.
    counts: RefCell<HashMap<String, Changes>>,
    /// Calls asked for whole and not here yet, and those the next ask takes.
    asked: HashSet<(String, String)>,
    batch: Vec<(String, String)>,
    /// What a diff's view reads for the frame it outlives its state by.
    none: DiffState,
}

impl State {
    fn is_open(&self, key: &str, unless: bool) -> bool {
        self.open.get(key).copied().unwrap_or(unless)
    }

    fn set_open(&mut self, key: &str, open: bool) {
        self.open.insert(key.into(), open);
    }

    fn diff(&self, key: &str) -> &DiffState {
        self.diffs.get(key).unwrap_or(&self.none)
    }

    fn diff_mut(&mut self, key: &str) -> &mut DiffState {
        self.diffs.get_mut(key).unwrap_or(&mut self.none)
    }

    fn count(&self, event: &str, sides: &Sides) -> Changes {
        if let Some(known) = self.counts.borrow().get(event) {
            return *known;
        }
        let changes = count_changes(sides);
        self.counts.borrow_mut().insert(event.into(), changes);
        changes
    }

    fn has_viewer(&self, key: &str) -> bool {
        self.diffs.contains_key(key) || self.codes.contains_key(key)
    }

    fn drop_viewer(&mut self, key: &str) {
        self.diffs.remove(key);
        self.codes.remove(key);
    }

    fn load(&mut self, key: &str, viewer: Option<&Viewer>) {
        match viewer {
            Some(Viewer::Edit(event)) => {
                let P::ToolCallStarted { input, .. } = &event.payload else {
                    return;
                };
                if let Some(sides) = edit_sides(input) {
                    self.diffs.insert(key.into(), diff::of(&sides));
                }
            }
            Some(Viewer::Read { path, text, start }) => {
                let range = ReadRange {
                    path,
                    text: text.as_str().into(),
                    start: *start,
                };
                self.codes.insert(key.into(), Lines::new(&range));
            }
            None => {}
        }
    }
}

/// What an open row's code is made from. Held by the row, which may be in a
/// transcript this part can't look up again.
#[derive(Clone)]
enum Viewer {
    Edit(Event),
    Read { path: String, text: String, start: u32 },
}

impl Viewer {
    fn of(event: &Event, call: &call::Call) -> Option<Viewer> {
        if call.sides().is_some() {
            return Some(Viewer::Edit(event.clone()));
        }
        let ReadRange { path, text, start } = call.range()?;
        Some(Viewer::Read {
            path: path.into(),
            text: text.into(),
            start,
        })
    }
}

/// Reads calls whole that a first read cut short (`completeCall`). Everything
/// asked for within a frame goes in one.
fn ask(app: &mut App, session: &str, calls: impl IntoIterator<Item = String>, tx: &mut Tx) {
    let state = app.part_mut::<State>();
    let idle = state.batch.is_empty();
    for call in calls {
        let call = (session.to_string(), call);
        if state.asked.insert(call.clone()) {
            state.batch.push(call);
        }
    }
    if idle && !state.batch.is_empty() {
        app.after(BATCH, tx, |app, _| send(app));
    }
}

fn send(app: &mut App) {
    let mut sessions: HashMap<String, Vec<String>> = HashMap::new();
    for (session, call) in std::mem::take(&mut app.part_mut::<State>().batch) {
        sessions.entry(session).or_default().push(call);
    }
    for (session, calls) in sessions {
        let args = json!({ "sessionId": session, "callIds": calls });
        app.call("get_session_calls", args, move |app, reply, _| {
            let asked = &mut app.part_mut::<State>().asked;
            for call in calls {
                asked.remove(&(session.clone(), call));
            }
            // One that failed is asked for again by opening its row.
            let Ok(events) = reply else { return };
            let events: Vec<AgentEvent> = serde_json::from_value(events).unwrap_or_default();
            if let Some(chat) = app.store.chats.get_mut(&session) {
                chat.complete(events);
            }
        });
    }
}

impl Part for Tools {
    fn id(&self) -> &'static str {
        "tools"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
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
                            return bodies::file_edits(app, &event.id, edits);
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
