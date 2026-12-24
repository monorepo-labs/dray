use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dray_core::harness::Harness;
use dray_core::store::SessionStatus;
use rune::{App as Host, AppHandle, El, KeyEvent, Mods, Tx, el};
use serde_json::{Value, json};
use ui_cloud::{Cloud, Runner};
use ui_kit::{At, Copied, Layer, Tip, Tips, cancels_window};
use ui_store::{Link, Load, PAGE_TURNS, Read, Store, time};
use ui_theme::{Palette, shell};
use ui_turns::Transcript;
use ui_wire::{Cancel, Event, LOCAL, Reply, Signal, Wire, cancellable, error_text};

use crate::appearance::Looks;
use crate::listener::{Heard, Listener};
use crate::reach::Reach;
use crate::{Action, Cover, OpenRuns, Page, PanelTab, Part, Place, Prefs, TabFacts, View};

/// Where the reader is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nav {
    pub page: Page,
    /// The task on screen, or the last one that was.
    pub session: Option<String>,
    pub view: View,
    /// The right panel's tab, or `None` while it is shut. `right-panel` keeps it:
    /// ask for a change with [`Action::Panel`].
    pub panel: Option<PanelTab>,
    /// The bot's chat whose tab row the session is open in, where it is a task
    /// there. One row shares one panel. `tabs` keeps it.
    pub row: Option<String>,
    /// The split group on screen. Its panes share one panel. `splits` keeps it.
    pub group: Option<String>,
    /// What a panel body pads its end by, to scroll clear of the dots over it.
    pub panel_foot: f32,
    /// Counts the times a task came on screen. What a row holds only while its
    /// chat is up is kept under this: a row scrolled away unmounts as well.
    pub visit: u64,
    /// Settings is up, on this tab. It covers the window and changes nothing
    /// under it, so closing it goes back to what was there.
    pub settings: Option<&'static str>,
    /// On the new-task page: the bot whose first message it writes.
    pub new_bot: Option<String>,
}

impl Nav {
    pub fn settings_open(&self) -> bool {
        self.settings.is_some() || self.page == Page::Settings
    }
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
#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// It is the front window. Taken to be until the system says otherwise.
    pub focused: bool,
}

impl Default for WindowFacts {
    fn default() -> Self {
        WindowFacts {
            size: (0.0, 0.0),
            maximized: false,
            full_screen: false,
            system_dark: false,
            reduced_motion: false,
            software: None,
            scale: 0.0,
            focused: true,
        }
    }
}

type View_ = fn(&App) -> El;
type Later = Box<dyn FnOnce(&mut App, &mut Tx)>;

/// Everything the app holds. One value, changed only in handlers and drawn by the parts.
pub struct App {
    pub store: Store,
    pub nav: Nav,
    pub prefs: Prefs,
    /// Which machine a task runs on, shared by whatever starts or draws one.
    pub cloud: Cloud,
    pub menu: Option<OpenMenu>,
    pub runs: OpenRuns,
    /// Sessions wearing a jump digit while the chord is held, in digit order.
    pub jumps: Vec<String>,
    /// Search has the icon rail open at full width, for as long as it is up.
    pub unfolded: bool,
    pub window: Cell<WindowFacts>,
    pub listener: Option<Listener>,
    /// Now, in milliseconds. Fixed in a snapshot, so times read the same every run.
    pub now: i64,
    pub(crate) parts: &'static [&'static dyn Part],
    pub(crate) tips: Tips,
    /// What `wake_after` was asked to run, and when on [`Tx::clock`].
    due: Vec<(f64, Later)>,
    held: HashMap<TypeId, Box<dyn Any>>,
    wire: Wire,
    handle: Option<AppHandle<App>>,
    pub(crate) looks: Looks,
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
            runs: OpenRuns::default(),
            jumps: Vec::new(),
            unfolded: false,
            window: Cell::default(),
            listener: None,
            now: crate::fixture::NOW,
            tips: Tips::default(),
            due: Vec::new(),
            parts: &[],
            held: HashMap::new(),
            wire,
            handle: None,
            looks: Looks::new(Palette::Default, false),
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
        // What lies behind a window is only ever seen through on a Mac.
        app.looks = Looks::new(Palette::coerce(app.prefs.str(Palette::KEY)), cfg!(target_os = "macos"));
        let handle = host.handle();
        app.wire = Wire::attach(move |signal| handle.update(move |app, tx| app.signal(signal, tx)));
        app.cloud = Reach::cloud(&app.wire, app.handle.clone(), Runner::live(), &app.prefs);
        let handle = host.handle();
        ui_icons::on_picture(move || handle.update(|_, _| {}));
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

    /// What the first part with something in that tab says of it.
    pub fn panel_tab(&self, tab: PanelTab, session: &str) -> Option<TabFacts> {
        self.parts.iter().find_map(|p| p.panel_tab(tab, session, self))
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
    /// What `build` floats itself lies over it, so a dialog's tooltips are drawn there.
    pub fn float(&self, build: impl FnOnce(&mut Layer)) {
        let mut layer = self.layer.take();
        build(&mut layer);
        layer.extend(self.layer.take());
        self.layer.replace(layer);
    }

    /// Hangs a tooltip on `trigger`, whose own key is `key`. Called while drawing.
    pub fn tip(&self, key: &str, trigger: El, tip: Tip) -> El {
        let mut layer = self.layer.borrow_mut();
        tip.build(self.look(), &self.tips, &mut layer, key, trigger, |app: &mut App| {
            &mut app.tips
        })
    }

    /// [`App::after`] on the window's own clock, which a test drives.
    fn wake_after(&mut self, secs: f64, tx: &mut Tx, f: impl FnOnce(&mut App, &mut Tx) + 'static) {
        let at = tx.clock() + secs;
        self.due.push((at, Box::new(f)));
        tx.wake_at(at);
    }

    /// Copies `text`, and marks it in the [`Copied`] that `at` finds until the
    /// check has shown long enough. A failed write is logged and marks nothing.
    pub fn copy<T: 'static>(text: impl Into<String>, mark: T, tx: &mut Tx, at: fn(&mut App) -> &mut Copied<T>) {
        tx.copy_then(text.into(), move |app: &mut App, wrote, tx| {
            if let Err(e) = wrote {
                return log::error!("failed to copy: {e:?}");
            }
            let copied = at(app);
            let (turn, secs) = (copied.set(mark), copied.secs());
            app.wake_after(secs, tx, move |app, _| at(app).clear(turn));
        });
    }

    /// Runs what is due. Whether anything was, so the window draws again.
    pub(crate) fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let opened = self.tips.tick(clock);
        let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.due)
            .into_iter()
            .partition(|(at, _)| clock >= *at);
        self.due = waiting;
        let ran = !due.is_empty();
        due.into_iter().for_each(|(_, f)| f(self, tx));
        ran || opened
    }

    /// Moves the clock. Rows are redrawn only where one's age would read differently.
    pub(crate) fn move_clock(&mut self, now: i64) {
        let was = std::mem::replace(&mut self.now, now);
        let moved = |stamp: &str| {
            time::relative(stamp, was) != time::relative(stamp, now)
                || time::same_day(stamp, was) != time::same_day(stamp, now)
        };
        let held = self.store.sessions.iter().chain(self.store.settled.iter().flatten());
        let moved = held.into_iter().any(|i| moved(&i.modified));
        self.store.list_version += moved as u64;
    }

    /// What this draw floated: menus and dialogs, for whoever draws the window.
    pub fn take_layer(&self) -> Layer {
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

    /// Lets every part set the window up.
    pub(crate) fn window_hooks(&mut self, host: Host<App>) -> Host<App> {
        let parts = self.parts;
        parts.iter().fold(host, |host, p| p.window(host, self))
    }

    /// Tells every part something this machine noticed, as an event of the server's.
    pub fn emit(&mut self, name: &str, payload: Value, tx: &mut Tx) {
        let parts = self.parts;
        parts.iter().for_each(|p| p.event(name, &payload, self, tx));
    }

    /// Whether some part took `action`. [`App::act`] for one the app has no answer to itself.
    pub fn offer(&mut self, action: &Action, tx: &mut Tx) -> bool {
        let parts = self.parts;
        parts.iter().any(|p| p.act(action, self, tx))
    }

    /// Asks the rest of the app for something.
    pub fn act(&mut self, action: Action, tx: &mut Tx) {
        if self.offer(&action, tx) {
            return;
        }
        match action {
            Action::Open(id) | Action::OpenTask { id, .. } => self.open(&id),
            Action::Go(page) => {
                self.nav.page = page;
                self.nav.settings = None;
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
            Action::NewTaskIn(_) | Action::OpenDraft(_) => self.act(Action::Go(Page::NewTask), tx),
            // With no page to show it, the tracker's own is the only answer left.
            Action::IssueFailed { identifier, why } => {
                self.act(Action::Notice(format!("Could not update {identifier}\n{why}")), tx);
            }
            Action::OpenIssue(issue) if issue.url.is_empty() => {}
            Action::OpenIssue(issue) => {
                if let Err(e) = tx.open_url(&issue.url) {
                    log::warn!("could not open an issue: {e:?}");
                }
            }
            Action::OpenSettings(tab) => self.nav.settings = Some(tab),
            Action::OpenFile { .. } => self.nav.view = View::Files,
            Action::ShowIssue { .. } => self.nav.panel = Some(PanelTab::Issue),
            // Told rather than asked: nobody has to care.
            Action::FileRead { .. } | Action::TabClosed { .. } => {}
            Action::Lies(..) | Action::PagePointer(_) | Action::WindowShown(_) | Action::SandboxChanged(_) => {}
            Action::Quit => tx.quit(),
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
            Action::Typed(_) | Action::Sent { .. } => {}
            action => log::debug!("nobody took {action:?}"),
        }
    }

    /// Sends `cmd` with camelCase `args`, as React's `invoke` does. `land` runs
    /// on the UI thread with the reply; a snapshot's runs before this returns.
    pub fn call(&mut self, cmd: &str, args: Value, land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static) {
        self.call_to(None, cmd, args, land);
    }

    /// [`App::call`] to a server by name, where its arguments don't say which.
    /// What it returns drops the call, which then lands as `ui_wire::CANCELLED`.
    /// A command some part answers itself never reaches This Mac's server.
    pub fn call_to(
        &mut self,
        server: Option<&str>,
        cmd: &str,
        args: Value,
        land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
    ) -> Cancel {
        let parts = self.parts;
        let here = server.is_none_or(|server| server == LOCAL);
        if here && let Some(work) = parts.iter().find_map(|p| p.answer(cmd, &args, self)) {
            let Some(handle) = self.handle.clone() else {
                land(self, work(), &mut Tx::default());
                return cancellable(|_| {}).1;
            };
            let (done, call) = cancellable(move |reply| handle.update(move |app, tx| land(app, reply, tx)));
            std::thread::spawn(move || done(work()));
            return call;
        }
        match self.handle.clone() {
            Some(handle) => self.wire.call_to(server, cmd, args, move |reply| {
                handle.update(move |app, tx| land(app, reply, tx))
            }),
            None => {
                let (send, reply) = std::sync::mpsc::channel();
                let call = self
                    .wire
                    .call_to(server, cmd, args, move |reply| drop(send.send(reply)));
                if let Ok(reply) = reply.try_recv()
                    && reply != crate::snapshot::WAITING
                {
                    land(self, reply, &mut Tx::default());
                }
                call
            }
        }
    }

    /// The connection itself: files, the network, which server a session is on.
    pub fn wire(&self) -> &Wire {
        &self.wire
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

    /// Takes a question off every device's "Waiting on you" card.
    pub fn dismiss_question(&mut self, session: &str, id: &str) {
        self.store.questions.dismiss(session, id);
        self.send("dismiss_question", json!({ "sessionId": session, "id": id }));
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

    /// Whether a part refuses sends from this composer for now.
    pub fn send_blocked(&self, session: Option<&str>) -> bool {
        self.parts.iter().any(|p| p.blocks_send(session, self))
    }

    /// The agent the composer's next message goes to: the one picked, else the
    /// session's own, else what a new task starts on.
    pub fn harness(&self, session: Option<&str>) -> Harness {
        let own = |id| self.store.session(id).map(|i| i.harness);
        let prefs = || serde_json::from_value(self.prefs.get("ade.composerPrefs")?["harness"].clone()).ok();
        match session {
            Some(id) => self.store.picked.get(id).copied().or_else(|| own(id)),
            None => prefs(),
        }
        .unwrap_or(Harness::ClaudeCode)
    }

    /// Selects a session, reads its transcript if it is not held, and clears its unread mark.
    pub fn open(&mut self, id: &str) {
        let here = matches!(self.nav.page, Page::Task | Page::Settings) && self.nav.session.as_deref() == Some(id);
        self.nav.visit += u64::from(!here);
        self.nav.page = Page::Task;
        self.nav.settings = None;
        self.select(id);
    }

    /// [`App::open`] without leaving the page over the task, if one is up.
    pub fn select(&mut self, id: &str) {
        self.store.kept_unread.clear();
        self.nav.new_bot = None;
        if self.nav.session.as_deref() != Some(id) {
            self.nav.view = View::Chat;
            self.nav.session = Some(id.into());
        }
        self.prefetch(id);
        if self.nav.page == Page::Task {
            self.mark_read(id);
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

    /// Clears a finished turn's unread mark, here and on the server. One the
    /// reader put there stays until they open the task again.
    pub fn mark_read(&mut self, id: &str) {
        if !self.store.kept_unread.contains(id) && self.store.seen(id) {
            // A lost write costs one stale mark after a restart, so nobody hears of it.
            let args = json!({ "sessionId": id, "read": true });
            self.call("mark_session_read", args, |_, _, _| {});
        }
    }

    /// Closes a run's tab. One closed while on screen leaves its session on the chat.
    pub fn close_run(&mut self, session: &str, run: &str) {
        self.runs.close(session, run);
        if self.nav.view == View::Run
            && self.nav.session.as_deref() == Some(session)
            && self.runs.lit(session).is_none()
        {
            self.nav.view = View::Chat;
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
            Read::Agents => ("agent_availability", json!({})),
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
            app.land(read.clone(), reply);
            let parts = app.parts;
            parts.iter().for_each(|p| p.landed(&read, app, tx));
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
            (Read::Agents, list) => return self.store.land_agents(list),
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
                self.cloud.connected();
                parts.iter().for_each(|p| p.connected(self));
            }
            Signal::Down(reason) => self.store.dropped(reason),
            Signal::Event(Event { server, name, payload }) => {
                self.cloud.event(&server, &name, &payload);
                for read in self.store.event(&name, &payload) {
                    self.read(read);
                }
                parts.iter().for_each(|p| p.event(&name, &payload, self, tx));
                self.see_open();
                self.see_hidden(&name, &payload);
            }
        }
    }

    /// The session the reader has in front of them, whatever window is in front.
    /// Issues, Pull requests and Settings cover it and leave it selected.
    pub fn on_screen(&self) -> Option<&str> {
        // Behind the sign-in gate there is no app to look at.
        let shown = self.nav.page != Page::NewTask && self.cover() != Some(Cover::Instead);
        self.nav.session.as_deref().filter(|_| shown)
    }

    /// A turn that ends in the chat being read is read already. Reading takes
    /// looking, so a window behind another reads nothing until it comes back.
    pub fn see_open(&mut self) {
        if !self.window.get().focused {
            return;
        }
        if let Some(id) = self.on_screen().map(str::to_string) {
            self.mark_read(&id);
        }
    }

    /// A hidden session's finish is left to the one that started it. Unread, it
    /// would hold the badge up with no row to clear it from.
    fn see_hidden(&mut self, name: &str, payload: &Value) {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        if name == "session_status" && self.store.session(id).is_some_and(|i| i.hidden) {
            self.mark_read(id);
        }
    }

    pub(crate) fn key_first(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if let Some(top) = self.top_cover() {
            return top.key_first(key, self, tx);
        }
        let parts = self.parts;
        parts.iter().any(|p| p.key_first(key, self, tx))
    }

    pub(crate) fn modifiers(&mut self, held: Mods) {
        let parts = self.parts;
        // Under a full-window page the app reads none as held.
        let held = if self.cover().is_some() { Mods::default() } else { held };
        parts.iter().for_each(|p| p.modifiers(held, self));
    }

    pub(crate) fn frame(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let parts = self.parts;
        // Not `any`: every part's clock runs, whichever asks for a redraw.
        parts.iter().fold(false, |redraw, p| p.frame(clock, self, tx) | redraw)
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
        parts.iter().any(|p| p.key(key, self, tx))
            || self.appearance_key(key, tx)
            || parts.iter().any(|p| p.key_last(key, self, tx))
            // Taken either way: unhandled, macOS would leave full screen on it.
            || cancels_window(key)
    }

    pub(crate) fn window_focus(&mut self, focused: bool, tx: &mut Tx) {
        if self.focused.replace(focused) != Some(focused) {
            if focused {
                crate::holiday::check(self);
            }
            self.window.get_mut().focused = focused;
            self.parts.iter().for_each(|p| p.focus(focused, self, tx));
            self.heard(Heard::Front(focused), tx);
        }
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

    /// The right panel's width: a session's own, or the pages' one for `None`.
    /// Before the window's own limits, which the frame knows.
    pub fn panel_width(&self, session: Option<&str>) -> f32 {
        let key = session.map_or("ade.rightPanelWidth".into(), |id| format!("ade.rightPanelWidth.{id}"));
        let width = self.prefs.f32(&key).unwrap_or(shell::PANEL_DEFAULT);
        width.max(shell::PANEL_MIN)
    }

    /// The sidebar is up as the strip of icons.
    pub fn rail(&self) -> bool {
        self.sidebar_width() == Some(shell::SIDEBAR_RAIL)
    }
}

#[cfg(test)]
mod tests {
    use dray_core::store::SessionStatus;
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
    fn a_task_marked_unread_stays_so_until_it_is_opened_again() {
        let mut app = App::bare();
        app.window.get_mut().focused = true;
        open(&mut app, json!([]));
        app.open("s");
        app.store.mark_unread("s");
        app.store.mark_unread("another");
        app.see_open();
        assert_eq!(app.store.status_of("s"), SessionStatus::Completed);
        app.open("s");
        assert_eq!(app.store.status_of("s"), SessionStatus::Idle);
    }

    #[test]
    fn a_page_over_a_task_leaves_it_on_screen_and_a_new_task_does_not() {
        let mut app = App::bare();
        app.open("s");
        app.act(Action::Go(Page::Issues), &mut Tx::default());
        assert_eq!(app.on_screen(), Some("s"));
        app.act(Action::Go(Page::NewTask), &mut Tx::default());
        assert_eq!(app.on_screen(), None);
        app.act(Action::Go(Page::Issues), &mut Tx::default());
        assert_eq!(app.on_screen(), None);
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

    /// The world with its first session finished and selected.
    fn finished(focused: bool, page: Page) -> (App, String) {
        let mut app = App::bare();
        crate::fixture::world(&mut app);
        app.answers(&[("mark_session_read", json!(null))]);
        let id = app.store.sessions[0].session_id.clone();
        (app.nav.session, app.nav.page) = (Some(id.clone()), page);
        app.window.set(WindowFacts {
            focused,
            ..WindowFacts::default()
        });
        app.store
            .event("session_status", &json!({ "sessionId": id, "status": "completed" }));
        (app, id)
    }

    fn read(focused: bool, page: Page) -> bool {
        let (mut app, id) = finished(focused, page);
        app.see_open();
        app.store.status_of(&id) == SessionStatus::Idle
    }

    #[test]
    fn a_finish_is_read_only_by_someone_looking() {
        assert!(read(true, Page::Task));
        assert!(read(true, Page::Settings), "it is still the selected chat");
        assert!(!read(false, Page::Task), "they are in another app");
        assert!(!read(true, Page::NewTask));
    }

    #[test]
    fn a_hidden_finish_never_waits_on_the_reader() {
        let (mut app, id) = finished(false, Page::Task);
        let status = json!({ "sessionId": id, "status": "completed" });
        app.see_hidden("session_status", &status);
        assert_eq!(app.store.status_of(&id), SessionStatus::Completed);
        app.store.sessions[0].hidden = true;
        app.see_hidden("session_status", &status);
        assert_eq!(app.store.status_of(&id), SessionStatus::Idle);
    }
}
