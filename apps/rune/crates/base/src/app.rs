use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use dray_core::store::{SessionIndexItem, SessionStatus};
use rune::{AppHandle, El, KeyEvent, Tx};
use serde_json::{Value, json};
use ui_kit::{At, Layer};
use ui_store::{Link, Load, PAGE_TURNS, Read, Store, time};
use ui_theme::{Palette, Theme, shell};
use ui_turns::Transcript;
use ui_wire::{Reply, Signal, Wire, error_text};

use crate::digits::Jump;
use crate::keys::Bound;
use crate::{Action, Hold, Page, PanelTab, Part, Place, Prefs, Press, Shortcut, View, pressed};

/// Where the reader is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nav {
    pub page: Page,
    /// The selected task. It stays selected under every page but the new-task
    /// one, which is selecting none.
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

/// Everything the app holds. One value, changed only in handlers and drawn by the parts.
pub struct App {
    pub store: Store,
    pub nav: Nav,
    pub prefs: Prefs,
    pub menu: Option<OpenMenu>,
    pub window: Cell<WindowFacts>,
    /// Whether this is the window in front.
    pub focused: bool,
    /// Now, in milliseconds. Fixed in a snapshot, so times read the same every run.
    pub now: i64,
    parts: &'static [&'static dyn Part],
    held: HashMap<TypeId, Box<dyn Any>>,
    wire: Wire,
    handle: Option<AppHandle<App>>,
    looks: [Theme; 2],
    layer: RefCell<Layer>,
    pub(crate) bound: Bound,
    pub(crate) jump: Jump,
    /// The page Settings covers, which closing them goes back to.
    under_settings: Page,
    /// The selection the parts were last told of.
    told: Option<String>,
    /// Counts the reader's moves from one task to another, notices included, so
    /// one still being looked up gives way to whatever came after it.
    moves: u64,
    /// Counts reloads, so an answer to a call made before one is dropped.
    life: u64,
    /// Drawing failed, and only the crash screen is up.
    pub(crate) crashed: bool,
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
            now: crate::fixture::NOW,
            parts: &[],
            held: HashMap::new(),
            wire: Wire::fixture(HashMap::new()),
            handle: None,
            looks: looks(Palette::Default),
            layer: RefCell::default(),
            focused: false,
            bound: Bound::default(),
            jump: Jump::default(),
            under_settings: Page::default(),
            told: None,
            moves: 0,
            life: 0,
            crashed: false,
            transcripts: RefCell::default(),
            stage: None,
        }
    }

    /// With a set of parts and a wire that answers from fixtures.
    pub fn with_parts(parts: &'static [&'static dyn Part]) -> App {
        let mut app = App::saved(parts, Prefs::default());
        app.init_parts();
        app
    }

    /// As the reader left it: `parts` over their preferences, not started yet.
    pub(crate) fn saved(parts: &'static [&'static dyn Part], mut prefs: Prefs) -> App {
        let palette = prefs.str("ade.theme").and_then(Palette::from_id);
        App {
            bound: Bound::load(&mut prefs),
            looks: looks(palette.unwrap_or(Palette::Default)),
            parts,
            prefs,
            ..App::bare()
        }
    }

    /// The app itself, attached to the server in `DRAY_HOME`.
    pub(crate) fn live(parts: &'static [&'static dyn Part], prefs: Prefs, handle: AppHandle<App>, life: u64) -> App {
        let mut app = App {
            life,
            handle: Some(handle.clone()),
            now: time::now_millis(),
            ..App::saved(parts, prefs)
        };
        app.wire = Wire::attach(move |signal| handle.update(move |app, tx| app.of(life, |app| app.signal(signal, tx))));
        app.init_parts();
        app
    }

    /// Starts over, as reloading the page does in React: a new connection, and
    /// nothing kept but the preferences and what the window says of itself.
    pub(crate) fn reload(&mut self) {
        let (parts, focused, window) = (self.parts, self.focused, self.window.get());
        let prefs = std::mem::take(&mut self.prefs);
        *self = match self.handle.clone() {
            Some(handle) => App::live(parts, prefs, handle, self.life + 1),
            None => {
                let mut app = App {
                    life: self.life + 1,
                    ..App::saved(parts, prefs)
                };
                app.init_parts();
                app
            }
        };
        self.focused = focused;
        self.window.set(window);
    }

    /// Runs `f` unless the app has been reloaded since `life`.
    fn of(&mut self, life: u64, f: impl FnOnce(&mut App)) {
        if self.life == life {
            f(self);
        }
    }

    pub(crate) fn parts(&self) -> &'static [&'static dyn Part] {
        self.parts
    }

    pub(crate) fn init_parts(&mut self) {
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
            Action::Go(page) => self.nav.page = page,
            Action::Show(view) => self.nav.view = view,
            Action::Panel(tab) => self.nav.panel = tab,
            Action::OpenUrl(url) => {
                if let Err(e) = tx.open_url(&url) {
                    log::warn!("could not open a link: {e:?}");
                }
            }
            Action::OpenSettings(_) => {
                self.note_under_settings();
                self.nav.page = Page::Settings;
            }
            Action::OpenNotice(id) => self.open_notice(&id, tx),
            Action::OpenFile { .. } => self.nav.view = View::Files,
            Action::Insert(_) | Action::Notice(_) => log::debug!("nobody took {action:?}"),
        }
    }

    /// Sends `cmd` with camelCase `args`, as React's `invoke` does. `land` runs
    /// on the UI thread with the reply; a snapshot's runs before this returns.
    pub fn call(&mut self, cmd: &str, args: Value, land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static) {
        match self.handle.clone() {
            Some(handle) => {
                let life = self.life;
                self.wire.call(cmd, args, move |reply| {
                    handle.update(move |app, tx| app.of(life, |app| land(app, reply, tx)))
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
        self.moves += 1;
        self.nav.page = Page::Task;
        if self.nav.session.as_deref() != Some(id) {
            self.nav.view = View::Chat;
            self.nav.session = Some(id.into());
        }
        if !self.store.chats.contains_key(id) {
            self.store.open(id);
            self.read(Read::Transcript(id.into()));
        }
        if self.store.seen(id) {
            self.send("mark_session_read", json!({ "sessionId": id, "read": true }));
        }
    }

    /// The selected task, or `None` on the new-task page.
    pub fn selected(&self) -> Option<&str> {
        self.nav.session.as_deref().filter(|_| self.nav.page != Page::NewTask)
    }

    /// Notes the page on screen as the one Settings would close to.
    fn note_under_settings(&mut self) {
        if self.nav.page != Page::Settings {
            self.under_settings = self.nav.page;
        }
    }

    /// Closes Settings, back to whatever they cover.
    pub fn close_settings(&mut self) {
        if self.nav.page == Page::Settings {
            self.nav.page = self.under_settings;
        }
    }

    /// Opens what a notice names. A hidden task draws its cards beside its
    /// parent, so that opens instead, where it still exists.
    fn open_notice(&mut self, id: &str, tx: &mut Tx) {
        self.close_settings();
        if matches!(self.nav.page, Page::Issues | Page::Pulls) {
            self.nav.page = if self.nav.session.is_some() {
                Page::Task
            } else {
                Page::NewTask
            };
        }
        self.moves += 1;
        let since = self.place();
        let id = id.to_string();
        self.index_item(&id.clone(), tx, move |app, found, tx| {
            let item = found.as_ref().ok().and_then(Option::as_ref);
            // A bot's sub-task whose parent is gone opens where it was adopted.
            let up = item.filter(|i| i.hidden);
            let up = up.and_then(|i| i.adopted_by.clone().or(i.parent_session_id.clone()));
            let gone = matches!(found, Ok(None));
            let Some(up) = up else {
                return app.land_notice(since, id, gone, tx);
            };
            app.index_item(&up, tx, move |app, parent, tx| {
                let parent = parent.ok().flatten().map(|p| p.session_id);
                app.land_notice(since, parent.unwrap_or(id), false, tx);
            });
        });
    }

    fn land_notice(&mut self, since: Since, id: String, gone: bool, tx: &mut Tx) {
        if self.place() != since {
            return;
        }
        if gone {
            return self.act(Action::Notice("Session not found.".into()), tx);
        }
        self.open_following(&id, tx);
    }

    /// Opens a session named outside the list, hidden or not, and has the project
    /// filter follow it there. What the ready-to-merge card does.
    pub fn open_following(&mut self, id: &str, tx: &mut Tx) {
        self.act(Action::Open(id.into()), tx);
        let since = self.place();
        self.index_item(id, tx, move |app, found, tx| {
            let Some(item) = found.ok().flatten().filter(|_| app.place() == since) else {
                return;
            };
            let parts = app.parts;
            parts.iter().for_each(|p| p.followed(&item.project_path, app, tx));
        });
    }

    /// What must not have changed for a notice's answer to still be wanted.
    fn place(&self) -> Since {
        (self.moves, self.prefs.str("ade.projectFilter").map(str::to_string))
    }

    /// A session's index entry, off the server where the lists held here have
    /// none: a notice can name a settled one. `Ok(None)` for one that is gone,
    /// an error where the server could not say.
    fn index_item(&mut self, id: &str, tx: &mut Tx, land: impl FnOnce(&mut App, Found, &mut Tx) + Send + 'static) {
        if let Some(item) = self.store.session(id).cloned() {
            return land(self, Ok(Some(item)), tx);
        }
        self.call(
            "session_index_item",
            json!({ "sessionId": id }),
            move |app, reply, tx| {
                let found = reply.and_then(|item| serde_json::from_value(item).map_err(|e| json!(e.to_string())));
                land(app, found, tx);
            },
        );
    }

    /// Tells the parts what the last handlers moved, once they have all run.
    /// True where that changed anything.
    pub(crate) fn settle(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let numbered = self.tick_jump(clock);
        self.note_under_settings();
        // The page is set in many places, and each of them means no selection.
        let deselected = self.nav.page == Page::NewTask && self.nav.session.take().is_some();
        let moved = self.told != self.nav.session;
        if deselected {
            self.moves += 1;
        }
        if moved {
            self.told = self.nav.session.clone();
            let parts = self.parts;
            parts.iter().for_each(|p| p.moved(self, tx));
        }
        numbered || deselected || moved
    }

    pub(crate) fn focus(&mut self, focused: bool, tx: &mut Tx) {
        self.focused = focused;
        let parts = self.parts;
        parts.iter().for_each(|p| p.focus(focused, self, tx));
    }

    /// What of the keyboard is kept from the app by something covering it.
    pub fn hold(&self) -> Option<Hold> {
        let settings = (self.nav.page == Page::Settings).then_some(Hold::Shell);
        self.parts.iter().filter_map(|p| p.hold(self)).chain(settings).max()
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
        self.call(cmd, args, move |app, reply, _| app.land(read, reply));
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

    /// A key going down, before any field has it. Shortcuts are read here, since
    /// a text field would keep ⌘⇧↑ for its own.
    pub(crate) fn capture(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.crashed || self.hold() == Some(Hold::All) {
            return false;
        }
        let press = Press::of(key, tx);
        let parts = self.parts;
        self.digit(&press, tx)
            || parts.iter().any(|p| p.key_first(key, self, tx))
            || (self.is_chord(&press) && self.offer(key, tx))
    }

    /// A key nothing focused took. A shortcut was offered on the way down.
    pub(crate) fn key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.crashed || self.hold() == Some(Hold::All) {
            return false;
        }
        let press = Press::of(key, tx);
        if !self.is_chord(&press) && self.offer(key, tx) {
            return true;
        }
        let parts = self.parts;
        let bare = !(press.meta || press.ctrl || press.alt || press.shift);
        press.key == "Escape" && bare && parts.iter().any(|p| p.escape(self, tx))
    }

    fn offer(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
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

/// The reader's moves so far, and the project filter.
type Since = (u64, Option<String>);
type Found = Result<Option<SessionIndexItem>, Value>;

/// The palette in light and in dark. Glass is the Mac window's alone, and not wired yet.
fn looks(palette: Palette) -> [Theme; 2] {
    [Theme::new(palette, false, false), Theme::new(palette, true, false)]
}

#[cfg(test)]
mod tests;
