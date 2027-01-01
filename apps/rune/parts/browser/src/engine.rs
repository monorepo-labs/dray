//! The engine behind the pages (`cef.rs`): every session's tabs over one
//! [`Pages`], which profile each opens on, and what a page says of itself.
//!
//! The rest of this crate knows it by the commands it answers and the events it
//! raises, as the React app knows Tauri's. Where the build has no engine none of
//! this is made, and those commands stay refused.
//!
//! It is held on the app until every part has started, and from then on is what
//! was lent to `browser-control`: see [`find`]. Agents who ask for a page before
//! Chromium is ready are told so, as in the Tauri app.

mod answer;
mod extend;
mod files;
#[allow(dead_code, clippy::all)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/cef/history.rs"]
mod history;
mod lend;
mod page;
#[allow(dead_code, clippy::all)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/browser/profiles.rs"]
mod profiles;
mod purge;
mod settled;
mod strip;

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use rune::{AppHandle, ClipboardContent, ClipboardImage, Tx, Waker};
use serde_json::{Value, json};
use ui_base::dray_core::store::home_override;
use ui_base::pages::{Done, Lent, Said, Size};
use ui_base::{App, Chromium, WindowFacts};
use ui_pages::browser_pane::policy::{self, Refusal};
use ui_pages::browser_pane::{BrowserHost, PageContextMenu};
use ui_pages::{Event, Pages};

use crate::calls::web;
use crate::{page_menu, prompts};
use strip::{Seen, Tab, TabInfo, Tabs};

pub use answer::{answer, close_session};
pub use extend::{close_popup, popup, popup_view};
pub use page::{has_keys, hold, view};
pub use purge::sweep;
pub use settled::{look as look_for_settled, look_at_all as look_for_all_settled};

/// Reports the colour at the top of the page, now and whenever it changes.
const BG_JS: &str = include_str!("engine/background.js");
const BG_PREFIX: &str = "__dray_bg__";

/// What a page is laid out at before any pane has measured itself.
const ROOM: Room = (900.0, 640.0, 1.0);
/// How often to look again while something is on its way.
const LOOK: Duration = Duration::from_secs(1);

/// Width and height in window points, and device pixels to each.
type Room = (f32, f32, f32);

/// The profiles' folder, which holds each one's history and each session's strip too.
fn browser_dir() -> PathBuf {
    DIR.get().cloned().unwrap_or_default()
}

/// Under the name `profiles.rs` reads it by.
pub mod headless {
    pub fn browser_dir() -> std::path::PathBuf {
        super::browser_dir()
    }
}

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Who gets the keyboard once a tab is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Focus {
    /// The page, picked by the reader.
    Page(i32),
    /// The page, only where the reader was typing in this other one.
    From(u64, i32),
}

/// A close a page may refuse.
struct Closing {
    /// The call that asked, answered once the page was told.
    call: u64,
    step: Step,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// The page was told, and may yet ask.
    Told,
    /// "Leave site?" is up.
    Asks,
    /// The reader answered Leave.
    Goes,
}

pub struct Engine {
    pages: Pages,
    handle: AppHandle<App>,
    /// A look at what changed is already on its way.
    due: Arc<AtomicBool>,
    /// The timer that looks again is running.
    timed: bool,
    tabs: Tabs,
    /// As last told, so a strip is sent only where what it draws moved.
    sent: HashMap<String, Vec<TabInfo>>,
    chromium: Option<Chromium>,
    profiles_moved: bool,
    waiting: HashMap<u64, Done>,
    said: Vec<Said>,
    /// The sessions where an extension was kept from filling a page, not told yet, and with false
    /// those whose page has gone since.
    unfilled: HashMap<String, bool>,
    /// The address each tab was last counted as visiting.
    visited: HashMap<i32, String>,
    /// How many elements show each tab: a split pane may hold a second.
    shown: HashMap<i32, usize>,
    /// The window can't be seen, so no page can be either.
    away: bool,
    rooms: HashMap<i32, Room>,
    room: Room,
    /// Tabs laid out at a size of an agent's.
    laid: HashMap<i32, Size>,
    held: HashMap<i32, page::Held>,
    closing: HashMap<i32, Closing>,
    /// What the closing tabs' pages and the reader did about it, not raised yet.
    leaving: Vec<(&'static str, Value)>,
    focus: Option<Focus>,
    /// When the timer for the next question to come alive runs out.
    prompt: Option<Instant>,
    purges: purge::Purges,
    /// The tab an extension's popup is up for.
    popup: Option<i32>,
    /// The sessions with a folder here at launch, until the lists say whose are gone.
    unswept: Vec<String>,
    active: settled::Active,
}

/// The engine until it is lent, which tells every part: some have not started
/// when it is made.
#[derive(Default)]
struct Kept(Option<Box<Engine>>);

/// The engine, wherever it is. `None` in a build without one.
fn find(app: &App) -> Option<&Engine> {
    if let Some(kept) = app.part::<Kept>().and_then(|k| k.0.as_deref()) {
        return Some(kept);
    }
    let lent: &dyn Any = app.part::<Lent>()?.0.as_deref()?;
    lent.downcast_ref()
}

fn find_mut(app: &mut App) -> Option<&mut Engine> {
    if app.part::<Kept>().is_some_and(|k| k.0.is_some()) {
        return app.part_mut::<Kept>().0.as_deref_mut();
    }
    let lent: &mut dyn Any = app.part_mut::<Lent>().0.as_deref_mut()?;
    lent.downcast_mut()
}

/// For handlers of what the engine drew, which it is there for.
fn engine(app: &mut App) -> &mut Engine {
    find_mut(app).expect("a page is drawn by its engine")
}

/// Makes the engine, where this build has one, and fetches Chromium quietly if
/// it is not on the disk yet.
pub fn start(app: &mut App) {
    let Some(handle) = app.handle().filter(|_| ui_pages::has_source()) else {
        return;
    };
    // Beside the Tauri app's `browser`, whose Chromium would fight over the profiles.
    let home = home_override().unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".dray"));
    let mut pages = Pages::new(&home.join("pages"));
    let _ = DIR.set(
        pages
            .profile_dir("x")
            .and_then(|d| Some(d.parent()?.into()))
            .unwrap_or_default(),
    );
    let due = Arc::new(AtomicBool::new(false));
    let paints = handle.clone();
    pages.set_waker(Arc::new(move || paints.wake()));
    pages.set_message_waker(waker(&handle, &due));
    pages.download_in_background();
    let mut tabs = Tabs::default();
    let unswept = saved();
    for session in &unswept {
        if let Some(strip) = history::read_strip(session) {
            tabs.restore(session, strip);
        }
    }
    // Before a page can open on one.
    let left = purge::left();
    let mut engine = Engine {
        pages,
        handle,
        due,
        timed: false,
        tabs,
        sent: HashMap::new(),
        chromium: None,
        profiles_moved: false,
        waiting: HashMap::new(),
        said: Vec::new(),
        unfilled: HashMap::new(),
        visited: HashMap::new(),
        shown: HashMap::new(),
        away: app.out_of_sight(),
        rooms: HashMap::new(),
        room: ROOM,
        laid: HashMap::new(),
        held: HashMap::new(),
        closing: HashMap::new(),
        leaving: Vec::new(),
        focus: None,
        prompt: None,
        purges: purge::Purges::default(),
        popup: None,
        unswept,
        active: settled::Active::default(),
    };
    left.iter().for_each(|folder| engine.purge(folder));
    engine.soon();
    app.part_mut::<Kept>().0 = Some(Box::new(engine));
}

/// The sessions with a folder on disk, for a strip, a profile or both.
fn saved() -> Vec<String> {
    let entries = std::fs::read_dir(browser_dir()).into_iter().flatten().flatten();
    let names = entries.filter_map(|e| e.file_name().into_string().ok());
    names.filter(|n| uuid::Uuid::parse_str(n).is_ok()).collect()
}

/// Lends the engine to `browser-control`, the first time.
pub fn lend(app: &mut App, tx: &mut Tx) {
    if let Some(engine) = app.part_mut::<Kept>().0.take() {
        app.lend_browser(engine, tx);
    }
}

/// Asks for one look at what changed, however often it is called before that.
fn waker(handle: &AppHandle<App>, due: &Arc<AtomicBool>) -> Waker {
    let (handle, due) = (handle.clone(), due.clone());
    Arc::new(move || {
        if !due.swap(true, Ordering::AcqRel) {
            handle.update_if(look);
        }
    })
}

/// What has to be written before the process ends.
pub fn quit(app: &mut App) {
    if let Some(engine) = find_mut(app) {
        engine.pages.quit();
        history::flush();
        files::finish();
    }
}

/// Tells the pages the window can be seen again, or no longer.
pub fn seen(app: &mut App, seen: bool) {
    if let Some(engine) = find_mut(app).filter(|e| e.away == seen) {
        engine.away = !seen;
        engine.show();
    }
}

/// Before each frame: what the pages are told of the window, and the next frame while one of them
/// moves. Rune rests between two pictures of a page, and waking takes it longer than a frame lasts:
/// a page at 60 a second showed 40, late.
pub fn frame(app: &mut App, tx: &mut Tx) {
    let (dark, seen, window) = (app.look().dark, !app.out_of_sight(), app.window.get());
    if let Some(engine) = find_mut(app) {
        engine.pages.host().set_color_scheme(dark);
        // The engine is started for it, whatever tab is on screen.
        tell_tier(engine, window);
        if seen && engine.pages.painting() {
            tx.wake_after(Duration::ZERO);
        }
        engine.leave_popup();
    }
}

/// Tells the pages how this frame is drawn. With no GPU to draw it, a page has to come as a plain
/// picture: Rune holds back a whole frame that has a GPU's surface in it, and the window looks
/// frozen on the last one.
fn tell_tier(engine: &Engine, window: WindowFacts) {
    engine.pages.host().set_render_tier(window.tier, window.cpu_frame);
}

/// Takes in what the engine said, and tells the app what moved. Answers whether
/// anything on screen did.
fn look(app: &mut App, tx: &mut Tx) -> bool {
    let covered = app.menu.is_some();
    let Some(engine) = find_mut(app) else { return false };
    engine.due.store(false, Ordering::Release);
    engine.poll();
    let mut moved = engine.pages.changed();
    let sessions = engine.tabs.moved();
    let mut strips = Vec::new();
    for session in &sessions {
        history::save_strip(session, engine.tabs.strip(session));
        let info = engine.tabs.info(session);
        if engine.sent.get(session) != Some(&info) {
            strips.push(json!({ "sessionId": session, "tabs": info }));
            engine.sent.insert(session.clone(), info);
        }
    }
    let said = std::mem::take(&mut engine.said);
    let unfilled = std::mem::take(&mut engine.unfilled);
    let status = engine.status();
    let chromium = (engine.chromium.as_ref() != Some(&status)).then(|| json!(status));
    let ready = matches!(status, Chromium::Ready { .. });
    engine.note_questions();
    let leaving = std::mem::take(&mut engine.leaving);
    let came = ready && !matches!(engine.chromium, Some(Chromium::Ready { .. }));
    engine.chromium = Some(status);
    let profiles = std::mem::take(&mut engine.profiles_moved).then(|| json!(profiles::read()));
    engine.tick();
    let asked = engine.asked();
    engine.pages.host().sync_hovered_cursor(tx, covered, |page| {
        let tab = engine.tabs.of_page(page);
        engine.pages.popup().is_some_and(|(popup, _)| popup == page)
            || tab.is_some_and(|id| engine.shown.contains_key(&id) && !asked.contains_key(&id.into()))
    });
    let menu = engine.menu();
    engine.popups_keyboard(tx);
    let focus = engine.focus.take();
    engine.copies(tx);
    if came {
        engine.wake_shown();
    }
    let next = engine.next();

    moved |= !strips.is_empty() || chromium.is_some() || profiles.is_some();
    // First, or a tab's strip would land in a pane still told there is no Chromium.
    if let Some(status) = chromium {
        app.emit("chromium_status", status, tx);
    }
    strips.into_iter().for_each(|tabs| app.emit("browser_tabs", tabs, tx));
    if let Some(profiles) = profiles {
        app.emit("browser_profiles", profiles, tx);
    }
    leaving.into_iter().for_each(|(name, of)| app.emit(name, of, tx));
    moved |= prompts::told(app, asked, tx);
    if let Some((asked, at)) = menu {
        page_menu::open(app, asked, at);
        moved = true;
    }
    for (session, kept) in unfilled {
        moved |= web(app).unfilled(session, kept);
    }
    lend(app, tx);
    said.into_iter().for_each(|said| app.browser_said(said, tx));
    if !sessions.is_empty() {
        app.browser_said(Said::Changed, tx);
    }
    if let Some(focus) = focus {
        give_keyboard(app, focus, tx);
    }
    if let Some(wait) = next {
        app.after(wait, |app, _| {
            if let Some(engine) = find_mut(app) {
                engine.timed = false;
                engine.soon();
            }
        });
    }
    moved
}

/// Never into a tab an agent films, or the reader's keys land in the film.
fn give_keyboard(app: &mut App, focus: Focus, tx: &mut Tx) {
    let (Focus::Page(id) | Focus::From(_, id)) = focus;
    let asks = web(app).prompts.contains_key(&i64::from(id));
    let Some((session, page)) = find(app).and_then(|e| {
        let tab = e.tabs.get(id)?;
        Some((tab.session.clone(), tab.page?))
    }) else {
        return;
    };
    let filmed = web(app).recorded(&session).is_some_and(|(tab, _)| tab == i64::from(id));
    let follows = match focus {
        Focus::From(from, _) => tx.focused() == Some(page::focus_key(from).as_str()),
        Focus::Page(_) => true,
    };
    if follows && !filmed && !(asks && prompts::focus(app, id.into(), tx)) {
        tx.focus_when_shown(page::focus_key(page), false);
    }
}

/// Whether a tab's page is on screen.
pub fn shows(app: &App, tab: i64) -> bool {
    let shown = |id| find(app).is_some_and(|e| e.shown.contains_key(&id));
    i32::try_from(tab).is_ok_and(shown)
}

/// Answers what the tab's page asked, which `say` tells the engine, and gives
/// the page its keys back.
pub fn reply(app: &mut App, tab: i64, say: impl FnOnce(&mut BrowserHost, u64) -> bool, tx: Option<&Tx>) {
    let back = tx.is_some_and(|tx| prompts::holds(tab, tx));
    let Some((engine, id)) = find_mut(app).zip(i32::try_from(tab).ok()) else {
        return;
    };
    if let Some(page) = engine.page_of(id) {
        say(engine.pages.host_mut(), page);
        if back {
            engine.focus = Some(Focus::Page(id));
        }
        engine.soon();
    }
}

/// The reader kept the tab: "Leave site?" was answered Cancel.
pub fn keep(app: &mut App, tab: i64) {
    if let Some((engine, id)) = find_mut(app).zip(i32::try_from(tab).ok()) {
        engine.keep(id);
    }
}

/// "Leave site?" was answered Leave.
pub fn leave(app: &mut App, tab: i64) {
    if let Some((engine, id)) = find_mut(app).zip(i32::try_from(tab).ok()) {
        engine.closing.entry(id).and_modify(|c| c.step = Step::Goes);
    }
}

/// Opens a link of a tab's page in a new one, behind it.
pub fn open_beside(app: &mut App, session: &str, tab: i64, url: &str) {
    let Some(engine) = find_mut(app) else { return };
    // A split pane's tab need not be the active one.
    let (opener, active) = (i32::try_from(tab).ok(), engine.tabs.active(session));
    match engine.make(session, url) {
        Ok(page) => {
            let id = engine.add(session.into(), page, url.into(), opener);
            engine.tabs.change(id, |t| t.readers = true);
            if let Some(active) = active {
                engine.tabs.activate(active);
            }
        }
        Err(e) => log::warn!("could not open {url}: {e}"),
    }
}

impl Engine {
    /// Has [`look`] run soon.
    fn soon(&self) {
        waker(&self.handle, &self.due)();
    }

    /// Runs `f` on the engine once `delay` has passed.
    fn later(&self, delay: Duration, f: impl FnOnce(&mut Engine) + Send + 'static) {
        let (handle, mut f) = (self.handle.clone(), Some(f));
        let timer = rune::task::spawn_after("browser", delay, move || {
            handle.update_if(move |app, _| {
                if let Some((f, engine)) = f.take().zip(find_mut(app)) {
                    f(engine);
                }
                false
            });
        });
        if let Err(e) = timer {
            log::warn!("could not set a timer: {e}");
        }
    }

    /// When to look again without being told to, if at all: a download that ends
    /// says nothing, and a call nobody answered is given up on by looking.
    fn next(&mut self) -> Option<Duration> {
        let waits = !matches!(self.chromium, Some(Chromium::Ready { .. }))
            || !self.waiting.is_empty()
            || self.tabs.all.iter().any(|t| t.loading);
        (waits && !std::mem::replace(&mut self.timed, true)).then_some(LOOK)
    }

    /// Brings to life the answers that have been up long enough, and looks again
    /// when the next one is.
    fn tick(&mut self) {
        let now = Instant::now();
        let (_, next) = self.pages.host_mut().tick_prompts(now);
        if next.is_some() && next != self.prompt {
            self.later(next.unwrap_or(now).saturating_duration_since(now), |engine| {
                engine.soon()
            });
        }
        self.prompt = next;
    }

    /// Chromium as the reader is told of it: one that is there and broken has failed.
    fn status(&self) -> Chromium {
        match self.pages.trouble() {
            Some(message) => Chromium::Failed { message },
            None => self.pages.chromium().clone(),
        }
    }

    fn poll(&mut self) {
        for event in self.pages.poll() {
            match event {
                Event::Opened {
                    tab,
                    opener,
                    background,
                } => self.popped_up(tab, opener, background),
                Event::Closed { tab } => {
                    if let Some(id) = self.tabs.of_page(tab) {
                        self.forget(id);
                        self.tabs.remove(id);
                    }
                }
                Event::Answered { call, reply } => {
                    let asked = self
                        .closing
                        .iter()
                        .find(|(_, c)| c.call == call && c.step == Step::Told);
                    if let Some(id) = asked.filter(|_| reply.is_err()).map(|(id, _)| *id) {
                        self.close(id);
                    }
                    if let Some(done) = self.waiting.remove(&call) {
                        done(reply);
                    }
                }
                Event::Wanted {
                    request,
                    profile,
                    url,
                    active,
                } => self.wanted(request, &profile, &url, active),
                Event::Raised { tab } => self.raised(tab),
                Event::Unfilled { tab } => {
                    let tab = self.tabs.of_page(tab).and_then(|id| self.tabs.get(id));
                    self.unfilled.extend(tab.map(|t| (t.session.clone(), true)));
                }
                Event::Broken { extension } => {
                    log::warn!("browser: the files of extension {extension} changed on the disk");
                    self.leaving.push(("browser_extensions_moved", Value::Null));
                }
                Event::Said { tab, method, params } => {
                    if let Some(id) = self.tabs.of_page(tab) {
                        self.hear(id, tab, &method, &params);
                    }
                }
            }
        }
        let live: Vec<(i32, u64)> = self.tabs.all.iter().filter_map(|t| Some((t.id, t.page?))).collect();
        for (id, page) in live {
            self.read(id, page);
        }
    }

    fn popped_up(&mut self, page: u64, opener: u64, behind: bool) {
        let from = self.tabs.of_page(opener).and_then(|id| self.tabs.get(id));
        let Some((session, opener)) = from.map(|t| (t.session.clone(), t.id)) else {
            return self.pages.close(page);
        };
        let url = self.pages.tab(page).map(|t| t.url.clone()).unwrap_or_default();
        let on = if behind { self.tabs.active(&session) } else { None };
        let id = self.add(session, page, url, (!behind).then_some(opener));
        // Opened behind the page on screen, which is the reader's own click or as good as.
        let readers = self.shown.contains_key(&opener);
        self.tabs.change(id, |t| t.readers = readers);
        if let Some(on) = on {
            self.tabs.activate(on);
        }
    }

    /// A tab for a page just made, which its session shows at once.
    fn add(&mut self, session: String, page: u64, url: String, opener: Option<i32>) -> i32 {
        self.spare(&session);
        let id = self.tabs.add(Tab {
            session,
            page: Some(page),
            url,
            loading: true,
            opener,
            ..Tab::default()
        });
        self.tabs.activate(id);
        self.fit(id);
        self.soon();
        id
    }

    fn read(&mut self, id: i32, page: u64) {
        let Some(now) = self.pages.tab(page) else { return };
        let seen = Seen {
            url: now.url.clone(),
            title: now.title.clone(),
            favicon: now.favicon.clone().unwrap_or_default(),
            loading: now.loading || now.has_engine_tab() && !now.engine_confirmed(),
            can_go_back: now.can_go_back,
            can_go_forward: now.can_go_forward,
            error: self.pages.error(page),
            crashed: self.pages.crashed(page),
            refused: now.refusal.clone(),
        };
        let (settled, url) = (!seen.loading, seen.url.clone());
        let ended = self.tabs.change(id, |t| {
            let was = (t.title.clone(), t.favicon.clone());
            let ended = t.read(seen);
            (ended, was != (t.title.clone(), t.favicon.clone()))
        });
        let Some((ended, described)) = ended else { return };
        // A move inside one document, and a first page, which lands before it can be heard.
        if settled && self.visited.get(&id) != Some(&url) {
            self.visit(id, &url);
        }
        if described && let Some(tab) = self.tabs.get(id) {
            let dir = profiles::dir_of(&tab.session);
            history::describe(&dir, &tab.url, Some(&tab.title), Some(&tab.favicon));
        }
        if ended && let Err(e) = self.pages.run_own(page, BG_JS) {
            log::debug!("browser tab {id}: {e}");
        }
    }

    fn visit(&mut self, id: i32, url: &str) {
        if let Some(tab) = self.tabs.get(id) {
            history::visit(&profiles::dir_of(&tab.session), url);
            self.visited.insert(id, url.into());
        }
    }

    /// One of Chromium's own `Page` and `Runtime` events.
    fn hear(&mut self, id: i32, page: u64, method: &str, params: &Value) {
        match method {
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
                self.tabs.change(id, Tab::commit);
                let tab = self.tabs.get(id).filter(|t| self.tabs.active(&t.session) == Some(id));
                self.unfilled.extend(tab.map(|t| (t.session.clone(), false)));
                let failed = params["frame"]["unreachableUrl"].as_str().filter(|u| !u.is_empty());
                let url = failed.or(params["frame"]["url"].as_str()).unwrap_or_default();
                let moved = params["frame"]["urlFragment"].as_str().unwrap_or_default();
                self.visit(id, &format!("{url}{moved}"));
                self.said.push(Said::Navigated(id));
            }
            "Runtime.consoleAPICalled" => {
                let words = params["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| match &a["value"] {
                        Value::String(s) => s.clone(),
                        Value::Null => a["description"].as_str().unwrap_or("undefined").into(),
                        v => v.to_string(),
                    });
                let text = words.collect::<Vec<_>>().join(" ");
                match text.strip_prefix(BG_PREFIX) {
                    Some(rgb) => {
                        let rgb = serde_json::from_str::<[u8; 3]>(rgb).ok();
                        let colour = rgb.map(|[r, g, b]| format!("rgb({r}, {g}, {b})"));
                        self.tabs.change(id, |t| t.background = colour);
                    }
                    None => {
                        let error = matches!(params["type"].as_str(), Some("error" | "assert"));
                        self.said.push(Said::Logged { tab: id, error, text });
                    }
                }
            }
            "Runtime.exceptionThrown" => {
                let text = thrown(&params["exceptionDetails"]);
                self.said.push(Said::Logged {
                    tab: id,
                    error: true,
                    text,
                });
            }
            // What Chromium says itself: a failed request, a refusal by CORS or a CSP.
            "Log.entryAdded" => {
                let entry = &params["entry"];
                self.said.push(Said::Logged {
                    tab: id,
                    error: entry["level"] == "error",
                    text: entry["text"].as_str().unwrap_or_default().into(),
                });
            }
            _ => log::trace!("browser tab {id}, page {page}: {method}"),
        }
    }

    /// Text a page copied, where the engine cannot reach the clipboard itself.
    fn copies(&mut self, tx: &mut Tx) {
        let host = self.pages.host_mut();
        let copied: Vec<_> = host.drain_copied_texts().collect();
        for c in copied {
            let (tab, cut, write) = (c.tab_id, c.cut_token, c.write_token);
            tx.copy_then(c.text, move |app: &mut App, done, _: &mut Tx| {
                let host = engine(app).pages.host_mut();
                if let Some(token) = cut.filter(|_| done.is_ok()) {
                    host.confirm_cut(tab, token);
                }
                if let Some(token) = write {
                    host.confirm_clipboard_write(tab, token, done.is_ok());
                }
            });
        }
        let copied: Vec<_> = host.drain_copied_images().collect();
        for png in copied {
            let image = png.and_then(|png| {
                let bytes = BASE64_STANDARD.decode(png).map_err(|e| e.to_string())?;
                ClipboardImage::from_png(bytes).ok_or_else(|| "not a PNG".into())
            });
            match image {
                Ok(image) => tx.copy_rich(ClipboardContent::default().with_image(image)),
                Err(e) => log::warn!("could not copy the image: {e}"),
            }
        }
        // The React app downloads nothing either.
        while let Some(save) = host.pop_download_save_request() {
            host.answer_download_save(save.tab_id, save.id, None);
        }
        host.drain_app_links().for_each(drop);
    }

    /// The menu a page on screen just asked for, and where in the window. Any
    /// other is let go of.
    fn menu(&mut self) -> Option<(page_menu::Asked, (f32, f32))> {
        let host = self.pages.host_mut();
        let mut asked: Vec<_> = host.drain_context_menus().collect();
        let last = asked.pop();
        for (page, of) in asked {
            host.run_context_menu_action(page, of.id, None);
        }
        let (page, of) = last?;
        let id = of.id;
        let menu = self.placed(page, of);
        if menu.is_none() {
            self.pages.host_mut().run_context_menu_action(page, id, None);
        }
        menu
    }

    fn placed(&self, page: u64, of: PageContextMenu) -> Option<(page_menu::Asked, (f32, f32))> {
        let tab = self.tabs.get(self.tabs.of_page(page)?)?;
        let drawn = self.pages.tab(page).filter(|_| self.shown.contains_key(&tab.id))?;
        let ((x, y), zoom) = (drawn.surface_origin, drawn.view_zoom.max(0.01));
        let at = (x + of.x as f32 / zoom, y + of.y as f32 / zoom);
        let asked = page_menu::Asked {
            tab: tab.id.into(),
            session: tab.session.clone(),
            back: tab.can_go_back,
            forward: tab.can_go_forward,
            ours: self.pages.host().uses_host_clipboard(),
            of,
        };
        Some((asked, at))
    }

    /// What each page is asking, by its tab.
    fn asked(&self) -> BTreeMap<i64, prompts::Asked> {
        let live = self.tabs.all.iter().filter_map(|t| Some((t, self.pages.tab(t.page?)?)));
        let asked = live.filter_map(|(t, page)| Some((i64::from(t.id), prompts::of(&page.prompts)?)));
        asked.collect()
    }

    // What the commands and the verbs both ask for.

    /// Loads `url` in `tab`, waking one that sleeps, or in a new active tab.
    fn load(&mut self, session: &str, url: &str, tab: Option<i32>) -> Result<i32, String> {
        // First, since the client only drops one, and the tab would name a page it never left for.
        refused(url)?;
        let Some(id) = tab else {
            let page = self.make(session, url)?;
            return Ok(self.add(session.into(), page, url.into(), None));
        };
        match self.tabs.get(id).ok_or("that tab isn't open")?.page {
            Some(page) => {
                self.pages.navigate(page, url)?;
                self.tabs.change(id, |t| t.ask(url));
            }
            None => {
                self.tabs.change(id, |t| t.url = url.into());
                self.wake(id)?;
            }
        }
        self.soon();
        Ok(id)
    }

    fn make(&mut self, session: &str, url: &str) -> Result<u64, String> {
        refused(url)?;
        let page = self.pages.open(&profiles::dir_of(session), url);
        page.map_err(|why| match self.pages.chromium() {
            Chromium::Ready { .. } => why,
            status => not_ready(status),
        })
    }

    /// Loads a sleeping tab's page again.
    fn wake(&mut self, id: i32) -> Result<(), String> {
        let Some(tab) = self.tabs.get(id).filter(|t| t.page.is_none()) else {
            return Ok(());
        };
        let (session, url) = (tab.session.clone(), tab.url.clone());
        let of_extension = tab.of_extension();
        let made = match of_extension {
            true => self.pages.open_for(&profiles::dir_of(&session), &url, 0),
            false => self.make(&session, if url.is_empty() { "about:blank" } else { &url }),
        };
        self.soon();
        let page = match made {
            Ok(page) => page,
            Err(why) => {
                self.tabs.change(id, |t| t.error = Some(why.clone()));
                return Err(why);
            }
        };
        self.spare(&session);
        self.tabs.change(id, |t| {
            t.woke(page);
            if of_extension {
                t.opens(&url);
            }
        });
        self.fit(id);
        self.show();
        Ok(())
    }

    /// The panes' tabs that wait for Chromium, once it is there.
    fn wake_shown(&mut self) {
        for id in self.shown.keys().copied().collect::<Vec<_>>() {
            if let Err(e) = self.wake(id) {
                log::warn!("browser tab {id}: {e}");
            }
        }
    }

    /// Closes a tab's page and keeps the tab.
    fn sleep(&mut self, id: i32) {
        if let Some(page) = self.tabs.change(id, Tab::slept).flatten() {
            self.keep(id);
            self.forget(id);
            self.pages.close(page);
            self.soon();
        }
    }

    /// Closes a tab unless its page asks the reader and they keep it. A page with
    /// another dialog up can't ask.
    fn ask_to_close(&mut self, id: i32) {
        if self.asks(id) {
            return;
        }
        let page = self.page_of(id);
        let busy = page.and_then(|p| self.pages.tab(p));
        let busy = busy.is_some_and(|t| t.prompts.has_blocking_modal());
        let call = page
            .filter(|_| !busy)
            .map(|p| self.pages.cdp(p, "Page.close", json!({})));
        let Some(Ok(call)) = call else { return self.close(id) };
        self.closing.insert(id, Closing { call, step: Step::Told });
        self.soon();
    }

    /// Whether a page's own question is up, whatever raised it.
    fn dialog_up(&self, id: i32) -> bool {
        let page = self.page_of(id).and_then(|p| self.pages.tab(p));
        page.is_some_and(|p| p.prompts.dialog.open().is_some())
    }

    /// Whether a closing tab waits on the reader.
    fn asks(&self, id: i32) -> bool {
        self.closing.get(&id).is_some_and(|c| c.step == Step::Asks)
    }

    /// Tells of each closing tab whose page has just asked, and of each whose
    /// question went unanswered, with its page or the engine.
    fn note_questions(&mut self) {
        let up = |id: i32| {
            let page = self.page_of(id).and_then(|p| self.pages.tab(p));
            page.and_then(|p| prompts::of(&p.prompts))
                .is_some_and(|a| a.ask.leaves())
        };
        let now: Vec<(i32, Step, bool)> = self.closing.iter().map(|(id, c)| (*id, c.step, up(*id))).collect();
        for (id, step, up) in now {
            match (step, up) {
                (Step::Told, true) => {
                    self.closing.entry(id).and_modify(|c| c.step = Step::Asks);
                    self.tell_leaving("browser_asks", id);
                }
                (Step::Asks, false) => self.keep(id),
                _ => {}
            }
        }
    }

    /// The tab stays open.
    fn keep(&mut self, id: i32) {
        if self.closing.remove(&id).is_some() {
            self.tell_leaving("browser_kept", id);
        }
    }

    fn tell_leaving(&mut self, name: &'static str, id: i32) {
        let Some(session) = self.tabs.get(id).map(|t| t.session.clone()) else {
            return;
        };
        self.tabs.touch(&session);
        self.leaving.push((name, json!({ "sessionId": session, "tab": id })));
        self.soon();
    }

    fn close(&mut self, id: i32) {
        if let Some(tab) = self.tabs.remove(id) {
            self.forget(id);
            tab.page.into_iter().for_each(|page| self.pages.close(page));
            self.soon();
        }
    }

    /// What was kept for a page that is gone.
    fn forget(&mut self, id: i32) {
        self.visited.remove(&id);
        self.laid.remove(&id);
        self.held.remove(&id);
        self.closing.remove(&id);
    }

    fn page_of(&self, id: i32) -> Option<u64> {
        self.tabs.get(id)?.page
    }

    fn go(&mut self, id: i32, verb: &str) {
        let Some(page) = self.page_of(id) else { return };
        match verb {
            "back" => self.pages.host_mut().back(page),
            "forward" => self.pages.host_mut().forward(page),
            "stop" => self.pages.host_mut().stop(page),
            _ => self.pages.reload(page, verb == "hard_reload"),
        }
        self.soon();
    }

    /// Moves the sessions a change of profile moved: their pages are of another
    /// profile, so each is closed and the ones on screen made again. A filmed one
    /// is left alone, or the film would lose its page.
    fn reprofile(&mut self, (before, after): &profiles::Change, filmed: &[i32]) {
        let moved = |t: &&Tab| t.page.is_some() && before.dir_of(&t.session) != after.dir_of(&t.session);
        let ids: Vec<i32> = self.tabs.all.iter().filter(moved).map(|t| t.id).collect();
        for id in ids.into_iter().filter(|id| !filmed.contains(id)) {
            // Kept, it would stay on the old profile.
            if self.closing.contains_key(&id) {
                self.close(id);
                continue;
            }
            self.sleep(id);
            if self.shown.contains_key(&id) {
                let _ = self.wake(id);
            }
        }
    }
}

/// What an uncaught exception says. Anything can be thrown, and only an object
/// comes described.
fn thrown(details: &Value) -> String {
    let exception = &details["exception"];
    let said = match (&exception["description"], &exception["value"]) {
        (Value::String(said), _) | (_, Value::String(said)) => Some(said.clone()),
        (_, Value::Null) => None,
        (_, value) => Some(value.to_string()),
    };
    let said = said.or_else(|| details["text"].as_str().map(String::from));
    said.unwrap_or_else(|| "uncaught exception".into())
}

/// Says no to an address OpenCode's client takes nowhere. The React app loads them all.
fn refused(url: &str) -> Result<(), String> {
    let why = match policy::refusal(url, &[]) {
        None => return Ok(()),
        Some(Refusal::Credentials) => "Addresses with a user name or password in them can't be opened here.",
        Some(_) => "Only http and https addresses can be opened here.",
    };
    Err(why.into())
}

/// Why no page can open (`chromium.rs`).
fn not_ready(status: &Chromium) -> String {
    match status {
        Chromium::Downloading { .. } => format!("Chromium is still downloading ({}%)", status.percent()),
        Chromium::Extracting => "Chromium is still downloading (unpacking)".into(),
        Chromium::Failed { message } => {
            format!("Chromium could not be downloaded: {message}. Retry it from Settings.")
        }
        Chromium::Absent => "Chromium isn't downloaded. Download it from Settings › Integrations.".into(),
        Chromium::Ready { .. } => "Chromium could not start".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_that_goes_nowhere_is_refused_in_words() {
        for url in [
            "http://localhost:3000/",
            "https://a.test/?q=a@b",
            "about:blank",
            "localhost:3000",
        ] {
            assert_eq!(refused(url), Ok(()), "{url}");
        }
        for url in [
            "file:///x.html",
            "data:text/html,hi",
            "blob:http://a.test/1",
            "javascript:1",
            "chrome://gpu",
            "view-source:http://a.test/",
        ] {
            assert!(refused(url).is_err_and(|e| e.contains("http and https")), "{url}");
        }
        for url in ["https://user:pass@staging.site", "http://user@a.test/"] {
            assert!(refused(url).is_err_and(|e| e.contains("password")), "{url}");
        }
    }

    #[test]
    fn anything_thrown_says_what_it_is() {
        let said = |exception| thrown(&json!({ "text": "Uncaught (in promise)", "exception": exception }));
        assert_eq!(
            said(json!({ "description": "Error: no\n    at a.js:1" })),
            "Error: no\n    at a.js:1"
        );
        assert_eq!(
            said(json!({ "type": "string", "value": "token expired" })),
            "token expired"
        );
        assert_eq!(said(json!({ "type": "number", "value": 7, "description": "7" })), "7");
        assert_eq!(said(json!({ "type": "undefined" })), "Uncaught (in promise)");
        assert_eq!(thrown(&json!({})), "uncaught exception");
    }
}
