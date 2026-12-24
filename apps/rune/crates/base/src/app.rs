use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dray_core::store::SessionStatus;
use rune::{App as Host, AppHandle, El, KeyEvent, Tx};
use serde_json::{Value, json};
use ui_kit::{At, Layer};
use ui_store::path::LOCAL;
use ui_store::{Effect, Link, Load, PAGE_TURNS, Read, Store, project, space, time};
use ui_theme::{Palette, Theme, shell};
use ui_turns::Transcript;
use ui_wire::{Reply, Signal, Wire, error_text};

use crate::{Action, Page, PanelTab, Part, Place, Prefs, Shortcut, View, pressed};

/// Where the reader is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nav {
    pub page: Page,
    /// The task on screen, or the last one that was.
    pub session: Option<String>,
    pub view: View,
    pub panel: Option<PanelTab>,
}

/// The one menu or popover that is open, whoever drew it. Opening another shuts it.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenMenu {
    /// Names the menu and what it is about: `row/<session id>`.
    pub id: String,
    pub at: At,
    /// The open submenu's label.
    pub sub: Option<String>,
}

/// What the window says of itself, read once a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowFacts {
    pub size: (f32, f32),
    pub maximized: bool,
    pub full_screen: bool,
    pub system_dark: bool,
}

type View_ = fn(&App) -> El;

/// Hears whether an action landed, once, whichever of its replies says so.
type Landed = Arc<Mutex<Option<Box<dyn FnOnce(&mut App, bool, &mut Tx) + Send>>>>;

/// Everything the app holds. One value, changed only in handlers and drawn by the parts.
pub struct App {
    pub store: Store,
    pub nav: Nav,
    pub prefs: Prefs,
    pub menu: Option<OpenMenu>,
    pub window: Cell<WindowFacts>,
    /// The window has the reader's attention, without which nothing in it is read.
    pub focused: bool,
    /// Now, in milliseconds. Fixed in a snapshot, so times read the same every run.
    pub now: i64,
    /// Moves each time the reader picks a session or leaves one, the same one again too.
    moves: u64,
    parts: &'static [&'static dyn Part],
    held: HashMap<TypeId, Box<dyn Any>>,
    wire: Wire,
    handle: Option<AppHandle<App>>,
    looks: [Theme; 2],
    layer: RefCell<Layer>,
    transcripts: RefCell<HashMap<String, Built>>,
    /// A snapshot's own view, in place of the whole window.
    pub(crate) stage: Option<((f32, f32), View_)>,
}

/// A transcript as last worked out, and what it was worked out from.
struct Built {
    version: u64,
    live: bool,
    tasks: HashSet<String>,
    asks: Vec<String>,
    transcript: Rc<Transcript>,
}

impl App {
    /// With no server, no parts and nothing saved: what tests and snapshots start from.
    pub fn bare() -> App {
        App {
            store: Store::default(),
            nav: Nav::default(),
            prefs: Prefs::default(),
            menu: None,
            window: Cell::default(),
            focused: true,
            now: crate::fixture::NOW,
            moves: 0,
            parts: &[],
            held: HashMap::new(),
            wire: Wire::fixture(HashMap::new()),
            handle: None,
            looks: looks(Palette::Default),
            layer: RefCell::default(),
            transcripts: RefCell::default(),
            stage: None,
        }
    }

    /// With a set of parts and a wire that answers from fixtures.
    pub fn with_parts(parts: &'static [&'static dyn Part]) -> App {
        let mut app = App { parts, ..App::bare() };
        app.init_parts();
        app
    }

    /// The app itself, attached to the server in `DRAY_HOME`.
    pub(crate) fn live(parts: &'static [&'static dyn Part], prefs: Prefs, host: &Host<App>) -> App {
        let mut app = App {
            parts,
            prefs,
            handle: Some(host.handle()),
            now: time::now_millis(),
            ..App::bare()
        };
        app.set_palette(
            app.prefs
                .str("ade.theme")
                .and_then(Palette::from_id)
                .unwrap_or(Palette::Default),
        );
        app.store.project_order = app.prefs.list(project::ORDER_KEY);
        let handle = host.handle();
        app.wire = Wire::attach(move |signal| handle.update(move |app, tx| app.signal(signal, tx)));
        app.init_parts();
        app
    }

    fn init_parts(&mut self) {
        for part in self.parts {
            part.init(self);
        }
    }

    pub(crate) fn fixture_wire(&mut self, wire: Wire) {
        self.wire = wire;
    }

    /// The part's own state, made with `Default` the first time.
    pub fn part_mut<T: Default + 'static>(&mut self) -> &mut T {
        let held = self
            .held
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()));
        held.downcast_mut().expect("filed under its own type")
    }

    /// The part's own state for drawing: `None` until something has set it.
    pub fn part<T: 'static>(&self) -> Option<&T> {
        self.held.get(&TypeId::of::<T>())?.downcast_ref()
    }

    /// The theme to draw with.
    pub fn look(&self) -> &Theme {
        &self.looks[self.dark() as usize]
    }

    /// A session's turns, runs and results, worked out once for everything that
    /// draws them. `None` where its chat was never opened; one still loading has
    /// no turns yet.
    pub fn transcript(&self, id: &str) -> Option<Rc<Transcript>> {
        let chat = self.store.chats.get(id)?;
        let live = self.store.status_of(id) == SessionStatus::InProgress;
        let tasks = self.store.tasks.get(id).into_iter().flatten();
        let tasks: HashSet<_> = tasks.map(|t| t.task_id.clone()).collect();
        // A reconnect swaps the open cards without touching the chat's version.
        let asks: Vec<_> = self.store.asks_of(id).map(|a| a.id.clone()).collect();
        let mut built = self.transcripts.borrow_mut();
        if let Some(b) = built.get(id)
            && (b.version, b.live, &b.tasks, &b.asks) == (chat.version, live, &tasks, &asks)
        {
            return Some(b.transcript.clone());
        }
        built.retain(|id, _| self.store.chats.contains_key(id));
        // Permission and question cards are never logged, so the store keeps them
        // apart. `build` puts them among the logged ones by `seq`.
        let open = self.store.asks_of(id).cloned().map(Arc::new);
        let log: Vec<_> = chat.events.iter().cloned().chain(open).collect();
        let transcript = Rc::new(Transcript::build(&log, live, &tasks));
        let kept = Built {
            version: chat.version,
            live,
            tasks,
            asks,
            transcript: transcript.clone(),
        };
        built.insert(id.into(), kept);
        Some(transcript)
    }

    /// The first part that answers `place`.
    pub fn draw(&self, place: Place) -> Option<El> {
        self.parts.iter().find_map(|p| p.draw(place, self))
    }

    /// What every part has to put there.
    pub fn draw_all(&self, place: Place) -> Vec<El> {
        self.parts.iter().filter_map(|p| p.draw(place, self)).collect()
    }

    /// Floats something over the window: a menu, a dialog. Called while drawing.
    pub fn float(&self, build: impl FnOnce(&mut Layer)) {
        build(&mut self.layer.borrow_mut());
    }

    pub(crate) fn take_layer(&self) -> Layer {
        self.layer.take()
    }

    /// Whether menu `id` is the one that is open.
    pub fn menu(&self, id: &str) -> Option<&OpenMenu> {
        self.menu.as_ref().filter(|m| m.id == id)
    }

    pub fn open_menu(&mut self, id: impl Into<String>, at: At) {
        self.menu = Some(OpenMenu {
            id: id.into(),
            at,
            sub: None,
        });
    }

    /// Asks the rest of the app for something.
    pub fn act(&mut self, action: Action, tx: &mut Tx) {
        let parts = self.parts;
        if parts.iter().any(|p| p.act(&action, self, tx)) {
            return;
        }
        match action {
            Action::Open(id) => self.open(&id),
            Action::Go(page) => {
                self.nav.page = page;
                if page == Page::NewTask {
                    let picked = self.store.new_task();
                    self.run(picked, tx);
                }
            }
            Action::Show(view) => self.nav.view = view,
            Action::Panel(tab) => self.nav.panel = tab,
            Action::OpenUrl(url) => {
                if let Err(e) = tx.open_url(&url) {
                    log::warn!("could not open a link: {e:?}");
                }
            }
            Action::OpenSettings(_) => self.nav.page = Page::Settings,
            Action::OpenFile { .. } => self.nav.view = View::Files,
            Action::Insert(_) | Action::Notice(_) | Action::Merged => log::debug!("nobody took {action:?}"),
        }
    }

    /// Sends `cmd` with camelCase `args`, as React's `invoke` does. `land` runs
    /// on the UI thread with the reply; a snapshot's runs before this returns.
    pub fn call(&mut self, cmd: &str, args: Value, land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static) {
        match self.handle.clone() {
            Some(handle) => {
                self.wire.call(cmd, args, move |reply| {
                    handle.update(move |app, tx| land(app, reply, tx))
                });
            }
            None => {
                let (send, reply) = std::sync::mpsc::channel();
                self.wire.call(cmd, args, move |reply| drop(send.send(reply)));
                if let Ok(reply) = reply.try_recv() {
                    land(self, reply, &mut Tx::default());
                }
            }
        }
    }

    /// [`App::call`] for a write whose reply says nothing: a failure is a notice.
    pub fn send(&mut self, cmd: &'static str, args: Value) {
        self.call(cmd, args, move |app, reply, tx| {
            if let Err(e) = reply {
                log::warn!("{cmd}: {}", error_text(&e));
                app.act(Action::Notice(error_text(&e)), tx);
            }
        });
    }

    /// Runs `f` on the UI thread from any other, with the app to change.
    /// `None` in a snapshot.
    pub fn handle(&self) -> Option<AppHandle<App>> {
        self.handle.clone()
    }

    /// Selects a session, reads its transcript if it is not held, and clears its unread mark.
    pub fn open(&mut self, id: &str) {
        self.nav.page = Page::Task;
        self.moves += 1;
        if self.nav.session.as_deref() != Some(id) {
            self.nav.view = View::Chat;
            self.nav.session = Some(id.into());
        }
        if !self.store.chats.contains_key(id) {
            self.store.open(id);
            self.read(Read::Transcript(id.into()));
        }
        self.store.opened(id);
        self.see(id, false);
    }

    /// Carries out what a store action asks for, and everything that follows from it.
    pub fn run(&mut self, effects: Vec<Effect>, tx: &mut Tx) {
        self.carry(effects, self.place(), &Landed::default(), tx);
    }

    /// [`App::run`], telling `then` whether the action landed: a settle that
    /// failed moved nothing, so there is nothing to celebrate or follow.
    pub fn run_then(
        &mut self,
        effects: Vec<Effect>,
        then: impl FnOnce(&mut App, bool, &mut Tx) + Send + 'static,
        tx: &mut Tx,
    ) {
        let landed = Landed::default();
        *landed.lock().expect("never poisoned") = Some(Box::new(then));
        self.carry(effects, self.place(), &landed, tx);
    }

    /// Where the reader is, as far as an error of theirs goes: which pick this
    /// is, and whether they are on the new task instead.
    fn place(&self) -> (u64, bool) {
        (self.moves, self.nav.page == Page::NewTask)
    }

    /// Whether they are where they were `from`. Settings and the other pages
    /// lie over a session, so opening one is not leaving it.
    fn stayed(&self, from: (u64, bool)) -> bool {
        let (moves, new_task) = self.place();
        moves == from.0 && (from.1 || !new_task)
    }

    fn carry(&mut self, effects: Vec<Effect>, mut from: (u64, bool), landed: &Landed, tx: &mut Tx) {
        for effect in effects {
            match effect {
                Effect::Ask(ask) => {
                    let landed = landed.clone();
                    // One server until `machines` is in, so `ask.server` waits for it.
                    self.call(ask.cmd, ask.args.clone(), move |app, reply, tx| {
                        let next = ask.answer(&mut app.store, reply.map_err(|e| error_text(&e)));
                        app.carry(next, from, &landed, tx);
                    });
                }
                Effect::Read(read) => self.read(read),
                Effect::Later(wait, then) => {
                    // A snapshot has no later.
                    let Some(handle) = self.handle.clone() else { continue };
                    let landed = landed.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(wait);
                        handle.update(move |app, tx| {
                            let next = then(&mut app.store);
                            app.carry(next, from, &landed, tx);
                        });
                    });
                }
                Effect::Open(id) => self.act(Action::Open(id), tx),
                Effect::Leave(id) => self.leave(&id, tx),
                Effect::Anew => from = self.place(),
                Effect::Fail(why) => self.act(Action::Notice(why), tx),
                Effect::FailHere(why) if self.stayed(from) => self.act(Action::Notice(why), tx),
                Effect::FailHere(why) => log::warn!("{why}"),
                Effect::CleanupFailed { session, title, reason } => {
                    log::warn!("could not remove the worktree of {title}: {reason}");
                    // It names the session, and can land in a space since switched to.
                    if self.may_announce(&session) {
                        self.act(Action::Notice(format!("Worktree cleanup failed: {reason}")), tx);
                    }
                }
                Effect::Keep(key, value) => self.prefs.set(key, value),
                Effect::Done(went) => {
                    let then = landed.lock().expect("never poisoned").take();
                    if let Some(then) = then {
                        then(self, went, tx);
                    }
                }
            }
        }
    }

    /// Goes back to the new task, if `id` is what is on screen.
    fn leave(&mut self, id: &str, tx: &mut Tx) {
        if self.nav.session.as_deref() == Some(id) {
            self.moves += 1;
            self.nav.session = None;
            let picked = self.store.new_task();
            self.run(picked, tx);
            if self.nav.page == Page::Task {
                self.nav.page = Page::NewTask;
            }
        }
    }

    /// The space that is up, or `None` for every project.
    pub fn space(&self) -> Option<&str> {
        let declared = self.prefs.list(space::SPACE_LIST_KEY);
        space::active(&self.store.projects, self.prefs.str(space::SPACE_KEY), &declared)
    }

    /// Whether anything may be said out loud about a session in the space that is up.
    pub fn may_announce(&self, id: &str) -> bool {
        self.store.may_announce(id, None, self.space())
    }

    /// The reader is looking at `id`, which reads a finished turn. One `ending`
    /// as they look is read over a mark they set by hand.
    fn see(&mut self, id: &str, ending: bool) {
        let read = if ending {
            self.store.finished_in_view(id)
        } else {
            self.store.mark_read(id)
        };
        // One write, which answers with nothing to do.
        self.run(read, &mut Tx::default());
    }

    /// Reads a page further back in `id`, unless one is on its way or there is none.
    pub fn read_older(&mut self, id: &str) {
        let Some(chat) = self.store.chats.get_mut(id) else {
            return;
        };
        let Some(before) = chat
            .older_before
            .filter(|_| !chat.loading_older && chat.load == Load::Ready)
        else {
            return;
        };
        chat.loading_older = true;
        let id = id.to_string();
        let args = json!({ "sessionId": id, "before": before, "turns": PAGE_TURNS });
        self.call("get_session_page", args, move |app, reply, _| {
            app.store.land_older(&id, reply.map_err(|e| error_text(&e)));
        });
    }

    /// Makes one of the store's reads and folds the reply back in.
    pub fn read(&mut self, read: Read) {
        let (cmd, args) = match &read {
            Read::Sessions => ("list_session_index_items", json!({ "archived": false })),
            Read::Settled => ("list_session_index_items", json!({ "archived": true })),
            Read::Projects => ("list_projects", json!({})),
            Read::Bots => ("list_bots", json!({})),
            Read::Previews => {
                let store = &self.store;
                let chats: Vec<_> = store
                    .bots
                    .iter()
                    .filter_map(|b| store.bot_session(b))
                    .map(|s| s.session_id.clone())
                    .collect();
                if chats.is_empty() {
                    return;
                }
                ("bot_previews", json!({ "sessionIds": chats }))
            }
            Read::Transcript(id) => {
                let bot = self
                    .store
                    .session(id)
                    .is_some_and(|i| self.store.bot_at(&i.cwd).is_some());
                (
                    "get_session_by_id",
                    json!({ "sessionId": id, "turns": ui_store::FIRST_TURNS, "bot": bot }),
                )
            }
        };
        let asked = self.store.asked();
        self.call(cmd, args, move |app, reply, tx| app.land(read, reply, asked, tx));
    }

    fn land(&mut self, read: Read, reply: Reply, asked: u64, tx: &mut Tx) {
        let reply = match (read, reply.map_err(|e| error_text(&e))) {
            (Read::Transcript(id), reply) => return self.store.land_transcript_at(&id, reply, asked),
            (read, Err(e)) => {
                log::warn!("{read:?}: {e}");
                match read {
                    Read::Bots => self.store.bots_refused(LOCAL, &e),
                    // The app has nothing to show without them, so it says why.
                    // Projects held from the last read stand in for a failed one.
                    Read::Sessions | Read::Settled => self.act(Action::Notice(e), tx),
                    Read::Projects if self.store.projects.is_empty() => self.act(Action::Notice(e), tx),
                    _ => {}
                }
                return;
            }
            (read, Ok(reply)) => (read, reply),
        };
        match reply {
            (Read::Sessions, list) => self.store.land_rows(LOCAL, false, list, asked),
            (Read::Settled, list) => self.store.land_rows(LOCAL, true, list, asked),
            (Read::Projects, list) => {
                let picked = self.store.land_projects(list);
                self.run(picked, tx);
            }
            (Read::Bots, list) => self.store.land_bots(list),
            (_, previews) => return self.store.land_previews(previews),
        }
        self.read(Read::Previews);
    }

    pub(crate) fn signal(&mut self, signal: Signal, tx: &mut Tx) {
        let parts = self.parts;
        match signal {
            Signal::Up => {
                self.store.connected();
                parts.iter().for_each(|p| p.connected(self));
            }
            Signal::Down(reason) => self.store.dropped(reason),
            Signal::Event { name, payload } => {
                for read in self.store.event(&name, &payload) {
                    self.read(read);
                }
                let asked = self.store.outbox();
                self.run(asked, tx);
                parts.iter().for_each(|p| p.event(&name, &payload, self, tx));
                // A turn that ends in the chat being read is read already. That
                // event alone: an unread mark set from a phone stays.
                let id = payload["sessionId"].as_str();
                let ended = name == "session_status" && payload["status"] == "completed";
                if let Some(id) = id.filter(|id| ended && self.on_screen() == Some(id)) {
                    self.see(id, true);
                }
            }
        }
    }

    /// The session the reader has in front of them, if they are looking. One
    /// under Settings or another page is still open, as React has it.
    fn on_screen(&self) -> Option<&str> {
        let id = self.nav.session.as_deref();
        id.filter(|_| self.focused && self.nav.page != Page::NewTask)
    }

    /// The window came to the front or left it. Coming back reads what
    /// finished on screen meanwhile.
    pub(crate) fn focus(&mut self, on: bool, tx: &mut Tx) {
        self.focused = on;
        if let Some(id) = self.on_screen().map(str::to_string) {
            self.see(&id, false);
        }
        let parts = self.parts;
        parts.iter().for_each(|p| p.focus(on, self, tx));
    }

    /// Tells every part that pull requests were read again.
    pub fn pulls_read(&mut self, tx: &mut Tx) {
        let parts = self.parts;
        parts.iter().for_each(|p| p.pulls_read(self, tx));
    }

    pub(crate) fn key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let parts = self.parts;
        if parts.iter().any(|p| p.key(key, self, tx)) {
            return true;
        }
        let is = |s| pressed(self, s, key, tx);
        if is(Shortcut::ThemeNext) {
            let at = Palette::ALL
                .iter()
                .position(|p| *p == self.looks[0].palette)
                .unwrap_or(0);
            let next = Palette::ALL[(at + 1) % Palette::ALL.len()];
            self.prefs.set("ade.theme", next.id());
            self.set_palette(next);
        } else if is(Shortcut::ModeToggle) {
            if self.looks[0].palette.has_light() {
                self.prefs.set("ade.mode", if self.dark() { "light" } else { "dark" });
            }
        } else {
            return false;
        }
        true
    }

    pub fn connected(&self) -> bool {
        self.store.link == Link::Up
    }

    /// The sidebar's width, or `None` while it is shut.
    pub fn sidebar_width(&self) -> Option<f32> {
        let shut = self.prefs.bool("ade.sidebarCollapsed").unwrap_or(false);
        let width = || self.prefs.f32("ade.sidebarWidth").unwrap_or(shell::SIDEBAR_DEFAULT);
        (!shut).then(|| width().max(shell::SIDEBAR_MIN))
    }

    /// Dark unless the reader chose light, or chose the system's and it is light.
    /// A palette with no light half draws dark and leaves the choice alone.
    fn dark(&self) -> bool {
        !self.looks[0].palette.has_light()
            || match self.prefs.str("ade.mode") {
                Some("light") => false,
                Some("system") => self.window.get().system_dark,
                _ => true,
            }
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.looks = looks(palette);
    }
}

/// The palette in light and in dark. Glass is the Mac window's alone, and not wired yet.
fn looks(palette: Palette) -> [Theme; 2] {
    [Theme::new(palette, false, false), Theme::new(palette, true, false)]
}

#[cfg(test)]
mod effects;

#[cfg(test)]
mod tests {
    use ui_store::fixture::{event_json, session_json};

    use super::*;

    const AT: &str = "2026-01-01T00:00:00Z";

    fn card(id: &str, seq: u64) -> Value {
        event_json(
            "s",
            id,
            seq,
            json!({ "type": "permission_requested", "requestId": id, "toolUseId": "t", "toolName": "Bash", "input": {}, "options": [] }),
        )
    }

    fn secret(id: &str, seq: u64) -> Value {
        event_json(
            "s",
            id,
            seq,
            json!({ "type": "secret_requested", "requestId": id, "name": "TOKEN", "reason": "to push" }),
        )
    }

    /// `s` open on `events`, with its turn running.
    fn open(app: &mut App, events: Value) {
        let mut snapshot = session_json("s", "One", AT, json!({ "status": "in_progress" }));
        app.store.land_sessions(json!([snapshot.clone()]));
        snapshot["events"] = events;
        app.store.land_transcript("s", Ok(snapshot));
    }

    fn asks(app: &App) -> Vec<String> {
        let transcript = app.transcript("s").expect("an open chat");
        transcript.asks.iter().map(|a| a.id.clone()).collect()
    }

    #[test]
    fn open_cards_of_every_kind_are_one_list_in_order() {
        let mut app = App::bare();
        open(&mut app, json!([secret("logged", 2)]));
        for event in [card("before", 1), card("after", 3)] {
            app.store.event("agent_event", &event);
        }
        assert_eq!(asks(&app), ["before", "logged", "after"]);
        let decided = json!({ "type": "permission_decided", "requestId": "before", "toolUseId": "t", "behavior": "allow", "label": "Allow" });
        app.store.event("agent_event", &event_json("s", "d", 4, decided));
        assert_eq!(asks(&app), ["logged", "after"]);
    }

    #[test]
    fn a_reconnect_that_swaps_the_cards_draws_the_new_ones() {
        let mut app = App::bare();
        open(&mut app, json!([]));
        app.store.event("agent_event", &card("old", 1));
        assert_eq!(asks(&app), ["old"]);
        app.store.event(
            "live_state",
            &json!({ "asks": [card("new", 2)], "tasks": [], "queued": [] }),
        );
        assert_eq!(asks(&app), ["new"]);
    }

    #[test]
    fn a_chat_let_go_and_opened_again_is_worked_out_afresh() {
        let mut app = App::bare();
        open(&mut app, json!([secret("a", 1)]));
        assert_eq!(asks(&app), ["a"]);
        app.store.chats.clear();
        open(&mut app, json!([secret("b", 1)]));
        assert_eq!(asks(&app), ["b"]);
    }
}
