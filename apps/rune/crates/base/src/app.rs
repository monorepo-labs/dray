use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dray_core::bots::Bot;
use dray_core::harness::Harness;
use dray_core::issues::IssueRef;
use dray_core::store::{SessionIndexItem, SessionStatus};
use rune::{App as Host, AppHandle, El, KeyEvent, Tx, el};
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
use crate::batch::Batch;
use crate::chats::{Follow, News, Timers};
use crate::digits::Jump;
use crate::field_menu::{self, FieldMenu};
use crate::hover::Hover;
use crate::keys::{Bound, quits};
use crate::listener::{Heard, Listener};
use crate::machines::Saving;
use crate::pieces::Pieces;
use crate::reach::Reach;
use crate::{
    Action, Cover, FailedCall, OpenRuns, Page, PanelTab, Panes, Part, Place, Prefs, Press, Report, TabFacts, View,
};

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
    /// The sidebar is asked for the settled list in place of the live one.
    /// `sidebar` keeps it.
    pub settled: bool,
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

/// The page on screen as the last handlers ended, and the menu open over it.
#[derive(Default)]
struct Turned {
    page: Page,
    settings: Option<&'static str>,
    session: Option<String>,
    menu: Option<String>,
}

/// Everything that says what is on screen. A change of any of it is a new place.
#[derive(Clone, PartialEq)]
struct Whereabouts {
    nav: Nav,
    /// The sidebar shut, the panel's side, and the project and space it lists.
    prefs: [Option<Value>; 4],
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
    /// What Rune settled on drawing the window with, `None` while it is still choosing.
    pub tier: Option<rune::RenderTier>,
    /// This one frame is drawn by the CPU, which can show no surface of the GPU's.
    pub cpu_frame: bool,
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
            tier: None,
            cpu_frame: false,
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
    /// The routines of the bot whose chat is on screen, by id: which of them
    /// [`Action::OpenRoutine`] can open. `bot-panel` keeps it.
    pub routines: Vec<String>,
    /// The rows wearing a jump digit while its modifier is held, in digit order.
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
    /// What waits for chats off screen. `None` in a snapshot.
    pub(crate) batch: Option<Arc<Batch>>,
    pub(crate) pieces: Pieces,
    pub(crate) saving: Saving,
    /// What held flags are drawn over, by session.
    pub(crate) under: HashMap<String, crate::held::Under>,
    handle: Option<AppHandle<App>>,
    pub(crate) looks: Looks,
    layer: RefCell<Layer>,
    pub(crate) field_menu: Option<FieldMenu>,
    pub(crate) focused: Option<bool>,
    pub(crate) bound: Bound,
    pub(crate) jump: Jump,
    /// The selection the parts were last told of.
    told: Option<String>,
    turned: Turned,
    landed: Option<Whereabouts>,
    /// Counts the reader's moves to a task or a new one, notices included, so
    /// one still being looked up gives way to whatever came after it.
    pub(crate) moves: u64,
    /// Counts reloads, so an answer to a call made before one is dropped.
    pub(crate) life: u64,
    /// Drawing failed, and only the crash screen is up.
    pub(crate) crashed: bool,
    /// The quit question is on screen, unanswered.
    pub quit_asked: bool,
    /// The window is hidden or minimised.
    away: bool,
    /// Other windows cover this one whole.
    buried: bool,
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
            routines: Vec::new(),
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
            batch: None,
            pieces: Pieces::default(),
            saving: Saving::default(),
            under: HashMap::new(),
            handle: None,
            looks: Looks::new(Palette::Default, false),
            layer: RefCell::default(),
            field_menu: None,
            focused: None,
            bound: Bound::default(),
            jump: Jump::default(),
            told: None,
            turned: Turned::default(),
            landed: None,
            moves: 0,
            life: 0,
            crashed: false,
            quit_asked: false,
            away: false,
            buried: false,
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
        let mut app = App::saved(parts, Prefs::default());
        app.init_parts();
        app
    }

    /// As the reader left it: `parts` over their preferences, not started yet.
    pub(crate) fn saved(parts: &'static [&'static dyn Part], mut prefs: Prefs) -> App {
        App {
            bound: Bound::load(&mut prefs),
            looks: Looks::new(Palette::coerce(prefs.str(Palette::KEY)), false),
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
            pieces: Pieces::live(),
            now: time::now_millis(),
            ..App::saved(parts, prefs)
        };
        if app.feed_on() {
            app.nav.page = Page::Feed;
        }
        // What lies behind a window is only ever seen through on a Mac.
        app.looks = Looks::new(app.look().palette, cfg!(target_os = "macos"));
        app.restore_picks();
        app.store.order_projects(app.prefs.list(project::ORDER_KEY));
        let (pictures, signals, failures) = (handle.clone(), handle.clone(), handle);
        let batch = Batch::new(move |all| {
            // Each on its own: one that panics must not cost the rest.
            for signal in all {
                signals.update_if(move |app, tx| {
                    let mut seen = false;
                    app.of(life, |app| seen = app.signal(signal, tx));
                    seen
                });
            }
        });
        app.batch = Some(batch.clone());
        app.wire = Wire::attach(move |signal| batch.hear(signal));
        // Ahead of the slower things below, so the first hello has it: a second
        // one costs a connection, and until it lands agents' pages open elsewhere.
        app.host(parts.iter().any(|p| p.browses()));
        app.net = Some(Net::start(&app.wire));
        app.wire.on_failure(move |cmd, args, server, error| {
            let (cmd, args, server, error) = (cmd.to_string(), args.clone(), server.to_string(), error.clone());
            failures.update(move |app, _| app.of(life, |app| app.call_failed(&cmd, &args, &server, &error)));
        });
        app.cloud = Reach::cloud(&app.wire, app.handle.clone(), Runner::live(), &app.prefs);
        ui_icons::on_picture(move || pictures.update(|_, _| {}));
        app.start_machines();
        app.init_parts();
        crate::holiday::check(&mut app);
        app
    }

    /// Starts over, as reloading the page does in React: a new connection, and
    /// nothing kept but the preferences and what the window says of itself.
    pub(crate) fn reload(&mut self) {
        let (parts, window, life) = (self.parts, self.window.get(), self.life + 1);
        let (away, buried) = (self.away, self.buried);
        // Not taken: a part that fails to start must not cost the reader these.
        let prefs = self.prefs.clone();
        let mut app = match self.handle.clone() {
            Some(handle) => App::live(parts, prefs, handle, life),
            None => {
                let mut app = App {
                    life,
                    ..App::saved(parts, prefs)
                };
                app.init_parts();
                app
            }
        };
        parts.iter().for_each(|p| p.reloaded(self, &mut app));
        *self = app;
        self.window.set(window);
        (self.away, self.buried) = (away, buried);
    }

    /// Runs `f` unless the app has been reloaded since `life`.
    pub(crate) fn of(&mut self, life: u64, f: impl FnOnce(&mut App)) {
        if self.life == life {
            f(self);
        }
    }

    pub(crate) fn quit(&mut self) {
        for part in self.parts {
            part.quit(self);
        }
    }

    pub(crate) fn init_parts(&mut self) {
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
        transcript.begins_inside = chat.begins_inside();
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

    /// The parts whose full-window page is up, bottom first. A veil is the app's
    /// own, so any other page hides it with the rest.
    fn covers(&self) -> impl DoubleEndedIterator<Item = &'static dyn Part> {
        let top = self.cover();
        let up = move |p: &&dyn Part| p.cover(self).is_some_and(|c| c > Cover::Veil || Some(c) == top);
        self.parts.iter().copied().filter(up)
    }

    fn top_cover(&self) -> Option<&'static dyn Part> {
        self.covers().next_back()
    }

    /// The id of the part whose full-window page is on top.
    pub fn covered_by(&self) -> Option<&'static str> {
        self.top_cover().map(|p| p.id())
    }

    /// What the full-window pages leave of the app: the least that any of them does.
    /// Under `Instead` a quit asks nothing, the dialog being the app's (`useQuitAtOnce`).
    pub fn cover(&self) -> Option<Cover> {
        self.parts.iter().filter_map(|p| p.cover(self)).max()
    }

    /// The pages of every part that has the window, bottom first. Only the top
    /// one takes input, and only what it floats is left in the layer.
    pub(crate) fn draw_covers(&self) -> Vec<El> {
        let top = self.covered_by();
        self.covers()
            .filter_map(|p| {
                self.take_layer();
                Some((p.id(), p.draw(Place::Cover, self)?))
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
                    self.moves += 1;
                    // Left named, the task would open again behind the next page.
                    self.leave_session();
                }
                // Asked for with no task open, it starts over all the same.
                if page.is_new() && page != Page::Feed && self.store.selected().is_none() {
                    self.chats(Store::new_task);
                }
            }
            Action::OpenNotice(id) => self.open_notice(&id, tx),
            Action::Notice(why) => self.store.say(why),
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
                        self.moves += 1;
                        self.nav.page = Page::NewTask;
                        self.leave_session();
                        self.chats(|store| store.new_bot_chat(&id));
                        self.nav.new_bot = Some(id);
                    }
                    None => log::debug!("no bot {id}"),
                }
            }
            Action::Typed(_) | Action::Sent { .. } | Action::Answered { .. } | Action::FeedTurned(_) => {}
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
        let (parts, life) = (self.parts, self.life);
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
                    app.of(life, |app| {
                        app.take_pieces(tx);
                        land(app, reply, tx);
                        app.tell(tx);
                    })
                })
            });
            std::thread::spawn(move || done(work()));
            return call;
        }
        match self.handle.clone() {
            Some(handle) => self.wire.call_to(server, cmd, args, move |reply| {
                handle.update(move |app, tx| {
                    app.of(life, |app| {
                        app.take_pieces(tx);
                        land(app, reply, tx);
                        app.tell(tx);
                    })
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

    /// [`App::call`] for a write whose reply says nothing. A failure is said over
    /// the composer, unless the reader has moved on (`failUnlessLeft`).
    pub fn send(&mut self, cmd: &'static str, args: Value) {
        let here = self.store.here();
        self.call(cmd, args, move |app, reply, _| {
            if let Err(e) = reply {
                log::warn!("{cmd}: {}", error_text(&e));
                app.store.fail(here, error_text(&e));
            }
        });
    }

    /// Takes a question off every device's "Waiting on you" card.
    pub fn dismiss_question(&mut self, session: &str, id: &str) {
        self.store.questions.dismiss(session, id);
        let args = json!({ "sessionId": session, "id": id });
        self.call("dismiss_question", args, |_, reply, _| {
            if let Err(e) = reply {
                log::warn!("dismiss_question: {}", error_text(&e));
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
        let (runner, life) = (self.cloud.runner().clone(), self.life);
        match self.handle.clone() {
            Some(handle) => runner.spawn(async move {
                let out = work.await;
                handle.update(move |app, tx| app.of(life, |app| land(app, out, tx)));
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
        let life = self.life;
        let run = move || handle.update(move |app, tx| app.of(life, |app| f(app, tx)));
        let timer = rune::task::spawn_after("after", delay, run);
        if let Err(e) = timer {
            log::warn!("could not set a timer: {e}");
        }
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
        // Another pane of the chat on screen is up already, and a page over a chat
        // only covers it.
        let up = self.nav.session.as_deref() == Some(id) || self.nav.view == View::Chat && self.store.on_screen(id);
        let here = !self.nav.page.is_new() && up;
        self.nav.visit += u64::from(!here);
        self.moves += 1;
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

    /// How many times the reader has gone to a task or a new one since launch.
    pub fn moves(&self) -> u64 {
        self.moves
    }

    /// The selected task, or `None` on the new-task page.
    pub fn selected(&self) -> Option<&str> {
        self.nav.session.as_deref().filter(|_| !self.nav.page.is_new())
    }

    /// Opens what a notice names. A hidden task draws its cards beside its
    /// parent, so that opens instead, where it still exists.
    fn open_notice(&mut self, id: &str, tx: &mut Tx) {
        let since = self.leave_page();
        let id = id.to_string();
        self.index_item(&id.clone(), tx, move |app, found, tx| {
            let up = match &found {
                Ok(Some(i)) if i.hidden => i.adopted_by.clone().or(i.parent_session_id.clone()),
                _ => None,
            };
            let Some(up) = up else {
                return app.land_notice(since, &id, None, found, tx);
            };
            app.index_item(&up.clone(), tx, move |app, parent, tx| match parent {
                Ok(Some(_)) => app.land_notice(since, &up, None, parent, tx),
                _ => app.land_notice(since, &id, None, found, tx),
            });
        });
    }

    /// The click is what leaves the page it was made on. Its answer lands under
    /// whatever has been opened since.
    fn leave_page(&mut self) -> Since {
        self.nav.settings = None;
        if !matches!(self.nav.page, Page::Task | Page::NewTask | Page::Feed) {
            self.nav.page = match self.nav.session {
                Some(_) => Page::Task,
                None => Page::NewTask,
            };
        }
        self.moves += 1;
        self.place()
    }

    /// Opens a session named outside the list, hidden or not, and has the project
    /// filter follow it there, with its panel on `tab`. What the ready-to-merge card does.
    pub fn open_following(&mut self, id: &str, tab: Option<PanelTab>, tx: &mut Tx) {
        let since = self.leave_page();
        let id = id.to_string();
        self.index_item(&id.clone(), tx, move |app, found, tx| {
            app.land_notice(since, &id, tab, found, tx)
        });
    }

    fn land_notice(&mut self, since: Since, id: &str, tab: Option<PanelTab>, found: Found, tx: &mut Tx) {
        if self.place() != since {
            return;
        }
        match found {
            Ok(None) => return self.store.say("Session not found."),
            Ok(Some(item)) => self.act(Action::Follow(item.project_path), tx),
            // Opened anyway: its own read says what is wrong.
            Err(_) => {}
        }
        let (page, settings) = (self.nav.page, self.nav.settings);
        self.act(Action::Open(id.into()), tx);
        // Not before: a panel's tab is kept by whichever task is open.
        if tab.is_some() {
            self.act(Action::Panel(tab), tx);
        }
        self.nav.settings = settings;
        if !matches!(page, Page::Task | Page::NewTask | Page::Feed) {
            self.nav.page = page;
        }
    }

    /// What must not have changed for a notice's answer to still be wanted.
    fn place(&self) -> Since {
        let pick = |key| self.prefs.str(key).map(str::to_string);
        (self.moves, pick("ade.projectFilter"), pick("ade.space"))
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

    /// Tells the parts what the last handlers changed, once they have all run.
    /// True where a part changed something to draw.
    pub(crate) fn settle(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let numbered = self.tick_jump(clock);
        let turned = self.shut_left_menu(tx);
        let moved = self.told.as_deref() != self.selected();
        if moved {
            self.told = self.selected().map(str::to_string);
            let parts = self.parts;
            parts.iter().for_each(|p| p.moved(self, tx));
        }
        let drawn = self.frame(clock, tx) | self.poll(clock, tx) | numbered | moved | turned;
        self.arrive(tx);
        drawn
    }

    /// Has the first frame of a new place be its last one: nothing in it moves from
    /// where the place before left off, and nothing still running is carried over.
    fn arrive(&mut self, tx: &mut Tx) {
        const PREFS: [&str; 4] = [
            "ade.sidebarCollapsed",
            "ade.panelSide",
            "ade.projectFilter",
            "ade.space",
        ];
        let mut nav = self.nav.clone();
        // A dialog over the page it was asked from, and it zooms in as one.
        nav.page = nav.main();
        // The dots' own room, measured once they are drawn.
        nav.panel_foot = 0.0;
        let here = Whereabouts {
            nav,
            prefs: PREFS.map(|key| self.prefs.get(key).cloned()),
        };
        if self.landed.as_ref() == Some(&here) {
            return;
        }
        if self.landed.replace(here).is_some() {
            tx.settle_keep_scroll();
        }
    }

    /// Shuts a menu whose page has gone, whatever changed the page. One opened
    /// with the change belongs to the new page and stays.
    fn shut_left_menu(&mut self, tx: &mut Tx) -> bool {
        let here = Turned {
            page: self.nav.page,
            settings: self.nav.settings,
            session: self.selected().map(str::to_string),
            menu: self.menu.as_ref().map(|m| m.id.clone()),
        };
        let was = std::mem::replace(&mut self.turned, here);
        let same_page =
            (was.page, was.settings, &was.session) == (self.turned.page, self.turned.settings, &self.turned.session);
        let left = !same_page && was.menu.is_some() && was.menu == self.turned.menu;
        if left {
            self.menu = None;
            self.turned.menu = None;
        }
        let field = !same_page && self.field_menu.is_some();
        if field {
            crate::field_menu::answer(self, None, tx);
        }
        left || field
    }

    /// Whether something covers the shell. Its shortcuts would act on what the
    /// reader cannot see, so only those of the app as a whole still answer.
    pub fn covered(&self) -> bool {
        self.nav.settings_open() || self.cover().is_some()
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

    /// The chat of an event that only its own transcript draws, and whether the log
    /// holds it too.
    pub(crate) fn of_a_chat<'a>(name: &str, payload: &'a Value) -> Option<(&'a str, bool)> {
        let logged = match payload["payload"]["type"].as_str()? {
            "delta" | "usage_update" | "model_request_started" => false,
            "assistant_text" | "reasoning" | "tool_call_started" | "tool_call_completed" | "routine_outcome" => true,
            _ => return None,
        };
        let id = payload["sessionId"].as_str()?;
        (name == "agent_event").then_some((id, logged))
    }

    /// Takes in what the wire said. Whether the window has to draw again.
    pub(crate) fn signal(&mut self, signal: Signal, tx: &mut Tx) -> bool {
        let parts = self.parts;
        let mut seen = true;
        if !matches!(signal, Signal::Event(_)) {
            self.take_pieces(tx);
        }
        match signal {
            Signal::Up => {
                self.chats(Store::connected);
                self.cloud.connected();
                parts.iter().for_each(|p| p.connected(self));
                ui_machines::local_up(self);
            }
            Signal::Down(reason) => self.chats(|store| store.dropped(reason)),
            Signal::Event(event) => {
                let Some(Event { server, name, payload }) = self.hold_piece(event, tx) else {
                    return false;
                };
                // Tasks at work in the background send hundreds of these a second. One
                // for a chat not held can show nowhere, and would draw the whole window
                // again. Where nothing waits for it either, the log has it, and any copy.
                if let Some((id, logged)) = Self::of_a_chat(&name, &payload) {
                    if logged && self.store.passes_over(id) {
                        if self.store.follows(id) {
                            self.chats(|store| store.follow(&payload));
                        }
                        return false;
                    }
                    seen = self.store.chats.contains_key(id);
                }
                // This one may show nowhere; what waited before it does.
                seen |= self.take_pieces(tx);
                self.heard_from(&server, &name, payload, tx);
            }
        }
        self.tell(tx) | seen
    }

    /// The space that is up, or `None` for every project.
    pub fn space(&self) -> Option<&str> {
        let declared = self.prefs.list(space::SPACE_LIST_KEY);
        space::active(
            &self.store.projects,
            &self.store.bots,
            self.prefs.str(space::SPACE_KEY),
            &declared,
        )
    }

    /// Whether the space that is up shows `bot`.
    pub fn shows_bot(&self, bot: &Bot) -> bool {
        space::holds_own(space::of_bot(bot), self.space())
    }

    /// The bots of the space that is up, in the reader's order.
    pub fn bots_here(&self) -> Vec<&Bot> {
        let space = self.space();
        self.store
            .bots
            .iter()
            .filter(|b| space::holds_own(space::of_bot(b), space))
            .collect()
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

    /// Whether nobody can see the window: hidden, minimised, or covered whole.
    pub fn out_of_sight(&self) -> bool {
        self.away || self.buried
    }

    /// Takes in whether the window is up, and not hidden or minimised.
    pub(crate) fn shown(&mut self, shown: bool, tx: &mut Tx) {
        self.away = !shown;
        self.window_seen(tx);
    }

    /// Takes in whether other windows cover this one whole. Kept apart from
    /// [`App::shown`]: a window comes back up as covered as it was. Whether it can be
    /// seen now.
    pub fn buried(&mut self, buried: bool, tx: &mut Tx) -> bool {
        self.buried = buried;
        self.window_seen(tx)
    }

    fn window_seen(&mut self, tx: &mut Tx) -> bool {
        let seen = !self.out_of_sight();
        crate::holiday::check(self);
        ui_faces::hide(!seen, tx);
        self.see_open();
        self.act(Action::WindowShown(seen), tx);
        seen
    }

    /// Every part's turn before a frame. True where one changed what is drawn.
    pub(crate) fn frame(&mut self, clock: f64, tx: &mut Tx) -> bool {
        self.nav.under = self.nav.main();
        let split = self.split();
        // Not `any`: every part's clock runs, whichever asks for a redraw.
        let redraw = self.frame_parts(clock, tx);
        // The shell sizes the panes by the split on screen, which its own part finds out after it.
        redraw | (self.split() != split && self.frame_parts(clock, tx))
    }

    fn frame_parts(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let parts = self.parts;
        parts.iter().fold(false, |redraw, p| p.frame(clock, self, tx) | redraw)
    }

    fn split(&self) -> (Option<String>, f32, (f32, f32)) {
        (self.nav.group.clone(), self.panes.chat_floor, self.panes.share)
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

    /// A key going down, before any field has it. Shortcuts are read here, since
    /// a text field would keep ⌘⇧↑ for its own.
    pub(crate) fn capture(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if quits(self, key, tx) {
            // Settings' recorder may be asking for this very key.
            let recorded = self.nav.settings.is_some() && self.parts.iter().any(|p| p.key_first(key, self, tx));
            // Held down or pressed again, it would answer its own question. One
            // that isn't drawn has no other answer.
            let drawn = !self.crashed && self.cover() <= Some(Cover::Veil);
            if !recorded && !(self.quit_asked && drawn) && !tx.key_repeat() {
                tx.request_quit();
            }
            return true;
        }
        if self.crashed {
            return false;
        }
        if field_menu::key(self, key, tx) {
            return true;
        }
        // Under a full-window page only that page hears a key first.
        if let Some(top) = self.top_cover().filter(|_| self.cover() > Some(Cover::Veil)) {
            return top.key_first(key, self, tx);
        }
        let press = Press::of(key, tx);
        let parts = self.parts;
        if parts.iter().any(|p| p.keeps_key(key, tx)) {
            return false;
        }
        let under = self.cover().is_none();
        under && (self.digit(&press, tx) || parts.iter().any(|p| p.key_first(key, self, tx)))
            || (self.is_chord(&press) && self.offer_key(key, tx))
    }

    /// A key nothing focused took. A shortcut was offered on the way down.
    pub(crate) fn key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        // Taken even with no app to act on it: unhandled, macOS would leave full
        // screen on the one and shut the window on the other.
        let systems = |tx: &Tx| {
            let close = || rune::Chord::parse("mod+w").is_ok_and(|w| w.matches_tx(key, tx));
            cancels_window(key) || (cfg!(target_os = "macos") && close())
        };
        if self.crashed {
            return systems(tx);
        }
        if let Some(top) = self.top_cover() {
            // Held back from the app even where the page has no use for it. A
            // veil has the window's keyboard, so what reaches here is the system's.
            return top.key(key, self, tx) || self.cover() == Some(Cover::Over) || systems(tx);
        }
        if self.tip_escaped(key, tx) {
            return true;
        }
        let press = Press::of(key, tx);
        if !self.is_chord(&press) && self.offer_key(key, tx) {
            return true;
        }
        // Taken either way: unhandled, macOS would leave full screen on an Escape.
        self.last_key(key, tx) || cancels_window(key)
    }

    /// Offers a key nothing else had a use for to every part's
    /// [`key_last`](Part::key_last): for a field that keeps its keys to itself.
    pub fn last_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let parts = self.parts;
        self.tip_escaped(key, tx) || parts.iter().any(|p| p.key_last(key, self, tx))
    }

    /// Whether `key` was an Escape that shut the tooltip up, and is spent on it. A
    /// field that takes Escape asks first: it hears the key ahead of the tooltip.
    pub fn tip_escaped(&mut self, key: &KeyEvent, tx: &Tx) -> bool {
        key.key == rune::Key::Escape && self.tips.escape(tx.clock())
    }

    fn offer_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        let parts = self.parts;
        parts.iter().any(|p| p.key(key, self, tx)) || self.appearance_key(key, tx)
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
        self.folding().is_none() && self.sidebar_width() == Some(shell::SIDEBAR_RAIL)
    }

    /// While the sidebar folds to that strip or opens out of it: how strongly
    /// what the strip has no room for is drawn.
    pub fn folding(&self) -> Option<f32> {
        self.panes.sidebar.folding()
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

/// The reader's moves so far, the project filter and the space.
type Since = (u64, Option<String>, Option<String>);
type Found = Result<Option<SessionIndexItem>, Value>;

#[cfg(test)]
mod tests;
