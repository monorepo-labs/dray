//! What the panel holds of the bot on screen, and how it is kept current
//! (`useLibrary.ts`, `useRoutines.ts`, and what `MorePanel.tsx` remembers).

use std::collections::HashMap;
use std::time::Duration;

use rune::{TextEdit, Tx};
use ui_base::dray_core::routines::Routine;
use ui_base::dray_core::store::SessionStatus;
use ui_base::store::place::qualify;
use ui_base::store::{Store, server_of_path};
use ui_base::{App, Page, Value, error_text, json};
use ui_docs::library_key;

pub use crate::library::Group;
use crate::library::{self, Entry, Library};
use crate::runs;

/// Both lists are read again this often, which is a reconnect's catch-up.
const EVERY: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct State {
    /// The bot these lists are of. Empty outside a bot's chat.
    pub bot: String,
    session: String,
    /// A page stands where the panel was, and what it remembered is dropped.
    away: bool,
    busy: bool,
    pub library: Library,
    pub library_error: Option<String>,
    pub routines: Vec<Routine>,
    pub routines_error: Option<String>,
    pub shelf: Shelf,
    /// The order the cards were first drawn in, by routine id.
    rank: Option<HashMap<String, usize>>,
    /// The routine last opened. Kept over a switch of bot, so coming back finds it.
    open_routine: Option<String>,
    pub details: Option<Details>,
    /// The session and the entry of the doc last opened, kept the same way.
    open_doc: Option<(String, String)>,
    reading: Option<Reading>,
    pub doc_error: Option<String>,
}

/// What the Library section remembers while it is drawn.
#[derive(Default)]
pub struct Shelf {
    pub filter: Option<Group>,
    /// The search box, while it is open.
    pub query: Option<TextEdit>,
    /// Rows shown, by chat.
    pub shown: HashMap<String, usize>,
}

/// One read of a doc. A new one is due when any of it moves.
#[derive(Clone, PartialEq)]
struct Reading {
    store: String,
    path: String,
    at: String,
    again: u32,
}

/// A routine being read and edited.
pub struct Details {
    pub id: String,
    pub name: Field,
    pub prompt: Field,
    pub saving: bool,
}

/// A draft that follows the server's text until the reader changes it.
pub struct Field {
    pub edit: TextEdit,
    from: String,
    /// Typed in, even if it reads as it did again.
    touched: bool,
}

impl Field {
    fn new(text: &str) -> Field {
        Field {
            edit: TextEdit::new(text),
            from: text.into(),
            touched: false,
        }
    }

    fn follow(&mut self, text: &str) {
        if self.from != text && !self.touched {
            *self = Field::new(text);
        }
    }

    fn note(&mut self) {
        self.touched |= self.edit.text != self.from;
    }

    /// `sent` was saved, and reads `text` on the server. What was typed since
    /// it was sent stays the reader's.
    fn saved(&mut self, sent: &str, text: &str) {
        if self.edit.text == sent {
            *self = Field::new(text);
        }
    }
}

pub fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// The panel's state, where `session` is a chat of the bot it is of.
pub fn of<'a>(app: &'a App, session: &str) -> Option<&'a State> {
    let state = state(app);
    let bot = bot_of(app, session);
    (!bot.is_empty() && bot == state.bot).then_some(state)
}

fn bot_of(app: &App, session: &str) -> String {
    let item = app.store.session(session);
    let bot = item.and_then(|i| app.store.bot_at(&i.cwd));
    bot.map(|b| b.id.clone()).unwrap_or_default()
}

impl State {
    /// The routine whose details stand over the tab.
    pub fn open_routine(&self) -> Option<&Routine> {
        let id = self.open_routine.as_ref()?;
        self.routines.iter().find(|r| r.id == *id)
    }

    /// The doc standing over the tab in `session`.
    pub fn open_doc(&self, session: &str) -> Option<Entry> {
        let (of, key) = self.open_doc.as_ref()?;
        if of != session {
            return None;
        }
        library::entries(&self.library).into_iter().find(|e| e.key == *key)
    }

    /// The routines as listed: active over paused, as they stood when first
    /// drawn, or a switch would move its own row out from under the pointer.
    pub fn ranked(&self) -> Vec<&Routine> {
        let at = |r: &Routine| {
            let rank = self.rank.as_ref();
            rank.and_then(|rank| rank.get(&r.id).copied())
                .unwrap_or(rank.map_or(0, HashMap::len) + r.paused as usize)
        };
        let mut list: Vec<_> = self.routines.iter().collect();
        list.sort_by_key(|r| at(r));
        list
    }

    /// Ranks the cards as they come on screen, forgets the ranking as they
    /// leave, and keeps an open routine's fields current.
    fn settle(&mut self) {
        if self.away {
            self.open_routine = None;
            self.open_doc = None;
        }
        if let Some(open) = self.open_routine().cloned() {
            self.rank = None;
            self.shelf = Shelf::default();
            match self.details.as_mut().filter(|d| d.id == open.id) {
                Some(d) => {
                    d.name.follow(&open.name);
                    d.prompt.follow(&open.prompt);
                }
                None => {
                    self.details = Some(Details {
                        name: Field::new(&open.name),
                        prompt: Field::new(&open.prompt),
                        id: open.id,
                        saving: false,
                    });
                }
            }
            return;
        }
        self.details = None;
        if self.away || self.routines.is_empty() {
            self.rank = None;
        } else if self.rank.is_none() {
            let mut list: Vec<_> = self.routines.iter().collect();
            list.sort_by_key(|r| r.paused);
            self.rank = Some(list.iter().enumerate().map(|(i, r)| (r.id.clone(), i)).collect());
        }
        if self.away || (self.library.docs.is_empty() && self.library.items.is_empty()) {
            self.shelf = Shelf::default();
        }
    }
}

/// Starts the minute's tick.
pub fn start(app: &mut App) {
    app.part_mut::<State>();
    let Some(handle) = app.handle() else { return };
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(EVERY);
            handle.update(|app, _| read_all(app));
        }
    });
}

/// Catches up with the chat on screen. Answers whether anything moved.
pub fn look(app: &mut App) -> bool {
    let session = app.nav.session.clone().filter(|_| app.nav.page != Page::NewTask);
    let session = session.unwrap_or_default();
    // Settings and the new-bot dialog stand over the panel; these take its place.
    let away = session.is_empty() || matches!(app.nav.page, Page::Issues | Page::Pulls);
    let bot = bot_of(app, &session);
    let entered = runs::enter(app, if away || bot.is_empty() { "" } else { &session });
    let busy = app.store.status_of(&session) == SessionStatus::InProgress;
    let state = app.part_mut::<State>();
    if let Some(d) = &mut state.details {
        d.name.note();
        d.prompt.note();
    }
    let turned = state.away != away;
    state.away = away;
    let ended = state.busy && !busy;
    state.busy = busy;
    let moved = state.session != session;
    state.session = session;
    let changed = state.bot != bot;
    if changed {
        state.bot = bot;
        state.library = Library::default();
        state.library_error = None;
        state.routines.clear();
        state.routines_error = None;
        state.settle();
        read_all(app);
    } else if ended {
        // A turn's end is when its docs land.
        read_library(app);
    }
    if turned {
        app.part_mut::<State>().settle();
    }
    if moved || turned {
        app.part_mut::<State>().reading = None;
        read_doc(app);
    }
    let listed = tell_routines(app);
    entered || changed || moved || turned || listed
}

/// Says which routines there are to open, for the chat's rows that name one.
/// Answers whether that moved.
fn tell_routines(app: &mut App) -> bool {
    let ids = || state(app).routines.iter().map(|r| &r.id);
    let moved = !app.routines.iter().eq(ids());
    if moved {
        app.routines = ids().cloned().collect();
    }
    moved
}

pub fn read_all(app: &mut App) {
    read_library(app);
    read_routines(app, |_| {});
}

/// A call about the bot on screen, to the machine it lives on.
fn ask(
    app: &mut App,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Result<Value, Value>, &mut Tx) + Send + 'static,
) {
    let bot = &state(app).bot;
    let bot = app.store.bots.iter().find(|b| b.id == *bot);
    let server = bot.map(|b| server_of_path(&b.path).to_string());
    app.call_to(server.as_deref(), cmd, args, land);
}

pub fn read_library(app: &mut App) {
    let bot = state(app).bot.clone();
    if bot.is_empty() {
        return;
    }
    ask(app, "list_library", json!({ "botId": bot }), move |app, reply, _| {
        let library = reply.ok().and_then(|v| serde_json::from_value(v).ok());
        let state = app.part_mut::<State>();
        // A reply for the bot before must not land in this one's list.
        if let Some(library) = library
            && state.bot == bot
        {
            state.library = library;
            state.settle();
            read_doc(app);
        }
    });
}

/// `then` runs once the list has landed, or failed to.
pub fn read_routines(app: &mut App, then: impl FnOnce(&mut State) + Send + 'static) {
    let bot = state(app).bot.clone();
    if bot.is_empty() {
        return;
    }
    ask(app, "list_routines", json!({ "botId": bot }), move |app, reply, _| {
        let routines = reply.ok().and_then(|v| serde_json::from_value(v).ok());
        let state = app.part_mut::<State>();
        if state.bot != bot {
            return;
        }
        if let Some(routines) = routines {
            state.routines = routines;
        }
        state.settle();
        then(state);
    });
}

fn failed(what: &str, reply: Result<Value, Value>) -> Option<String> {
    reply.err().map(|e| format!("{what}: {}", error_text(&e)))
}

/// Pins or removes, saying why where it fails, then reads the list again.
fn change_library(app: &mut App, cmd: &str, mut args: Value, what: &'static str) {
    let bot = state(app).bot.clone();
    args["botId"] = bot.clone().into();
    ask(app, cmd, args, move |app, reply, _| {
        let state = app.part_mut::<State>();
        if state.bot == bot {
            state.library_error = failed(what, reply);
            read_library(app);
        }
    });
}

pub fn pin(app: &mut App, key: &str, pinned: bool) {
    let what = if pinned { "Couldn't pin it" } else { "Couldn't unpin it" };
    change_library(app, "set_library_pinned", json!({ "key": key, "pinned": pinned }), what);
}

pub fn remove_item(app: &mut App, id: &str) {
    change_library(app, "remove_library_item", json!({ "id": id }), "Couldn't remove it");
}

fn change_routine(
    app: &mut App,
    cmd: &str,
    args: Value,
    what: &'static str,
    then: impl FnOnce(&mut State, bool) + Send + 'static,
) {
    let bot = state(app).bot.clone();
    ask(app, cmd, args, move |app, reply, _| {
        let state = app.part_mut::<State>();
        if state.bot == bot {
            let ok = reply.is_ok();
            state.routines_error = failed(what, reply);
            read_routines(app, move |state| then(state, ok));
        }
    });
}

pub fn pause(app: &mut App, id: &str, paused: bool) {
    let what = if paused {
        "Couldn't pause it"
    } else {
        "Couldn't resume it"
    };
    change_routine(
        app,
        "set_routine_paused",
        json!({ "id": id, "paused": paused }),
        what,
        |_, _| {},
    );
}

pub fn delete(app: &mut App, id: &str) {
    change_routine(
        app,
        "delete_routine",
        json!({ "id": id }),
        "Couldn't delete it",
        |_, _| {},
    );
}

pub fn save(app: &mut App) {
    let Some(d) = app.part_mut::<State>().details.as_mut().filter(|d| !d.saving) else {
        return;
    };
    d.saving = true;
    let id = d.id.clone();
    let (name, prompt) = (d.name.edit.text.to_string(), d.prompt.edit.text.to_string());
    let args = json!({ "id": id, "name": name, "prompt": prompt });
    change_routine(app, "update_routine", args, "Couldn't save it", move |state, ok| {
        saved(state, &id, &name, &prompt, ok);
    });
}

/// A save of `name` and `prompt` was answered, and the list read again.
pub(crate) fn saved(state: &mut State, id: &str, name: &str, prompt: &str, ok: bool) {
    let now = state.open_routine().map(|r| (r.name.clone(), r.prompt.clone()));
    let Some(d) = state.details.as_mut().filter(|d| d.id == id) else {
        return;
    };
    d.saving = false;
    if let Some((new_name, new_prompt)) = now.filter(|_| ok) {
        d.name.saved(name, &new_name);
        d.prompt.saved(prompt, &new_prompt);
    }
}

/// Puts the server's own text back in both fields.
pub fn discard(state: &mut State) {
    let Some(r) = state.open_routine().cloned() else { return };
    if let Some(d) = &mut state.details {
        d.name = Field::new(&r.name);
        d.prompt = Field::new(&r.prompt);
    }
    // Why a save failed goes with what it was of.
    state.routines_error = None;
}

pub fn open_routine(app: &mut App, id: Option<&str>) {
    let state = app.part_mut::<State>();
    // A row in the chat can ask for the one already open, with a draft in it.
    if id.is_some() && state.open_routine().map(|r| r.id.as_str()) == id {
        return;
    }
    state.open_routine = id.map(Into::into);
    state.details = None;
    state.routines_error = None;
    state.settle();
}

pub fn open_doc(app: &mut App, session: &str, key: Option<&str>) {
    let state = app.part_mut::<State>();
    state.open_doc = key.map(|key| (session.into(), key.into()));
    state.reading = None;
    read_doc(app);
}

/// Reads the open doc again, moved or not.
pub fn reload_doc(app: &mut App) {
    if let Some(reading) = &mut app.part_mut::<State>().reading {
        reading.again += 1;
    }
    let again = state(app).reading.clone();
    if let Some(reading) = again {
        ask_doc(app, reading);
    }
}

/// Where `entry` is, on the machine the chat runs on.
pub fn doc_path(store: &Store, session: &str, entry: &Entry) -> String {
    qualify(&entry.target, store.server_of(session))
}

/// Reads the open doc where the Library has seen its file move, which keeps
/// one the bot rewrites current with no watcher of its own.
fn read_doc(app: &mut App) {
    let state = app.part_mut::<State>();
    let session = state.session.clone();
    let Some(entry) = state.open_doc(&session).filter(|_| state.open_routine().is_none()) else {
        state.reading = None;
        return;
    };
    let path = doc_path(&app.store, &session, &entry);
    let state = app.part_mut::<State>();
    let next = Reading {
        store: library_key(&session),
        path,
        at: entry.at,
        again: state.reading.as_ref().map_or(0, |r| r.again),
    };
    if state.reading.as_ref() == Some(&next) {
        return;
    }
    if state.reading.is_none() {
        state.doc_error = None;
    }
    state.reading = Some(next.clone());
    ask_doc(app, next);
}

fn ask_doc(app: &mut App, reading: Reading) {
    app.call("read_doc", json!({ "path": reading.path }), move |app, reply, _| {
        let state = app.part_mut::<State>();
        if state.reading.as_ref() != Some(&reading) {
            return;
        }
        match reply {
            Ok(text) => {
                state.doc_error = None;
                ui_docs::sync_doc(app, &reading.store, &reading.path, text.as_str().unwrap_or_default());
            }
            Err(e) => state.doc_error = Some(error_text(&e)),
        }
    });
}
