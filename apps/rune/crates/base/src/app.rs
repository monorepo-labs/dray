use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use dray_core::store::SessionStatus;
use rune::{App as Host, AppHandle, El, KeyEvent, Mods, Tx, el};
use serde_json::{Value, json};
use ui_cloud::{Cloud, LOCAL, Runner};
use ui_kit::{At, Layer};
use ui_store::{Link, Load, PAGE_TURNS, Read, Store, time};
use ui_theme::{Palette, Theme, shell};
use ui_turns::Transcript;
use ui_wire::{Reply, Signal, Wire, error_text};

use crate::reach::Reach;
use crate::{Action, Cover, Page, PanelTab, Part, Place, Prefs, Shortcut, View, pressed};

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
    /// The system asks for less motion.
    pub reduced_motion: bool,
    /// The window is drawn on the CPU: every frame costs dear. `None` until that is known.
    pub software: Option<bool>,
    /// Device pixels to a point.
    pub scale: f32,
    pub focused: bool,
}

type View_ = fn(&App) -> El;

/// Everything the app holds. One value, changed only in handlers and drawn by the parts.
pub struct App {
    pub store: Store,
    pub nav: Nav,
    pub prefs: Prefs,
    /// Which machine a task runs on, shared by whatever starts or draws one.
    pub cloud: Cloud,
    pub menu: Option<OpenMenu>,
    pub window: Cell<WindowFacts>,
    /// Now, in milliseconds. Fixed in a snapshot, so times read the same every run.
    pub now: i64,
    parts: &'static [&'static dyn Part],
    held: HashMap<TypeId, Box<dyn Any>>,
    wire: Wire,
    handle: Option<AppHandle<App>>,
    looks: [Theme; 2],
    layer: RefCell<Layer>,
    focused: Option<bool>,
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
        let wire = Wire::fixture(HashMap::new());
        App {
            cloud: Reach::cloud(&wire, None, Runner::Still, &Prefs::default()),
            store: Store::default(),
            nav: Nav::default(),
            prefs: Prefs::default(),
            menu: None,
            window: Cell::default(),
            now: crate::fixture::NOW,
            parts: &[],
            held: HashMap::new(),
            wire,
            handle: None,
            looks: looks(Palette::Default),
            layer: RefCell::default(),
            focused: None,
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
        app.cloud = Reach::cloud(&app.wire, app.handle.clone(), Runner::live(), &app.prefs);
        app.init_parts();
        app
    }

    fn init_parts(&mut self) {
        for part in self.parts {
            part.init(self);
        }
    }

    /// Answers from `wire` instead of a server, for snapshots and tests.
    pub fn fixture_wire(&mut self, wire: Wire) {
        self.cloud.set_host(Reach::host(&wire, None));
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

    /// The part whose full-window page is on top, if one is up.
    fn top_cover(&self) -> Option<&'static dyn Part> {
        self.parts.iter().rev().find(|p| p.cover(self).is_some()).copied()
    }

    /// The id of the part whose full-window page is on top.
    pub fn covered_by(&self) -> Option<&'static str> {
        self.top_cover().map(|p| p.id())
    }

    /// What the full-window pages leave of the app: `Instead` where any stands in for it.
    /// A quit asks nothing then, the dialog being the app's (`useQuitAtOnce`).
    pub fn cover(&self) -> Option<Cover> {
        let mut covers = self.parts.iter().filter_map(|p| p.cover(self));
        let first = covers.next()?;
        Some(if first == Cover::Instead || covers.any(|c| c == Cover::Instead) {
            Cover::Instead
        } else {
            Cover::Over
        })
    }

    /// The pages of every part that has the window, bottom first. Only the top one takes input.
    pub(crate) fn draw_covers(&self) -> Vec<El> {
        let top = self.covered_by();
        self.parts
            .iter()
            .filter(|p| p.cover(self).is_some())
            .filter_map(|p| Some((p.id(), p.draw(Place::Cover, self)?)))
            .map(|(id, page)| {
                let page = el()
                    .key(format!("cover/{id}"))
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .child(page);
                if top == Some(id) { page } else { page.inert() }
            })
            .collect()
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
            Action::OpenSettings(_) => self.nav.page = Page::Settings,
            Action::NewTaskIn(_) | Action::OpenDraft(_) => self.nav.page = Page::NewTask,
            Action::OpenFile { .. } => self.nav.view = View::Files,
            Action::Lies(..) | Action::PagePointer(_) | Action::WindowShown(_) => {}
            action => log::debug!("nobody took {action:?}"),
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

    /// Waits on `work` off the UI thread, then runs `land` on it with what came
    /// back: how a handler follows something [`App::cloud`] answers with. A
    /// snapshot's lands before this returns, unless it had to wait for more
    /// than a call.
    pub fn wait<T: Send + 'static>(
        &mut self,
        work: impl Future<Output = T> + Send + 'static,
        land: impl FnOnce(&mut App, T, &mut Tx) + Send + 'static,
    ) {
        let runner = self.cloud.runner().clone();
        match self.handle.clone() {
            Some(handle) => runner.spawn(async move {
                let out = work.await;
                handle.update(move |app, tx| land(app, out, tx));
            }),
            None => {
                let (send, out) = std::sync::mpsc::channel();
                runner.spawn(async move { drop(send.send(work.await)) });
                if let Ok(out) = out.try_recv() {
                    land(self, out, &mut Tx::default());
                }
            }
        }
    }

    /// Runs `f` on the UI thread from any other, with the app to change.
    /// `None` in a snapshot.
    pub fn handle(&self) -> Option<AppHandle<App>> {
        self.handle.clone()
    }

    /// Selects a session, reads its transcript if it is not held, and clears its unread mark.
    pub fn open(&mut self, id: &str) {
        self.nav.page = Page::Task;
        self.select(id);
    }

    /// [`App::open`] without leaving the page over the task, if one is up.
    pub fn select(&mut self, id: &str) {
        self.store.kept_unread = None;
        if self.nav.session.as_deref() != Some(id) {
            self.nav.view = View::Chat;
            self.nav.session = Some(id.into());
        }
        // A read that failed is made again: nobody may have been looking when it did.
        if !matches!(
            self.store.chats.get(id).map(|c| &c.load),
            Some(Load::Loading | Load::Ready)
        ) {
            self.store.open(id).load = Load::Loading;
            self.read(Read::Transcript(id.into()));
        }
        if self.nav.page == Page::Task && self.store.seen(id) {
            self.send("mark_session_read", json!({ "sessionId": id, "read": true }));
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
        self.call(cmd, args, move |app, reply, _| {
            let before = app.store.list_version;
            app.land(read, reply);
            app.listed(before);
        });
    }

    /// Tells every part, where the list has moved since `before`.
    fn listed(&mut self, before: u64) {
        let parts = self.parts;
        if self.store.list_version != before {
            parts.iter().for_each(|p| p.listed(self));
        }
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
            (Read::Projects, list) => {
                self.store.land_projects(list);
                self.arrange_projects();
            }
            (Read::Bots, list) => self.store.land_bots(list),
            (_, previews) => return self.store.land_previews(previews),
        }
        self.read(Read::Previews);
    }

    /// Puts the projects in the reader's order. Call it again once that has moved.
    pub fn arrange_projects(&mut self) {
        let order = self.prefs.get("ade.projectOrder").and_then(|o| o.as_array());
        let order: Vec<String> = order
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().map(Into::into))
            .collect();
        ui_store::projects::arrange(&mut self.store.projects, &order);
        self.store.list_version += 1;
    }

    pub(crate) fn signal(&mut self, signal: Signal, tx: &mut Tx) {
        let parts = self.parts;
        match signal {
            Signal::Up => {
                self.store.connected();
                self.cloud.connected();
                parts.iter().for_each(|p| p.connected(self));
            }
            Signal::Down(reason) => self.store.dropped(reason),
            Signal::Event { name, payload } => {
                let before = self.store.list_version;
                self.cloud.event(LOCAL, &name, &payload);
                for read in self.store.event(&name, &payload) {
                    self.read(read);
                }
                parts.iter().for_each(|p| p.event(&name, &payload, self, tx));
                self.see_open(tx);
                self.listed(before);
            }
        }
    }

    /// A turn that ends in the chat being read is read already.
    fn see_open(&mut self, _tx: &mut Tx) {
        if self.nav.page != Page::Task || self.cover() == Some(Cover::Instead) {
            return;
        }
        let Some(id) = self.nav.session.clone() else { return };
        if self.store.kept_unread.as_ref() != Some(&id) && self.store.seen(&id) {
            self.send("mark_session_read", json!({ "sessionId": id, "read": true }));
        }
    }

    pub(crate) fn key_first(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if let Some(top) = self.top_cover() {
            return top.key_first(key, self, tx);
        }
        let parts = self.parts;
        parts.iter().any(|p| p.key_first(key, self, tx))
    }

    pub(crate) fn released(&mut self) {
        let parts = self.parts;
        parts.iter().for_each(|p| p.released(self));
    }

    pub(crate) fn modifiers(&mut self, held: Mods) {
        let parts = self.parts;
        // Under a full-window page the app reads none as held.
        let held = if self.cover().is_some() { Mods::default() } else { held };
        parts.iter().for_each(|p| p.modifiers(held, self));
    }

    /// Tells every part that pull requests were read again.
    pub fn pulls_read(&mut self, tx: &mut Tx) {
        let parts = self.parts;
        parts.iter().for_each(|p| p.pulls_read(self, tx));
    }

    pub(crate) fn key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let parts = self.parts;
        if let Some(top) = self.top_cover() {
            // Held back from the app even where the page has no use for it.
            return top.key(key, self, tx) || self.cover() == Some(Cover::Over);
        }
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
            return parts.iter().any(|p| p.key_last(key, self, tx));
        }
        true
    }

    pub(crate) fn window_focus(&mut self, focused: bool, tx: &mut Tx) {
        if self.focused.replace(focused) != Some(focused) {
            if focused {
                crate::holiday::check(self);
            }
            self.window.get_mut().focused = focused;
            self.parts.iter().for_each(|p| p.focus(focused, self, tx));
        }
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
mod tests {
    use ui_store::fixture::{event_json, session_json};

    use super::*;
    use crate::dray_core::store::SessionStatus;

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
    fn a_task_marked_unread_stays_so_until_it_is_opened_again() {
        let tx = &mut Tx::default();
        let mut app = App::bare();
        open(&mut app, json!([]));
        app.open("s");
        app.store.mark_unread("s");
        app.see_open(tx);
        assert_eq!(app.store.status_of("s"), SessionStatus::Completed);
        app.open("s");
        assert_eq!(app.store.status_of("s"), SessionStatus::Idle);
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
