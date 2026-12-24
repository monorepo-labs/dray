use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dray_core::bots::Bot;
use dray_core::harness::Harness;
use dray_core::issues::IssueRef;
use dray_core::store::SessionStatus;
use rune::{App as Host, AppHandle, El, KeyEvent, Mods, Tx, el};
use serde_json::{Value, json};
use ui_cloud::{Cloud, Runner, Unsent};
use ui_kit::{At, Copied, Layer, Tip, Tips, cancels_window};
use ui_machines::{Machines, Net};
use ui_store::terminals::NEW_TASK_ROW;
use ui_store::{Link, Looking, Read, Store, project, space, time};
use ui_theme::{Palette, shell};
use ui_turns::Transcript;
use ui_wire::{Cancel, Event, LOCAL, Reply, Signal, Wire, cancellable, error_text};

use crate::appearance::Looks;
use crate::chats::{Follow, News, Timers};
use crate::hover::Hover;
use crate::listener::{Heard, Listener};
use crate::machines::Saving;
use crate::reach::Reach;
use crate::{Action, Cover, FailedCall, OpenRuns, Page, PanelTab, Panes, Part, Place, Prefs, Report, TabFacts, View};

/// Where the reader is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nav {
    pub page: Page,
    /// The page [`Page::Settings`] opened over.
    pub under: Page,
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

    /// The page the window's frame shows: Settings lies over the one it opened
    /// on, and a new bot's dialog over the new task's.
    pub fn main(&self) -> Page {
        match self.page {
            Page::Settings => self.under,
            Page::NewBot => Page::NewTask,
            page => page,
        }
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

/// An issue a chat's card opened. It joins the session's links in the Issue
/// tab, and is not one of them.
#[derive(Clone, Debug, PartialEq)]
pub struct CardIssue {
    pub issue: IssueRef,
    /// Moves with every press, which opens the row even where it was folded.
    pub click: u64,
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
    /// It is the front window. Taken to be until the system says otherwise. What
    /// polls stops while it is not.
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
    /// Every server the app talks to, and what it holds for each.
    pub machines: Machines,
    pub nav: Nav,
    /// The view each row was left on. The one on screen is `nav.view`: read either through [`App::view_of`].
    pub views: HashMap<String, View>,
    pub prefs: Prefs,
    /// Which machine a task runs on, shared by whatever starts or draws one.
    pub cloud: Cloud,
    pub menu: Option<OpenMenu>,
    /// By session. With the links on its index entry, what its Issue tab holds.
    pub card_issues: HashMap<String, CardIssue>,
    pub runs: OpenRuns,
    /// Sessions wearing a jump digit while the chord is held, in digit order.
    pub jumps: Vec<String>,
    /// Search has the icon rail open at full width, for as long as it is up.
    pub unfolded: bool,
    pub window: Cell<WindowFacts>,
    /// The sidebar's and the right panel's widths.
    pub panes: Panes,
    pub listener: Option<Listener>,
    /// Now, in milliseconds. Fixed in a snapshot, so times read the same every run.
    pub now: i64,
    pub(crate) parts: &'static [&'static dyn Part],
    pub(crate) tips: Tips,
    /// What `wake_after` was asked to run, and when on [`Tx::clock`].
    due: Vec<(f64, Later)>,
    held: HashMap<TypeId, Box<dyn Any>>,
    wire: Wire,
    /// The way to other machines. `None` in a snapshot.
    pub(crate) net: Option<Net>,
    pub(crate) saving: Saving,
    /// What held flags are drawn over, by session.
    pub(crate) under: HashMap<String, crate::held::Under>,
    handle: Option<AppHandle<App>>,
    pub(crate) looks: Looks,
    layer: RefCell<Layer>,
    pub(crate) focused: Option<bool>,
    /// The window is off screen: hidden, minimised, or covered whole.
    pub(crate) hidden: bool,
    /// What the store was last told is on screen.
    pub(crate) looked: Looking,
    pub(crate) hover: Hover,
    pub(crate) timers: Timers,
    /// What the store has to say, for the next handler that can pass it on.
    pub(crate) owed: Vec<News>,
    /// Who waits on an action, by the ticket it was given.
    pub(crate) follows: HashMap<u64, Follow>,
    pub(crate) followed: u64,
    /// Transcript reads a leaving pointer may drop, by ticket.
    pub(crate) reads: HashMap<u64, Cancel>,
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

/// Where the sidebar's width is kept.
pub const SIDEBAR_WIDTH: &str = "ade.sidebarWidth";

impl App {
    /// With no server, no parts and nothing saved: what tests and snapshots start from.
    pub fn bare() -> App {
        let wire = Wire::fixture(HashMap::new());
        App {
            cloud: Reach::cloud(&wire, None, Runner::Still, &Prefs::default()),
            store: Store::default(),
            machines: Machines::default(),
            nav: Nav::default(),
            views: HashMap::new(),
            prefs: Prefs::default(),
            menu: None,
            card_issues: HashMap::new(),
            runs: OpenRuns::default(),
            jumps: Vec::new(),
            unfolded: false,
            // Its opening size, so the first frame is laid out for a window that wide.
            window: Cell::new(WindowFacts {
                size: crate::window::OPENING,
                ..WindowFacts::default()
            }),
            panes: Panes::default(),
            listener: None,
            now: crate::fixture::NOW,
            tips: Tips::default(),
            due: Vec::new(),
            parts: &[],
            held: HashMap::new(),
            wire,
            net: None,
            saving: Saving::default(),
            under: HashMap::new(),
            handle: None,
            looks: Looks::new(Palette::Default, false),
            layer: RefCell::default(),
            focused: None,
            hidden: false,
            looked: Looking::default(),
            hover: Hover::default(),
            timers: Timers::default(),
            owed: Vec::new(),
            follows: HashMap::new(),
            followed: 0,
            reads: HashMap::new(),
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
        app.restore_picks();
        app.store.order_projects(app.prefs.list(project::ORDER_KEY));
        let handle = host.handle();
        app.wire = Wire::attach(move |signal| handle.update(move |app, tx| app.signal(signal, tx)));
        app.net = Some(Net::start(&app.wire));
        let handle = host.handle();
        app.wire.on_failure(move |cmd, args, server, error| {
            let (cmd, args, server, error) = (cmd.to_string(), args.clone(), server.to_string(), error.clone());
            handle.update(move |app, _| app.call_failed(&cmd, &args, &server, &error));
        });
        app.cloud = Reach::cloud(&app.wire, app.handle.clone(), Runner::live(), &app.prefs);
        app.start_machines();
        let handle = host.handle();
        ui_icons::on_picture(move || handle.update(|_, _| {}));
        app.init_parts();
        app
    }

    pub(crate) fn quit(&mut self) {
        for part in self.parts {
            part.quit(self);
        }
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

    pub(crate) fn parts(&self) -> &'static [&'static dyn Part] {
        self.parts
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
        let mut transcript = Transcript::build(&log, live, &tasks);
        // A prompt the server logged keeps the row it was drawn in as it was
        // sent. Keyed on its own id it would remount, its pictures blank again.
        for turn in &mut transcript.turns {
            if let Some(prompt) = &turn.prompt {
                turn.key = chat.row_id(prompt).into();
            }
        }
        let transcript = Rc::new(transcript);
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
            .filter_map(|p| {
                let page = p.draw(Place::Cover, self);
                // Drawn after every page, a dialog of one below would lie over the top one.
                if top != Some(p.id()) {
                    self.take_layer();
                }
                Some((p.id(), page?))
            })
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
        self.machines.raised_here();
        let parts = self.parts;
        parts.iter().for_each(|p| p.event_from(LOCAL, name, &payload, self, tx));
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
                    self.nav.new_bot = None;
                }
                if page.is_new() {
                    // Left named, the task would open again behind the next page.
                    self.leave_session();
                }
                // Asked for with no task open, it starts over all the same.
                if page.is_new() && self.store.selected().is_none() {
                    self.chats(Store::new_task);
                }
            }
            Action::Show(view) if self.nav.main() == Page::NewTask => {
                self.set_view(NEW_TASK_ROW, view);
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
                        self.leave_session();
                        self.chats(|store| store.new_bot_chat(&id));
                        self.nav.new_bot = Some(id);
                    }
                    None => log::debug!("no bot {id}"),
                }
            }
            Action::Typed(_) | Action::Sent { .. } => {}
            action => log::debug!("nobody took {action:?}"),
        }
    }

    /// Offers a key typed in `session`'s composer to every part, before its
    /// editor reads it. True where one claimed it.
    pub fn typing_key(&mut self, session: Option<&str>, key: &KeyEvent, tx: &mut Tx) -> bool {
        let parts = self.parts;
        parts.iter().any(|p| p.typing_key(session, key, self, tx))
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
            // The wire tells of its own failures, and never hears of this call.
            let cmd = cmd.to_string();
            let land = move |app: &mut App, reply: Reply, tx: &mut Tx| {
                if let Err(error) = &reply {
                    app.call_failed(&cmd, &args, LOCAL, error);
                }
                land(app, reply, tx);
            };
            let Some(handle) = self.handle.clone() else {
                land(self, work(), &mut Tx::default());
                return cancellable(|_| {}).1;
            };
            let (done, call) = cancellable(move |reply| {
                handle.update(move |app, tx| {
                    land(app, reply, tx);
                    app.tell(tx);
                })
            });
            std::thread::spawn(move || done(work()));
            return call;
        }
        match self.handle.clone() {
            Some(handle) => self.wire.call_to(server, cmd, args, move |reply| {
                handle.update(move |app, tx| {
                    land(app, reply, tx);
                    app.tell(tx);
                })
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

    fn call_failed(&mut self, cmd: &str, args: &Value, server: &str, error: &Value) {
        let call = FailedCall {
            cmd,
            args,
            remote: server != LOCAL,
            error,
        };
        self.parts.iter().for_each(|p| p.call_failed(&call, self));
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

    /// Why a part has this composer's sends wait, or `None`.
    pub fn send_held(&self, session: Option<&str>) -> Option<String> {
        self.parts.iter().find_map(|p| p.holds_send(session, self))
    }

    /// Whether the composer on screen is being dictated into.
    pub fn dictating(&self) -> bool {
        self.parts.iter().any(|p| p.dictating(self))
    }

    /// The agent the composer's next message goes to: the one picked, else the
    /// session's own, else what a new task starts on.
    pub fn harness(&self, session: Option<&str>) -> Harness {
        let own = |id| self.store.session(id).map(|i| i.harness);
        match session {
            Some(id) => self.store.picked.get(id).copied().or_else(|| own(id)),
            None => Some(self.store.controls.harness),
        }
        .unwrap_or(Harness::ClaudeCode)
    }

    /// Selects a session, reads its transcript or what it missed, and clears its unread mark.
    pub fn open(&mut self, id: &str) {
        let here = matches!(self.nav.page, Page::Task | Page::Settings) && self.nav.session.as_deref() == Some(id);
        self.nav.visit += u64::from(!here);
        self.nav.page = Page::Task;
        self.nav.settings = None;
        self.select(id);
    }

    /// [`App::open`] without leaving the page over the task, if one is up.
    pub fn select(&mut self, id: &str) {
        self.nav.new_bot = None;
        if self.nav.session.as_deref() != Some(id) {
            self.leave_session();
            self.nav.view = self.view_of(id);
            self.nav.session = Some(id.into());
        }
        // One already selected is read again, and answers what was said of it.
        let again = self.store.selected() == Some(id);
        self.chats(|store| {
            if again {
                store.select(id);
            }
        });
    }

    /// Takes the session off screen, keeping the view it goes back to.
    pub(crate) fn leave_session(&mut self) {
        let view = std::mem::take(&mut self.nav.view);
        if let Some(left) = self.nav.session.take() {
            self.views.insert(left, view);
        }
    }

    /// Reads `id`'s transcript ahead of its being opened, unless it is held.
    pub fn prefetch(&mut self, id: &str) {
        self.read(Read::Transcript(id.into()));
    }

    /// Clears a finished turn's unread mark, here and on the server, bar one the
    /// reader put back by hand.
    pub fn mark_read(&mut self, id: &str) {
        self.chats(|store| store.clear_mark(id));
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

    /// Runs `f` once the handler running now is done; at once in a snapshot.
    pub(crate) fn soon(&mut self, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
        match self.handle.clone() {
            Some(handle) => handle.update(move |app, tx| {
                f(app, tx);
                app.tell(tx);
            }),
            None => f(self, &mut Tx::default()),
        }
    }

    pub(crate) fn released(&mut self, tx: &mut Tx) {
        self.parts.iter().for_each(|p| p.released(self, tx));
    }

    pub(crate) fn signal(&mut self, signal: Signal, tx: &mut Tx) {
        let parts = self.parts;
        match signal {
            Signal::Up => {
                self.chats(Store::connected);
                self.cloud.connected();
                parts.iter().for_each(|p| p.connected(self));
            }
            Signal::Down(reason) => self.chats(|store| store.dropped(reason)),
            Signal::Event(Event { server, name, payload }) => self.heard_from(&server, &name, payload, tx),
        }
        self.tell(tx);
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

    /// What was half written to `session`, taken out of its composer.
    pub fn take_unsent(&mut self, session: &str, tx: &mut Tx) -> Unsent {
        let taken = self.parts.iter().find_map(|p| p.take_unsent(session, self, tx));
        taken.unwrap_or_default()
    }

    /// Puts that in another chat's composer.
    pub fn put_unsent(&mut self, session: &str, unsent: Unsent, tx: &mut Tx) {
        let parts = self.parts;
        if !parts.iter().any(|p| p.put_unsent(session, &unsent, self, tx)) {
            log::warn!("nothing took what was half written to a moved bot");
        }
    }

    /// The session the reader has in front of them, whatever window is in front.
    /// Issues, Pull requests and Settings cover it and leave it selected.
    pub fn on_screen(&self) -> Option<&str> {
        // Behind the sign-in gate there is no app to look at.
        let shown = !self.nav.page.is_new() && self.cover() != Some(Cover::Instead);
        self.nav.session.as_deref().filter(|_| shown)
    }

    /// Tells the store what is on screen now. A turn that ended behind another
    /// window is read on coming back to it.
    pub fn see_open(&mut self) {
        self.chats(|_| ());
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

    /// Every part's turn before a frame. True where one changed what is drawn.
    pub(crate) fn frame(&mut self, clock: f64, tx: &mut Tx) -> bool {
        self.nav.under = self.nav.main();
        let parts = self.parts;
        // Not `any`: every part's clock runs, whichever asks for a redraw.
        parts.iter().fold(false, |redraw, p| p.frame(clock, self, tx) | redraw)
    }

    pub(crate) fn opened(&mut self) {
        self.parts.iter().for_each(|p| p.opened(self));
    }

    /// Has `what` counted, from anywhere: with no part to send it, it goes nowhere.
    pub fn report(&mut self, what: Report) {
        self.act(Action::Report(what), &mut Tx::default());
    }

    /// Tells every part that pull requests were read again.
    pub fn pulls_read(&mut self, tx: &mut Tx) {
        let parts = self.parts;
        parts.iter().for_each(|p| p.pulls_read(self, tx));
        self.save_kept();
    }

    pub(crate) fn key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let parts = self.parts;
        if let Some(top) = self.top_cover() {
            // Held back from the app even where the page has no use for it.
            return top.key(key, self, tx)
                || self.cover() == Some(Cover::Over)
                // Taken even with no app behind: unhandled, macOS would leave
                // full screen on the one and shut the window on the other.
                || cancels_window(key)
                || (cfg!(target_os = "macos") && rune::Chord::parse("mod+w").is_ok_and(|w| w.matches_tx(key, tx)));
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
            self.chats(|_| ());
            self.heard(Heard::Front(focused), tx);
        }
    }

    pub fn connected(&self) -> bool {
        self.store.link == Link::Up
    }

    /// The bot whose greeting stands where the New task page would (`welcomeBot`).
    /// One with nothing to say is written to from that page instead.
    pub fn welcome_bot(&self) -> Option<&Bot> {
        let id = self.nav.new_bot.as_ref()?;
        let greets = |b: &&Bot| !b.greeting.is_empty() || b.welcome.as_ref().is_some_and(|w| !w.is_empty());
        self.store.bots.iter().find(|b| b.id == *id).filter(greets)
    }

    /// The width the sidebar is drawn at, or `None` while it is shut.
    pub fn sidebar_width(&self) -> Option<f32> {
        let shut = self.prefs.bool("ade.sidebarCollapsed").unwrap_or(false);
        (!shut).then(|| self.panes.sidebar.drawn(&self.prefs, SIDEBAR_WIDTH, self.unfolded))
    }

    /// The sidebar is up as the strip of icons. It keeps its rows while it folds,
    /// clipped, and turns into the strip once it lands.
    pub fn rail(&self) -> bool {
        self.sidebar_width() == Some(shell::SIDEBAR_RAIL)
    }

    /// The new task's own view, which is not the last task's: a terminal or the
    /// browser lit there puts the composer away.
    pub fn new_task_view(&self) -> View {
        // A bot's greeting stands there instead, whose page has no tabs.
        if self.welcome_bot().is_some() {
            return View::Chat;
        }
        if self.store.terminals.lit(NEW_TASK_ROW).is_some() {
            return View::Terminal;
        }
        match self.view_of(NEW_TASK_ROW) {
            View::Browser => View::Browser,
            _ => View::Chat,
        }
    }
}

#[cfg(test)]
mod tests {
    use dray_core::store::SessionStatus;
    use serde_json::json;
    use ui_store::Load;
    use ui_store::fixture::{event_json, session_json};

    use super::*;
    use crate::Work;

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
        app.answers(&[("get_session_by_id", snapshot)]);
        app.chats(|store| store.ensure_loaded("s", true));
    }

    fn asks(app: &App) -> Vec<String> {
        let transcript = app.transcript("s").expect("an open chat");
        transcript.asks.iter().map(|a| a.id.clone()).collect()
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
        assert!(app.welcome_bot().is_none(), "it has nothing to say");
        app.store.bots[0].greeting = vec!["Hi!".into()];
        assert!(app.welcome_bot().is_some());
        app.set_view(NEW_TASK_ROW, View::Browser);
        assert_eq!(app.new_task_view(), View::Chat, "a greeting's page has no tabs");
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

    /// Hears every failed call.
    struct Ear;

    #[derive(Default)]
    struct Heard(Vec<(String, Value, String)>);

    impl Part for Ear {
        fn id(&self) -> &'static str {
            "ear"
        }

        fn call_failed(&self, call: &FailedCall, app: &mut App) {
            let heard = (call.cmd.into(), call.args.clone(), error_text(call.error));
            app.part_mut::<Heard>().0.push(heard);
        }

        fn answer(&self, cmd: &str, _: &Value, _: &mut App) -> Option<Work> {
            let reply = match cmd {
                "network_hint" => Ok(Value::Null),
                "paste_attachments" => Err("the disk is full".into()),
                _ => return None,
            };
            Some(Box::new(move || reply))
        }
    }

    #[test]
    fn every_part_hears_a_call_the_app_answers_fail_before_its_caller_does() {
        let mut app = App::with_parts(&[&Ear]);
        app.call("network_hint", json!({}), |_, _, _| {});
        assert!(app.part::<Heard>().is_none());

        app.call("paste_attachments", json!({ "paths": [] }), |app, reply, _| {
            assert!(reply.is_err());
            assert_eq!(app.part::<Heard>().unwrap().0.len(), 1);
        });
        let heard = (
            "paste_attachments".into(),
            json!({ "paths": [] }),
            "the disk is full".into(),
        );
        assert_eq!(app.part::<Heard>().unwrap().0, [heard]);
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
        let done = json!({ "sessionId": id, "status": "completed" });
        app.chats(|store| store.event("session_status", &done));
        (app, id)
    }

    fn read(focused: bool, page: Page) -> bool {
        let (app, id) = finished(focused, page);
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
        assert_eq!(app.store.status_of(&id), SessionStatus::Completed);
        app.store.sessions[0].hidden = true;
        let done = json!({ "sessionId": id, "status": "completed" });
        app.chats(|store| store.event("session_status", &done));
        assert_eq!(app.store.status_of(&id), SessionStatus::Idle);
    }
}
