use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dray_core::store::SessionStatus;
use rune::{App as Host, AppHandle, El, KeyEvent, Tx};
use serde_json::{Value, json};
use ui_kit::{At, Layer};
use ui_store::{Link, Load, PAGE_TURNS, Read, Store, time};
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
    /// On the new-task page: the bot whose first message it writes.
    pub new_bot: Option<String>,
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

/// Everything the app holds. One value, changed only in handlers and drawn by the parts.
pub struct App {
    pub store: Store,
    pub nav: Nav,
    pub prefs: Prefs,
    pub menu: Option<OpenMenu>,
    /// Sessions wearing a jump digit while the chord is held, in digit order.
    pub jumps: Vec<String>,
    /// Search has the icon rail open at full width, for as long as it is up.
    pub unfolded: bool,
    pub window: Cell<WindowFacts>,
    /// Now, in milliseconds. Fixed in a snapshot, so times read the same every run.
    pub now: i64,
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
            jumps: Vec::new(),
            unfolded: false,
            window: Cell::default(),
            now: crate::fixture::NOW,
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
                // A page over a new task has no task under it to come back to,
                // but one over a bot's first chat goes back to that bot.
                if page == Page::NewTask {
                    self.nav.session = None;
                    self.nav.new_bot = None;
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
            Action::OpenBot(id) => {
                let bot = self.store.bots.iter().find(|b| b.id == id);
                match bot.map(|b| self.store.bot_session(b).map(|s| s.session_id.clone())) {
                    Some(Some(chat)) => self.open(&chat),
                    Some(None) => {
                        self.nav.page = Page::NewTask;
                        self.nav.session = None;
                        self.nav.new_bot = Some(id);
                    }
                    None => log::debug!("no bot {id}"),
                }
            }
            Action::Insert(_)
            | Action::Notice(_)
            | Action::EditBot(_)
            | Action::DeleteBot(_)
            | Action::Follow(_)
            | Action::Tick
            | Action::Merged => log::debug!("nobody took {action:?}"),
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

    /// Runs `f` once `delay` has passed. Never in a snapshot, which has no clock.
    pub fn after(&self, delay: Duration, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
        let Some(handle) = self.handle() else { return };
        let timer = rune::task::spawn_after("after", delay, move || handle.update(f));
        if let Err(e) = timer {
            log::warn!("could not set a timer: {e}");
        }
    }

    /// Where `session` sits among the jump digits on screen, as its keycap reads.
    pub fn jump_digit(&self, session: &str) -> Option<String> {
        let at = self.jumps.iter().position(|id| id == session)?;
        (at < 10).then(|| ((at + 1) % 10).to_string())
    }

    /// Selects a session, reads its transcript if it is not held, and clears its unread mark.
    pub fn open(&mut self, id: &str) {
        self.nav.page = Page::Task;
        self.nav.new_bot = None;
        if self.nav.session.as_deref() != Some(id) {
            self.nav.view = View::Chat;
            self.nav.session = Some(id.into());
        }
        self.prefetch(id);
        if self.store.seen(id) {
            self.send("mark_session_read", json!({ "sessionId": id, "read": true }));
        }
    }

    /// Reads `id`'s transcript ahead of its being opened, unless it is held.
    pub fn prefetch(&mut self, id: &str) {
        let held = self.store.chats.get(id);
        // One that failed is tried again, or its error would stay for good.
        if held.is_none_or(|chat| matches!(chat.load, Load::Failed(_))) {
            let chat = self.store.open(id);
            chat.load = Load::Loading;
            chat.version += 1;
            self.read(Read::Transcript(id.into()));
        }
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
        self.call(cmd, args, move |app, reply, tx| {
            let landed = read.clone();
            app.land(read, reply);
            app.parts.iter().for_each(|p| p.landed(&landed, app, tx));
        });
    }

    fn land(&mut self, read: Read, reply: Reply) {
        let reply = match (read, reply) {
            (Read::Transcript(id), reply) => {
                return self.store.land_transcript(&id, reply.map_err(|e| error_text(&e)));
            }
            (read, Err(e)) => return log::warn!("{read:?}: {}", error_text(&e)),
            (read, Ok(reply)) => (read, reply),
        };
        match reply {
            (Read::Sessions, list) => self.store.land_sessions(list),
            (Read::Settled, list) => self.store.land_settled(list),
            (Read::Projects, list) => self.store.land_projects(list),
            (Read::Bots, list) => self.store.land_bots(list),
            (_, previews) => return self.store.land_previews(previews),
        }
        self.read(Read::Previews);
    }

    pub(crate) fn released(&mut self, tx: &mut Tx) {
        self.parts.iter().for_each(|p| p.released(self, tx));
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
                parts.iter().for_each(|p| p.event(&name, &payload, self, tx));
                self.see_open(tx);
            }
        }
    }

    /// A turn that ends in the chat being read is read already.
    fn see_open(&mut self, _tx: &mut Tx) {
        if self.nav.page != Page::Task {
            return;
        }
        let Some(id) = self.nav.session.clone() else { return };
        if self.store.seen(&id) {
            self.send("mark_session_read", json!({ "sessionId": id, "read": true }));
        }
    }

    pub(crate) fn focus(&mut self, on: bool, tx: &mut Tx) {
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
        let width = self.prefs.f32("ade.sidebarWidth").unwrap_or(shell::SIDEBAR_DEFAULT);
        let halfway = (shell::SIDEBAR_RAIL + shell::SIDEBAR_MIN) / 2.0;
        (!shut).then_some(match width < halfway && !self.unfolded {
            true => shell::SIDEBAR_RAIL,
            false => width.max(shell::SIDEBAR_MIN),
        })
    }

    /// The sidebar is up as the strip of icons.
    pub fn rail(&self) -> bool {
        self.sidebar_width() == Some(shell::SIDEBAR_RAIL)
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
    fn a_bot_with_no_chat_leaves_no_task_open_under_it() {
        let mut app = App::bare();
        let mut tx = Tx::default();
        open(&mut app, json!([]));
        app.open("s");
        let bot = json!({ "id": "b", "name": "Bot", "path": "/bots/b", "created": AT });
        app.store.land_bots(json!([bot]));
        app.act(Action::OpenBot("b".into()), &mut tx);
        assert_eq!((app.nav.page, app.nav.session.as_deref()), (Page::NewTask, None));
        app.act(Action::Go(Page::Issues), &mut tx);
        assert_eq!(app.nav.new_bot.as_deref(), Some("b"), "Issues is a page over it");
        app.act(Action::Go(Page::NewTask), &mut tx);
        assert_eq!(app.nav.new_bot, None);
    }

    #[test]
    fn a_chat_that_failed_to_load_is_read_again() {
        let mut app = App::bare();
        app.store.land_transcript("s", Err("the link dropped".into()));
        let mut snapshot = session_json("s", "One", AT, json!({}));
        snapshot["events"] = json!([]);
        app.answers(&[("get_session_by_id", snapshot)]);
        app.prefetch("s");
        assert_eq!(app.store.chats["s"].load, Load::Ready);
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
