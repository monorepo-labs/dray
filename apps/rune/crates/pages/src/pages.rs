//! Dray's browser tabs, over one [`BrowserHost`].

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

use browser_pane::protocol::HostMsg;
use browser_pane::{
    BrowserHost, BrowserTab, ContextKind, EngineStatus, ExtensionLifecycleEvent, Fault, PopupPlacement, RestoredTab,
    StartupExtensionSpec, installer, set_page_reload_resolver, set_page_zoom_resolver,
};
use rune::dirs::AppDirs;
use rune::{El, KeyEvent, Mods, Tx, Waker, el};
use serde_json::{Value, json};
#[cfg(windows)]
use uds_windows::UnixStream;
use ui_base::Chromium;

use crate::chromium::{broken, from_engine};
use crate::extensions::Extensions;
use crate::keys::{self, BrowserKey};

/// The profile every task shares unless it says otherwise.
pub const SHARED_PROFILE: &str = "default";

/// `ContextKind::Preview { workspace, grant }` as our engine reads them (`engine/src/dray.rs`): a
/// profile's folder, and whether the tab is for a pop-up or for an extension.
const PROFILE: &str = "dray-profile:";
const PLAIN: &str = "dray";
const POPUP: &str = "dray-popup:";
/// Then the request of the extension's it answers, or 0, and the address.
const EXTENSION: &str = "dray-ext:";

/// Page calls OpenCode refuses and our engine takes in an envelope instead.
const PASSED: [&str; 5] = [
    "Emulation.setDeviceMetricsOverride",
    "Emulation.clearDeviceMetricsOverride",
    "Input.dispatchKeyEvent",
    "Page.close",
    "Runtime.evaluate",
];

/// What the engine says as an extension fills a page, and as that page has moved on.
const FILLED: &str = "Dray.filled";

/// How long a page has to answer, as today's automation gives it.
const ANSWER_WAIT: Duration = Duration::from_secs(30);
/// How long the engine has to say whose it is before it is asked again.
const HELLO_WAIT: Duration = Duration::from_secs(3);
/// How often to look for an engine the quiet download may have put there.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// What a deleted profile is renamed to until it is gone. No profile's own name has a dot.
const DISCARDED: &str = ".discarded-";
/// Twenty seconds of trying: an engine lives fifteen past its last tab.
const DELETE_TRIES: u32 = 40;
const DELETE_AGAIN: Duration = Duration::from_millis(500);

/// The client's zoom steps either side of 100%, which Ctrl+wheel and a pinch still go by.
const PRESETS_UP: [f64; 9] = [1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];
const PRESETS_DOWN: [f64; 7] = [0.9, 0.8, 0.75, 0.67, 0.5, 0.33, 0.25];

/// The key of the element that shows an extension's popup.
pub const POPUP_KEY: &str = "extension-popup";

const NO_TAB: &str = "that tab isn't open";
const ASLEEP: &str = "that tab's page isn't loaded";
const TAB_GONE: &str = "the tab closed before it answered";
const ENGINE_GONE: &str = "the browser stopped before it answered";
const NO_ANSWER: &str = "Chromium did not answer";
const CRASHED: &str = "the page crashed";
const NOT_PUBLISHED: &str = "this build has no browser engine";
const NOT_OURS: &str = "the browser engine isn't Dray's build";

/// What [`Pages::poll`] found.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A page opened a tab, already open beside it. `background` for a link that opens behind.
    Opened { tab: u64, opener: u64, background: bool },
    /// A tab closed without [`Pages::close`]: its page did it, or its engine isn't ours.
    Closed { tab: u64 },
    /// The reply to [`Pages::cdp`], under the id it gave.
    Answered { call: u64, reply: Result<Value, String> },
    /// What a page said of itself: Chromium's own `Page` and `Runtime` events.
    Said { tab: u64, method: String, params: Value },
    /// An extension asks for a tab, on one profile. [`Pages::open_for`] or [`Pages::refuse`] it.
    Wanted {
        request: u64,
        profile: String,
        url: String,
        active: bool,
    },
    /// An extension brings one of its profile's tabs to the front.
    Raised { tab: u64 },
    /// An extension would have filled a field, in a page that runs a script of an agent's.
    Unfilled { tab: u64 },
    /// An extension's files are not the ones that were installed.
    Broken { extension: String },
}

/// What a tab is opened for.
#[derive(Clone, Copy)]
enum For<'a> {
    Reader,
    /// The page that opened it.
    Page(u64),
    /// An extension's request, or 0, and the address.
    Extension(u64, &'a str),
}

struct Tab {
    profile: String,
    opener: Option<u64>,
    /// Its first page has loaded. Chromium keeps zoom by site, so one asked before is lost.
    up: bool,
    /// Asked to say what it does. A page is told once, and a new engine's again.
    listened: bool,
    /// An extension filled its page, which is kept from agents since.
    filled: bool,
    crash: Crash,
}

/// Whether a tab's page crashed and nothing has taken its place.
#[derive(Default)]
struct Crash {
    now: bool,
    /// The page has a document since. The engine goes on saying it crashed until one from the network
    /// has loaded, which `about:blank` never is.
    outlived: bool,
}

impl Crash {
    /// The engine's word for it, among the reasons a page shows no document.
    const WHY: &str = "page_crashed";

    /// One of the page's events, all of them in the order they happened.
    fn hear(&mut self, method: &str, params: &Value) {
        match method {
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => self.outlived = true,
            "Inspector.targetCrashed" => self.outlived = false,
            _ => {}
        }
    }

    fn read(&mut self, error: Option<&str>) {
        let said = error == Some(Self::WHY);
        self.outlived &= said;
        self.now = said && !self.outlived;
    }
}

struct Call {
    tab: u64,
    since: Instant,
    /// Whether anybody waits for the reply.
    awaited: bool,
    /// The engine it went to has ended.
    lost: bool,
}

/// The browser: its tabs, its profiles and the engine they run in.
pub struct Pages {
    host: BrowserHost,
    /// The engine's folder, with one inside for each profile.
    profiles: PathBuf,
    open: HashMap<u64, Tab>,
    calls: HashMap<u64, Call>,
    /// Zoom and DevTools asked of tabs whose first page isn't up yet.
    early: Vec<(u64, Value)>,
    /// The extension clicked for a page not up yet, and the page.
    clicked: Option<(String, u64)>,
    /// The question whether the engine is ours: its call, its tab, and when.
    hello: Option<(u64, u64, Instant)>,
    /// Whether the engine is our build, once it said.
    ours: Option<bool>,
    chromium: Chromium,
    on_disk: Option<(String, u64)>,
    seen: Option<EngineStatus>,
    looked: Option<Instant>,
    /// What the client draws moved since [`Pages::changed`] last said.
    changed: bool,
    /// The modifiers held, as last told.
    held: Mods,
    paints: Paints,
    extensions: Extensions,
    /// The extensions the engine refused, since they last changed.
    broken: HashSet<String>,
    /// The extensions the engine hasn't been told of, until a page is up to tell it through.
    untold: Option<Value>,
}

/// Whether pictures of the pages come one after another.
#[derive(Default)]
struct Paints {
    newest: u64,
    at: Option<Instant>,
    steady: bool,
}

impl Paints {
    /// Longer than between two pictures of a film, shorter than a caret's blink.
    const APART: Duration = Duration::from_millis(60);

    fn step(&mut self, newest: u64, now: Instant) -> bool {
        let close = self.at.is_some_and(|at| now.duration_since(at) < Self::APART);
        if newest != self.newest {
            (self.newest, self.at, self.steady) = (newest, Some(now), close);
        } else {
            self.steady &= close;
        }
        self.steady
    }
}

/// The folder of a profile, or of a task's own (`profile` is then the session's id).
pub fn profile_folder(profile: &str, own: bool) -> String {
    if own {
        profile.to_string()
    } else {
        format!("profile-{profile}")
    }
}

/// Where this build's engine is, and which one it takes. Named to rustc, so a change builds again.
const SOURCE: &str = match option_env!("OPENCODE_BROWSER_ENGINE_SOURCE") {
    Some(source) => source,
    None => "",
};
const TRUST: &str = match option_env!("OPENCODE_BROWSER_ENGINE_TRUST") {
    Some(trust) => trust,
    None => "",
};

/// Whether an app built with these two may leave the machine it was built on. With an address and no
/// rule the client takes OpenCode's word for an engine. And only a sum ties an app to the engine it
/// was tried with: by its signer alone, any of ours would do, one that answers other calls included.
const fn fit(source: &str, trust: &str, release: bool) -> bool {
    source.is_empty() || !trust.is_empty() && (!release || is_sum(trust))
}

const fn is_sum(trust: &str) -> bool {
    matches!(trust.as_bytes(), [b's', b'h', b'a', b'2', b'5', b'6', b':', _, ..])
}

const _: () = assert!(
    fit(SOURCE, TRUST, !cfg!(debug_assertions)),
    "OPENCODE_BROWSER_ENGINE_SOURCE wants OPENCODE_BROWSER_ENGINE_TRUST beside it, and a release build a sha256: one"
);

/// Whether this build, or a debug run's environment, names an engine of its own. Unset, the client
/// would fetch OpenCode's from opencode.ai: a program that isn't ours, from a server that isn't.
pub fn has_source() -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    !SOURCE.is_empty()
        || cfg!(debug_assertions) && set("OPENCODE_BROWSER_ENGINE_SOURCE") && set("OPENCODE_BROWSER_ENGINE_TRUST")
}

fn is_folder(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.eq_ignore_ascii_case("default")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn context(folder: &str, why: For) -> ContextKind {
    ContextKind::Preview {
        workspace: format!("{PROFILE}{folder}"),
        grant: match why {
            For::Reader => PLAIN.to_string(),
            For::Page(opener) => format!("{POPUP}{opener}"),
            For::Extension(request, url) => format!("{EXTENSION}{request}:{url}"),
        },
    }
}

impl Pages {
    /// The browser, keeping everything under `root`. One per process, since the client's folders
    /// are. Never today's `~/.dray/browser`: the two Chromiums would fight over its profiles.
    pub fn new(root: &Path) -> Pages {
        installer::set_home(AppDirs::rooted(root, "engine"));
        set_page_zoom_resolver(keys::no_zoom);
        set_page_reload_resolver(keys::reload);
        end_last();
        let mut host = BrowserHost::new();
        host.set_shell_shortcut(keys::leaves_page);
        let profiles = host.engine_profile_dir().unwrap_or_else(|| root.join("profiles"));
        if ours_to_name() {
            follow(&profiles);
        }
        sweep(&profiles);
        let extensions = Extensions::new(root, &profiles);
        host.set_startup_extensions(extensions.specs(), false);
        let left = extensions.clone();
        std::thread::spawn(move || left.tidy());
        let mut pages = Pages {
            host,
            profiles,
            open: HashMap::new(),
            calls: HashMap::new(),
            early: Vec::new(),
            clicked: None,
            hello: None,
            ours: None,
            chromium: Chromium::Absent,
            on_disk: None,
            seen: None,
            looked: None,
            changed: false,
            held: Mods::default(),
            paints: Paints::default(),
            extensions,
            broken: HashSet::new(),
            untold: None,
        };
        pages.read_status();
        pages
    }

    /// OpenCode's own host, for what needs no help from here: find, prompts, downloads, menus.
    /// Open, close, wake and navigate tabs through [`Pages`], which keeps their profiles and lets
    /// no build without an engine of ours reach for OpenCode's.
    pub fn host(&self) -> &BrowserHost {
        &self.host
    }

    /// As [`Pages::host`], to change.
    pub fn host_mut(&mut self) -> &mut BrowserHost {
        &mut self.host
    }

    /// Where the download stands.
    pub fn chromium(&self) -> &Chromium {
        &self.chromium
    }

    /// Why pages can't show although Chromium is there. [`Pages::download`] tries again.
    pub fn trouble(&self) -> Option<String> {
        if self.ours == Some(false) {
            Some(NOT_OURS.into())
        } else {
            broken(&self.host.status())
        }
    }

    /// Fetches the engine quietly, a while after launch, where there is none.
    pub fn download_in_background(&self) {
        if has_source() {
            self.host.fetch_in_background();
        }
    }

    /// Download, Retry, and starting an engine that broke.
    pub fn download(&mut self) {
        if has_source() {
            self.ours = None;
            self.host.start_install();
            self.read_status();
        }
    }

    /// Wakes the window when a page paints or the engine has something to say.
    pub fn set_waker(&mut self, waker: Waker) {
        self.host.set_waker(waker);
    }

    /// Wakes for what the engine says alone, leaving [`Pages::set_waker`] the
    /// paints: most of what is said changes nothing on screen.
    pub fn set_message_waker(&mut self, waker: Waker) {
        self.host.set_message_waker(waker);
    }

    /// Takes the engine out of its place, where no page runs in it, and answers the folder left to
    /// delete: hundreds of megabytes, so not on the UI thread. The installer deletes one a quit left.
    pub fn remove(&mut self) -> Result<Option<PathBuf>, String> {
        if self.chromium.busy() {
            return Err("Chromium is still downloading".into());
        }
        if self.host.has_live_sidecar() || self.host.status() == EngineStatus::Connecting {
            return Err("Chromium is in use. Quit and reopen Dray, then remove it.".into());
        }
        let gone = match installer::installed().and_then(|found| version_dir(&found)) {
            Some(dir) => Some(set_aside(&dir).map_err(|e| format!("could not remove Chromium: {e}"))?),
            None => None,
        };
        self.on_disk = None;
        self.seen = None;
        self.read_status();
        Ok(gone)
    }

    /// The app is quitting: ends a download where it is, waiting half a second at
    /// most for its files to close. An engine writes its own and follows by itself.
    pub fn quit(&mut self) {
        installer::quit();
        installer::quit_wait();
    }

    /// Whether pages can open, starting again an engine that crashed.
    fn check(&mut self) -> Result<(), String> {
        if !has_source() {
            return Err(NOT_PUBLISHED.into());
        }
        self.host.recover_transient_fault();
        self.looked = None;
        self.read_status();
        if let Some(why) = self.trouble() {
            return Err(why);
        }
        if !matches!(self.chromium, Chromium::Ready { .. }) {
            return Err(self.chromium.describe());
        }
        // The app before a move may still have held them at launch.
        if !self.profiles.exists() && ours_to_name() {
            follow(&self.profiles);
        }
        Ok(())
    }

    /// Opens a tab on the profile in `folder` ([`profile_folder`]).
    pub fn open(&mut self, folder: &str, url: &str) -> Result<u64, String> {
        self.check()?;
        if !is_folder(folder) {
            return Err(format!("\"{folder}\" can't name a profile"));
        }
        Ok(self.open_in(folder.to_string(), url, For::Reader))
    }

    /// Opens a tab for an extension: a page of its own, or what `request` asks for ([`Event::Wanted`],
    /// 0 for none).
    pub fn open_for(&mut self, folder: &str, url: &str, request: u64) -> Result<u64, String> {
        self.check()?;
        if !is_folder(folder) {
            return Err(format!("\"{folder}\" can't name a profile"));
        }
        Ok(self.open_in(folder.to_string(), url, For::Extension(request, url)))
    }

    /// Turns down a tab an extension asked for.
    pub fn refuse(&mut self, request: u64) {
        self.host.cancel_extension_open_tab(request);
    }

    fn open_in(&mut self, profile: String, url: &str, why: For) -> u64 {
        let context = context(&profile, why);
        // The client opens no extension's page on a profile. Our engine takes the address off the
        // context instead.
        let (url, opener) = match why {
            For::Reader => (url, None),
            For::Page(opener) => (url, Some(opener)),
            For::Extension(..) => ("about:blank", None),
        };
        let tab = self.host.open_tab_with_context(url, Vec::new(), context, false, false);
        self.open.insert(
            tab,
            Tab {
                profile,
                opener,
                up: false,
                listened: false,
                filled: false,
                crash: Crash::default(),
            },
        );
        tab
    }

    /// Puts back a tab from the last run, asleep: it loads at [`Pages::wake`].
    pub fn restore(&mut self, folder: &str, url: &str, title: &str, favicon: Option<String>) -> Result<u64, String> {
        if !is_folder(folder) {
            return Err(format!("\"{folder}\" can't name a profile"));
        }
        let tab = self.host.alloc_restored_tab_id();
        let context = context(folder, For::Reader);
        let saved = RestoredTab {
            url: url.into(),
            title: title.into(),
            favicon,
            zoom: None,
            context,
            agent_driven: false,
        };
        self.host.restore_hibernated_tab_with_id(tab, saved);
        self.open.insert(
            tab,
            Tab {
                profile: folder.to_string(),
                opener: None,
                up: false,
                listened: false,
                filled: false,
                crash: Crash::default(),
            },
        );
        Ok(tab)
    }

    /// Closes a tab.
    pub fn close(&mut self, tab: u64) {
        self.host.close_tab(tab);
        self.open.remove(&tab);
    }

    /// A tab as it stands: address, title, favicon, loading, history, error.
    pub fn tab(&self, tab: u64) -> Option<&BrowserTab> {
        self.host.tab(tab)
    }

    /// Whether a tab's page crashed, until the tab has another document.
    pub fn crashed(&self, tab: u64) -> bool {
        self.open.get(&tab).is_some_and(|t| t.crash.now)
    }

    /// Why a tab shows no page. The engine says a page crashed for longer than it has.
    pub fn error(&self, tab: u64) -> Option<String> {
        let error = self.host.tab(tab)?.load_error.clone();
        error.filter(|why| why != Crash::WHY || self.crashed(tab))
    }

    /// The tab that opened this one, while both are open.
    pub fn opener(&self, tab: u64) -> Option<u64> {
        self.open.get(&tab)?.opener.filter(|id| self.open.contains_key(id))
    }

    /// Puts a sleeping tab's page back, afresh.
    pub fn wake(&mut self, tab: u64) -> Result<(), String> {
        self.ready_for(tab)?;
        self.host.wake_tab(tab, false);
        Ok(())
    }

    fn ready_for(&mut self, tab: u64) -> Result<(), String> {
        self.check()?;
        self.open.contains_key(&tab).then_some(()).ok_or_else(|| NO_TAB.into())
    }

    /// Whether a tab's page can go without the reader missing it: not one loading, one that
    /// failed (a stopped server's page is hidden while the reader waits on it), one on screen, or
    /// half of a pop-up and its opener, who may still talk.
    pub fn can_discard(&self, tab: u64) -> bool {
        let Some(t) = self.host.tab(tab) else { return false };
        t.has_engine_tab()
            && !t.loading
            && t.load_error.is_none()
            && !self.host.visible_tabs().contains(&tab)
            && self.opener(tab).is_none()
            && !self.open.values().any(|other| other.opener == Some(tab))
    }

    /// Lets a tab's page go and keeps its entry, where [`Pages::can_discard`] says so.
    pub fn discard(&mut self, tab: u64) -> bool {
        self.can_discard(tab) && self.host.hibernate_tab(tab)
    }

    /// Which tabs are on screen. The others stop painting.
    pub fn show(&mut self, tabs: &[u64]) {
        self.host.set_visible_tabs(tabs);
    }

    /// Whether a page on screen moves: a film, a scroll, an animation.
    pub fn painting(&mut self) -> bool {
        let shown = self.host.visible_tabs();
        let newest = self
            .host
            .tabs()
            .iter()
            .filter(|tab| shown.contains(&tab.id))
            .map(|tab| tab.surface.revision())
            .max()
            .unwrap_or(0);
        self.paints.step(newest, Instant::now())
    }

    /// Goes to `url` in a tab, waking one that sleeps.
    pub fn navigate(&mut self, tab: u64, url: &str) -> Result<(), String> {
        self.ready_for(tab)?;
        self.host.navigate_with_policy(tab, url, false);
        Ok(())
    }

    /// Reloads, or with `hard` fetches everything again.
    pub fn reload(&mut self, tab: u64, hard: bool) {
        if hard {
            self.host.reload_ignore_cache(tab)
        } else {
            self.host.reload(tab)
        }
    }

    /// Steps the zoom a level up or down, or back to 100% with 0.
    pub fn zoom(&mut self, tab: u64, step: i32) {
        self.quietly(
            tab,
            if step == 0 {
                json!({ "op": "zoom" })
            } else {
                json!({ "op": "zoom", "by": step })
            },
        );
    }

    /// Zooms to a factor: 1.0 is 100%.
    pub fn set_zoom(&mut self, tab: u64, factor: f64) {
        self.quietly(
            tab,
            json!({ "op": "zoom", "level": factor.max(0.01).ln() / 1.2f64.ln() }),
        );
    }

    /// Opens DevTools in a window of its own.
    pub fn dev_tools(&mut self, tab: u64) {
        self.quietly(tab, json!({ "op": "devtools" }));
    }

    /// Sends a DevTools call to a page: one `browser-policy` allows, or one of [`PASSED`]. The reply
    /// is an [`Event::Answered`] under the id returned, an error where the page went or took 30s.
    pub fn cdp(&mut self, tab: u64, method: &str, params: Value) -> Result<u64, String> {
        // The way in is for the reader alone: an agent's calls come here too.
        if params.get("dray").is_some() {
            return Err("That isn't one of the page's calls".into());
        }
        self.check()?;
        self.live(tab)?;
        let call = if PASSED.contains(&method) {
            self.dray(tab, json!({ "op": "cdp", "method": method, "params": params }))?
        } else {
            self.host.send_typed_cdp(tab, method, params, None)?
        };
        self.expect(call, tab, true);
        Ok(call)
    }

    /// Runs a script of an agent's in the page. It may stay there, so no extension fills a field of
    /// that page from then on.
    pub fn run_script(&mut self, tab: u64, params: Value) -> Result<u64, String> {
        self.evaluate(tab, "script", params)
    }

    /// Runs a script of the app's own in the page, which may be the extension store's. Never one an
    /// agent has a say in.
    pub fn run_own(&mut self, tab: u64, script: &str) -> Result<u64, String> {
        self.evaluate(tab, "app", json!({ "expression": script }))
    }

    fn evaluate(&mut self, tab: u64, by: &str, params: Value) -> Result<u64, String> {
        self.check()?;
        self.live(tab)?;
        let call = json!({ "op": "cdp", "by": by, "method": "Runtime.evaluate", "params": params });
        let call = self.dray(tab, call)?;
        self.expect(call, tab, true);
        Ok(call)
    }

    /// Whether an extension filled the tab's page, as a password manager does. The engine answers no
    /// agent about it until the page has moved on.
    pub fn filled(&self, tab: u64) -> bool {
        self.open.get(&tab).is_some_and(|t| t.filled)
    }

    /// Gives up on a call's reply.
    pub fn forget_call(&mut self, call: u64) {
        if self.calls.remove(&call).is_some() {
            self.host.cancel_cdp(call);
        }
    }

    /// Writes a profile's cookies to disk, which Chromium does on its own every 30s or so, for a
    /// copy to hold a sign-in made a moment ago. Answered as [`Pages::cdp`] is; wait two seconds at
    /// most. `None` where no page is up on the profile: nothing is pending then.
    pub fn flush(&mut self, folder: &str) -> Option<u64> {
        let on_it = |id: &u64| self.open.get(id).is_some_and(|t| t.profile == folder);
        let tab = self
            .open
            .keys()
            .copied()
            .filter(on_it)
            .find(|id| self.live(*id).is_ok())?;
        let call = self.dray(tab, json!({ "op": "flush" })).ok()?;
        self.expect(call, tab, true);
        Some(call)
    }

    fn live(&self, tab: u64) -> Result<(), String> {
        let t = self.host.tab(tab).ok_or(NO_TAB)?;
        // It would answer once it is loaded again, if ever.
        if self.crashed(tab) {
            return Err(CRASHED.into());
        }
        if t.has_engine_tab() && t.engine_confirmed() {
            Ok(())
        } else {
            Err(ASLEEP.into())
        }
    }

    fn expect(&mut self, call: u64, tab: u64, awaited: bool) {
        let since = Instant::now();
        self.calls.insert(
            call,
            Call {
                tab,
                since,
                awaited,
                lost: false,
            },
        );
    }

    /// A call of ours, in the params of one the client lets through and Chromium takes none for.
    fn dray(&mut self, tab: u64, call: Value) -> Result<u64, String> {
        self.host
            .send_typed_cdp(tab, "Page.getLayoutMetrics", json!({ "dray": call }), None)
    }

    /// Asks something of a page nobody waits on. One still opening hears it once it is up.
    fn quietly(&mut self, tab: u64, call: Value) {
        if !self.host.tab(tab).is_some_and(|t| t.has_engine_tab()) {
            return;
        }
        if !self.open.get(&tab).is_some_and(|t| t.up) {
            self.early.push((tab, call));
            return;
        }
        match self.dray(tab, call) {
            Ok(id) => self.expect(id, tab, false),
            Err(why) => log::warn!("browser tab {tab}: {why}"),
        }
    }

    /// Where a profile keeps its data, to copy from.
    pub fn profile_dir(&self, folder: &str) -> Option<PathBuf> {
        is_folder(folder).then(|| self.profiles.join(folder))
    }

    /// Whether any tab is open on a profile, asleep or not.
    pub fn in_use(&self, folder: &str) -> bool {
        self.open.values().any(|t| t.profile == folder)
    }

    /// Deletes a profile's data: gone from here at once, and from the disk a little later. Its tabs
    /// must be closed, and a moment past: Chromium still writes into the folder as they go.
    pub fn delete_profile(&self, folder: &str) -> Result<(), String> {
        let dir = self
            .profile_dir(folder)
            .ok_or_else(|| format!("\"{folder}\" can't name a profile"))?;
        if self.in_use(folder) {
            return Err("a tab is open on that profile".into());
        }
        match discard(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    /// Takes in what the engine said. Call it when the waker fires, and once a frame.
    pub fn poll(&mut self) -> Vec<Event> {
        self.changed |= self.host.poll_slice() & BrowserHost::POLL_UI_CHANGED != 0;
        // Known only once the engine said what it can do.
        self.host.set_shell_shortcut(if self.host.uses_host_clipboard() {
            keys::leaves_page_bar_clipboard
        } else {
            keys::leaves_page
        });
        self.read_status();
        let mut events = Vec::new();
        // First: a reply waits behind the events before it.
        while let Some(said) = self.host.pop_cdp_event() {
            if said.method == FILLED {
                if said.params["refused"] == true {
                    events.push(Event::Unfilled { tab: said.tab_id });
                } else if let Some(tab) = self.open.get_mut(&said.tab_id) {
                    tab.filled = said.params["on"] == true;
                }
                continue;
            }
            if let Some(tab) = self.open.get_mut(&said.tab_id) {
                tab.crash.hear(&said.method, &said.params);
            }
            events.push(Event::Said {
                tab: said.tab_id,
                method: said.method,
                params: said.params,
            });
        }
        let popups: Vec<_> = self.host.drain_popup_opens().collect();
        for popup in popups {
            let opener = popup.opener_tab_id;
            // A tab closed since has no profile to open its pop-up on. The engine drops it.
            let Some(profile) = self.open.get(&opener).map(|t| t.profile.clone()) else {
                continue;
            };
            let tab = self.open_in(profile, &popup.url, For::Page(opener));
            // A link opened behind has nobody to talk to, as in any browser.
            if popup.background {
                self.open.get_mut(&tab).unwrap().opener = None;
            }
            events.push(Event::Opened {
                tab,
                opener,
                background: popup.background,
            });
        }
        let closed: Vec<u64> = self.host.drain_closed_tabs().map(|(tab, _)| tab).collect();
        for tab in closed {
            if self.open.remove(&tab).is_some() {
                events.push(Event::Closed { tab });
            }
        }
        self.hear_extensions(&mut events);
        // An engine that outlived the app's last run, past `end_last`, may still hold that run's tabs.
        let popup = self.host.popup_tab_id();
        let strays: Vec<u64> = self.host.tabs().iter().map(|t| t.id).collect();
        let kept = |id: &u64| self.open.contains_key(id) || popup == Some(*id);
        for tab in strays.into_iter().filter(|id| !kept(id)) {
            self.host.close_tab(tab);
        }
        self.greet(&mut events);
        self.step_wheel_zoom();
        for (id, tab) in &mut self.open {
            let page = self.host.tab(*id).filter(|t| t.has_engine_tab());
            tab.up = page.is_some_and(|t| tab.up || t.engine_confirmed() && !t.loading);
            tab.crash.read(page.and_then(|t| t.load_error.as_deref()));
        }
        self.listen();
        for (tab, call) in std::mem::take(&mut self.early) {
            self.quietly(tab, call);
        }
        self.pass_click();
        self.tell_extensions();
        self.answers(&mut events);
        events
    }

    /// The extensions installed.
    pub fn extensions(&self) -> &Extensions {
        &self.extensions
    }

    /// The extensions the engine refused, since they last changed.
    pub fn broken(&self) -> &HashSet<String> {
        &self.broken
    }

    /// Runs these extensions and no others ([`Extensions::specs`]). Those that are `off` keep what
    /// they saved. The pages that are open stay as they are, as in Chrome.
    pub fn run_extensions(&mut self, on: Vec<StartupExtensionSpec>, off: &[String]) {
        // Never `disable_extension_live`: Chromium uninstalls one to turn it off, and deletes all
        // it saved.
        let specs: Vec<String> = on.iter().map(|s| s.cli_arg().replacen("--extension=", "", 1)).collect();
        self.broken.clear();
        // For the next start, whatever comes of this one.
        self.host.set_startup_extensions(on, false);
        if self.host.tabs().is_empty() {
            self.untold = None;
            self.host.restart_engine_for_extensions();
        } else {
            self.untold = Some(json!({ "op": "extensions", "on": specs, "off": off }));
            self.tell_extensions();
        }
    }

    fn tell_extensions(&mut self) {
        let up = self
            .open
            .iter()
            .find(|(id, t)| t.up && self.host.tab(**id).is_some_and(|t| t.has_engine_tab()));
        let Some(tab) = up.map(|(id, _)| *id) else { return };
        if let Some(call) = self.untold.take() {
            self.quietly(tab, call);
        }
    }

    /// Clicks an extension's button for the page in `tab`: its popup comes up
    /// ([`Pages::popup`]), or it does what it does.
    pub fn click_extension(&mut self, id: &str, tab: u64) {
        // First: the click goes to the profile in front.
        self.quietly(tab, json!({ "op": "front" }));
        self.clicked = Some((id.into(), tab));
        self.pass_click();
    }

    /// Passes the click on once its page is up, as that page's profile is not in front before.
    fn pass_click(&mut self) {
        let up = |(_, tab): &mut (String, u64)| self.open.get(tab).is_none_or(|t| t.up);
        let Some((id, tab)) = self.clicked.take_if(up) else {
            return;
        };
        if self.open.contains_key(&tab) {
            self.host.click_extension(&id, PopupPlacement::default(), Some(tab));
        }
    }

    /// The popup that is up, and its size.
    pub fn popup(&self) -> Option<(u64, (u32, u32))> {
        self.host.extension_popup().map(|p| (p.tab_id, p.size))
    }

    /// Takes the popup down.
    pub fn close_popup(&mut self) {
        self.clicked = None;
        self.host.close_extension_popup();
    }

    /// The popup's element, which takes the keyboard under [`POPUP_KEY`].
    pub fn popup_view<S: 'static>(&self, scale: f32, zoom: f32, host: fn(&mut S) -> &mut BrowserHost) -> Option<El> {
        let (tab, _) = self.popup()?;
        self.host.popup_surface_el(POPUP_KEY, tab, scale, zoom, host)
    }

    fn hear_extensions(&mut self, events: &mut Vec<Event>) {
        for asked in self.host.drain_extension_open_requests().collect::<Vec<_>>() {
            // Our engine adds the profile to the id.
            let Some((_, profile)) = asked.ext_id.split_once('@').filter(|(_, p)| is_folder(p)) else {
                self.refuse(asked.request_id);
                continue;
            };
            events.push(Event::Wanted {
                request: asked.request_id,
                profile: profile.into(),
                url: asked.url,
                active: asked.active,
            });
        }
        let raised: Vec<_> = self.host.drain_extension_focus_tabs().collect();
        events.extend(raised.into_iter().map(|tab| Event::Raised { tab }));
        for extension in self.host.drain_extension_integrity_failures().collect::<Vec<_>>() {
            self.broken.insert(extension.clone());
            events.push(Event::Broken { extension });
        }
        for done in self.host.drain_extension_lifecycle_events().collect::<Vec<_>>() {
            match done {
                ExtensionLifecycleEvent::Uninstalled { ok: true, .. }
                | ExtensionLifecycleEvent::Reloaded { ok: true, .. } => {}
                // It comes right when the engine next starts. The pages aren't lost for it.
                failed => log::warn!("browser: an extension didn't change: {failed:?}"),
            }
        }
        self.host.drain_extension_notification_ops().for_each(drop);
    }

    /// Whether a poll since the last ask moved something drawn outside the page's own
    /// pixels: a tab's state, a prompt, the pointer.
    pub fn changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The modifiers held have changed. A page with the keyboard, drawn by [`Pages::view`] under
    /// `key`, hears each as a key.
    pub fn hold(&mut self, key: &str, held: Mods) {
        let before = std::mem::replace(&mut self.held, held);
        let on = |id: &u64| self.host.focused_surface_tab_id(&surface(key, *id)) == Some(*id);
        if let Some(tab) = self.open.keys().copied().find(on) {
            for press in keys::modifier_presses(before, held) {
                self.press(tab, press);
            }
        }
    }

    /// A key event for a page. One not up yet, or waiting on an answer, never hears it.
    fn press(&mut self, tab: u64, params: Value) {
        let asks = self.host.tab(tab).is_some_and(|t| t.prompts.has_blocking_modal());
        if self.live(tab).is_ok() && !asks {
            self.quietly(
                tab,
                json!({ "op": "cdp", "by": "reader", "method": "Input.dispatchKeyEvent", "params": params }),
            );
        }
    }

    fn listen(&mut self) {
        let mut new = Vec::new();
        for (id, tab) in &mut self.open {
            let live = self
                .host
                .tab(*id)
                .is_some_and(|t| t.has_engine_tab() && t.engine_confirmed());
            if live && !tab.listened {
                new.push(*id);
            }
            tab.listened = live;
            tab.filled &= live;
        }
        for (tab, domain) in new
            .into_iter()
            .flat_map(|id| ["Page.enable", "Runtime.enable", "Log.enable"].map(|domain| (id, domain)))
        {
            match self.host.send_typed_cdp(tab, domain, json!({}), None) {
                Ok(call) => self.expect(call, tab, false),
                Err(why) => log::warn!("browser tab {tab}: {why}"),
            }
        }
    }

    fn answers(&mut self, events: &mut Vec<Event>) {
        let out: Vec<u64> = self.calls.keys().copied().collect();
        for id in out {
            let call = &self.calls[&id];
            let reply = match self.host.take_cdp_response(id) {
                Some(reply) => reply.map_err(|e| said(&e)),
                None if call.lost => Err(ENGINE_GONE.into()),
                None if self.crashed(call.tab) => Err(CRASHED.into()),
                None if self.live(call.tab).is_err() => Err(TAB_GONE.into()),
                None if call.since.elapsed() > ANSWER_WAIT => Err(NO_ANSWER.into()),
                None => continue,
            };
            let awaited = call.awaited;
            self.forget_call(id);
            if awaited {
                events.push(Event::Answered { call: id, reply });
            } else if let Err(why) = reply {
                log::warn!("browser: {why}");
            }
        }
    }

    /// The client answers Ctrl+wheel and a pinch itself, by its own presets. Our engine lets those
    /// be; each becomes a level here, and the client goes back to 100% to count from.
    fn step_wheel_zoom(&mut self) {
        let turned: Vec<(u64, i32)> = self.host.tabs().iter().map(|t| (t.id, presets(t.zoom))).collect();
        for (tab, steps) in turned.into_iter().filter(|(_, steps)| *steps != 0) {
            self.host.step_zoom(tab, 0);
            self.zoom(tab, steps);
        }
    }

    /// The engine ended. The client opens its tabs again in the next one, where a pop-up is a page
    /// like any other: whoever opened it is gone.
    fn lost_engine(&mut self) {
        self.hello = None;
        // One that wasn't ours stays so until another is installed.
        self.ours = self.ours.filter(|ours| !ours);
        self.open.values_mut().for_each(|t| t.opener = None);
        self.calls.values_mut().for_each(|c| c.lost = true);
    }

    /// Asks the engine once whether it is ours. Another would show the pages but forget every
    /// sign-in at the end, so its tabs are closed.
    fn greet(&mut self, events: &mut Vec<Event>) {
        if self.ours.is_some() {
            return;
        }
        if let Some((call, tab, since)) = self.hello {
            let reply = self.host.take_cdp_response(call);
            if reply.is_none() && self.live(tab).is_ok() && since.elapsed() < HELLO_WAIT {
                return;
            }
            self.hello = None;
            if reply.is_none() {
                self.host.cancel_cdp(call);
            }
            // An error is a page that wasn't ready to be asked. The next poll asks again.
            if let Some(Ok(value)) = reply {
                self.ours = Some(value.get("dray").is_some());
                if self.ours == Some(false) {
                    for tab in std::mem::take(&mut self.open).into_keys() {
                        self.host.close_tab(tab);
                        events.push(Event::Closed { tab });
                    }
                }
                return;
            }
        }
        if self.hello.is_none()
            && let Some(tab) = self.host.tabs().iter().map(|t| t.id).find(|id| self.live(*id).is_ok())
        {
            let call = self.dray(tab, json!({ "op": "hello" })).ok();
            self.hello = call.map(|call| (call, tab, Instant::now()));
        }
    }

    fn read_status(&mut self) {
        let status = self.host.status();
        let changed = self.seen.as_ref() != Some(&status);
        // The quiet download says nothing when it is done.
        let look = self.on_disk.is_none() && self.looked.is_none_or(|at| at.elapsed() > LOOK_EVERY);
        if !changed && !look {
            return;
        }
        if changed && self.seen == Some(EngineStatus::Ready) {
            self.lost_engine();
        }
        if !has_source() {
            self.chromium = Chromium::Failed {
                message: NOT_PUBLISHED.into(),
            };
        } else {
            // Kept, since measuring it walks 100 files.
            match &status {
                EngineStatus::Downloading { .. } | EngineStatus::Verifying => self.on_disk = None,
                EngineStatus::Failed(f) if changed && matches!(f.fault, Fault::Damaged(_)) => self.on_disk = on_disk(),
                _ if self.on_disk.is_none() => self.on_disk = on_disk(),
                _ => {}
            }
            self.looked = Some(Instant::now());
            self.chromium = from_engine(&status, self.on_disk.as_ref());
        }
        self.seen = Some(status);
    }

    /// The page's element, filling what holds it. `scale` is the window's, `zoom` the app's own.
    /// `pages` and `host` both reach this browser from the app's state.
    #[allow(clippy::too_many_arguments)]
    pub fn view<S: 'static>(
        &self,
        key: &str,
        tab: u64,
        scale: f32,
        zoom: f32,
        pages: fn(&mut S) -> &mut Pages,
        host: fn(&mut S) -> &mut BrowserHost,
        pressed: fn(&mut S, u64),
    ) -> El {
        let page = self
            .host
            .surface_el(surface(key, tab), tab, tab, scale, zoom, host, pressed)
            // On a Mac the window lets no click focus anything (`Cx::keyboard_focus_only`) that doesn't
            // ask, and a click on the page would take the keyboard from it.
            .focus_on_press()
            .no_focus_ring();
        // The tab is in the key, or Rune takes the next tab's element for this one's and keeps its input.
        let edit = move |s: &mut S, ev: &KeyEvent, down: bool, tx: &mut Tx| {
            let press = keys::edit_press(ev, down);
            let edits = press.is_some();
            if let Some(press) = press {
                pages(s).press(tab, press);
                tx.live_only();
            }
            edits
        };
        el().key(format!("{key}-{tab}"))
            .w_full()
            .h_full()
            .child(page)
            .on_key_up(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| edit(s, ev, false, tx))
            .on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
                let Some(key) = crate::browser_key(ev) else {
                    return edit(s, ev, true, tx);
                };
                let pages = pages(s);
                match key {
                    BrowserKey::ZoomIn => pages.zoom(tab, 1),
                    BrowserKey::ZoomOut => pages.zoom(tab, -1),
                    BrowserKey::ZoomReset => pages.zoom(tab, 0),
                    BrowserKey::DevTools => pages.dev_tools(tab),
                }
                true
            })
    }
}

/// The key of the element that takes a page's keys.
fn surface(key: &str, tab: u64) -> String {
    format!("{key}-{tab}-page")
}

/// How many of the client's presets a zoom is from 100%.
fn presets(zoom: f64) -> i32 {
    let up = PRESETS_UP.iter().filter(|p| zoom > **p - 0.001).count();
    let down = PRESETS_DOWN.iter().filter(|p| zoom < **p + 0.001).count();
    up as i32 - down as i32
}

/// Ends the engine this app's last run left, which waits 15s for it to come back. The client joins
/// whatever answers at its socket and never asks which engine that is: after an update, the old one.
/// Without the socket, a page opened at once starts the new one, which waits for the profiles.
fn end_last() {
    let Ok(socket) = installer::try_socket_path() else {
        return;
    };
    let Ok(mut engine) = UnixStream::connect(&socket) else {
        return;
    };
    let told = serde_json::to_vec(&HostMsg::Shutdown)
        .map_err(std::io::Error::from)
        .and_then(|line| engine.write_all(&[&line[..], b"\n"].concat()));
    if let Err(why) = told {
        log::warn!("the last run's browser engine was not told to end: {why}");
    }
    // Windows may keep the file for as long as the engine lives.
    let _ = std::fs::remove_file(&socket);
}

/// Whether the client named the folder. Set, this variable names one of the reader's own, and
/// what sits beside it may be anybody's.
fn ours_to_name() -> bool {
    std::env::var_os("OPENCODE_BROWSER_PROFILE").is_none()
}

/// Takes over the profiles kept here by an app at another path, the last one used, where `mine` has
/// none: the client names the folder after the app's path, so an app that moved would find itself
/// signed out. An engine still running keeps its own, up to 15s after its app quit.
fn follow(mine: &Path) {
    // Named by `OPENCODE_BROWSER_PROFILE` instead, it says nothing of the folders beside it.
    if mine.exists() || !is_apps_folder(mine) {
        return;
    }
    let Some(Ok(entries)) = mine.parent().map(std::fs::read_dir) else {
        return;
    };
    let last = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_apps_folder(p))
        .max_by_key(|p| used(p));
    let Some(last) = last else { return };
    // The engine holds this lock for its life.
    let held = std::fs::File::open(last.join("engine.lock")).is_ok_and(|f| f.try_lock().is_err());
    if !held && let Err(why) = std::fs::rename(&last, mine) {
        log::warn!("browser profiles stay in {}: {why}", last.display());
    }
}

/// Whether a folder is one the client names after an app: `browser-profile-` and its path's tag.
/// `-throwaway` and `-isolated-downloads` ones sit beside it.
fn is_apps_folder(dir: &Path) -> bool {
    let tag = dir
        .file_name()
        .and_then(|n| n.to_str()?.strip_prefix("browser-profile-"));
    tag.is_some_and(|t| t.len() == 8 && t.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Takes a folder out of its name at once and deletes it on a thread, since a profile runs to
/// hundreds of megabytes. One made again under that name meanwhile is a new folder.
fn discard(dir: &Path) -> std::io::Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let nth = COUNT.fetch_add(1, Ordering::Relaxed);
    let gone = dir.with_file_name(format!("{DISCARDED}{name}-{}-{nth}", now.as_nanos()));
    std::fs::rename(dir, &gone)?;
    delete(gone);
    Ok(())
}

/// Finishes the deletes a quit cut short.
fn sweep(profiles: &Path) {
    let Ok(entries) = std::fs::read_dir(profiles) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(DISCARDED) {
            delete(entry.path());
        }
    }
}

/// Deletes a folder on a thread, trying again for as long as an engine may still write into it. One
/// that outlasts that is swept at the next launch.
fn delete(dir: PathBuf) {
    std::thread::spawn(move || {
        for _ in 0..DELETE_TRIES {
            match std::fs::remove_dir_all(&dir) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => std::thread::sleep(DELETE_AGAIN),
                _ => return,
            }
        }
        log::warn!(
            "a deleted browser profile stays in {} until the next launch",
            dir.display()
        );
    });
}

/// When a profile folder was last used: Chromium writes `Local State` as it runs.
fn used(dir: &Path) -> Option<SystemTime> {
    let at = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    at(&dir.join("Local State")).or_else(|| at(dir))
}

/// The message of a DevTools error, or all of it.
fn said(error: &Value) -> String {
    error
        .get("message")
        .and_then(Value::as_str)
        .map_or_else(|| error.to_string(), str::to_string)
}

/// The engine on disk: Chromium's version, and what it takes up.
fn on_disk() -> Option<(String, u64)> {
    let found = installer::installed()?;
    let version = found
        .version
        .map(|v| chromium_version(v.cef))
        .unwrap_or_else(|| "local".into());
    let dir = version_dir(&found);
    Some((version, dir_size(dir.as_deref().or(found.bin.parent())?)))
}

/// Chromium's own version, without the number of ours that an engine's carries in thousands
/// under its third (`engine/version.sh`).
fn chromium_version([a, b, c]: [u32; 3]) -> String {
    let c = if c < 1000 { c } else { c / 1000 };
    format!("{a}.{b}.{c}")
}

/// The folder of the version installed. `None` for one named by hand, which is not ours.
fn version_dir(found: &installer::Installed) -> Option<PathBuf> {
    let version = found.version?.to_string();
    let dir = found.bin.ancestors().find(|p| p.ends_with(&version))?;
    Some(dir.to_path_buf())
}

/// Renames an engine's folder as the installer does one it is done with, which is how its next
/// launch knows to finish the delete.
fn set_aside(dir: &Path) -> std::io::Result<PathBuf> {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let gone = dir.with_file_name(format!(".{name}.old-{}-{}", std::process::id(), now.as_micros()));
    std::fs::rename(dir, &gone)?;
    Ok(gone)
}

pub(crate) fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let size = |e: std::fs::DirEntry| match e.metadata() {
        Ok(m) if m.is_dir() => dir_size(&e.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    };
    entries.flatten().map(size).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_lasts_until_the_tab_has_another_document() {
        let (died, moved) = ("Inspector.targetCrashed", "Page.frameNavigated");
        let main = json!({ "frame": {} });
        let mut crash = Crash::default();
        let mut poll = |heard: &[&str], error: Option<&str>| {
            heard.iter().for_each(|method| crash.hear(method, &main));
            crash.read(error);
            crash.now
        };
        let said = Some(Crash::WHY);
        assert!(!poll(&[moved], None));
        assert!(!poll(&[], Some("net::ERR_FAILED")));
        // Told of apart, whichever comes first.
        assert!(!poll(&[died], None));
        assert!(poll(&[], said));
        assert!(poll(&[], said), "it is loading again");
        // The engine says so still, for as long as the page is up.
        assert!(!poll(&[moved], said));
        assert!(!poll(&[], said));
        assert!(poll(&[died], said), "it crashed again");
        assert!(poll(&[moved, died], said), "and as soon as it was back");
        assert!(!poll(&[moved], None));
        assert!(poll(&[], said), "a crash nobody heard");
        assert!(!poll(&[], None), "another engine took over");

        let mut crash = Crash::default();
        crash.read(said);
        crash.hear(moved, &json!({ "frame": { "parentId": "1" } }));
        crash.read(said);
        assert!(crash.now, "only a frame in it moved");
    }

    #[test]
    fn a_film_keeps_the_clock_running_and_a_caret_does_not() {
        let start = Instant::now();
        let mut paints = Paints::default();
        let mut at = |ms: u64, newest| paints.step(newest, start + Duration::from_millis(ms));
        assert!(!at(0, 1), "one picture is no film");
        assert!(at(17, 2));
        assert!(at(34, 2), "a frame with nothing new");
        assert!(at(59, 3), "24 a second");
        assert!(!at(120, 3), "it stopped");
        assert!(!at(500, 4) && !at(1000, 5), "a caret's blink");
    }

    #[test]
    fn a_profiles_folder_is_the_one_todays_app_uses() {
        assert_eq!(profile_folder(SHARED_PROFILE, false), "profile-default");
        assert_eq!(profile_folder("ab12", false), "profile-ab12");
        assert_eq!(profile_folder("0193-session", true), "0193-session");
    }

    #[test]
    fn a_folder_is_a_plain_name() {
        for name in ["profile-default", "0193f0aa-1b2c-7d3e-8f4a-5b6c7d8e9f00", "a_b"] {
            assert!(is_folder(name), "{name}");
        }
        for name in [
            "",
            "..",
            "a/b",
            "a\\b",
            "a b",
            "Default",
            "default",
            "é",
            &"a".repeat(101),
        ] {
            assert!(!is_folder(name), "{name}");
        }
    }

    #[test]
    fn a_popups_tab_shares_its_openers_profile() {
        let ContextKind::Preview { workspace, grant } = context("profile-default", For::Page(7)) else {
            panic!()
        };
        assert_eq!(
            (workspace.as_str(), grant.as_str()),
            ("dray-profile:profile-default", "dray-popup:7")
        );
    }

    /// A folder of a test's own, deleted when it ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("ui-pages-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }

        fn with(&self, path: &str) -> PathBuf {
            let dir = self.0.join(path);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_moved_app_keeps_its_profiles() {
        let root = Folder::new("follow");
        let old = root.with("browser-profile-aaaaaaaa");
        let new = root.0.join("browser-profile-bbbbbbbb");
        root.with("browser-profile-aaaaaaaa/profile-default");

        let lock = std::fs::File::create(old.join("engine.lock")).unwrap();
        lock.lock().unwrap();
        follow(&new);
        assert!(old.exists() && !new.exists(), "an engine still runs in it");

        drop(lock);
        follow(&new);
        assert!(new.join("profile-default").exists() && !old.exists());

        // Of two, the one used last.
        std::fs::create_dir_all(&old).unwrap();
        let state = std::fs::File::create(new.join("Local State")).unwrap();
        state.set_modified(SystemTime::now() + Duration::from_secs(60)).unwrap();
        let third = root.0.join("browser-profile-cccccccc");
        follow(&third);
        assert!(third.join("profile-default").exists() && old.exists() && !new.exists());

        // One's own are never swapped.
        follow(&third);
        assert!(old.exists());
    }

    #[test]
    fn a_folder_that_is_no_apps_is_left_alone() {
        let root = Folder::new("strangers");
        let strangers = [
            "browser-profile-aaaaaaaa-throwaway",
            "browser-profile-aaaaaaaa-isolated-downloads",
            "browser-profile-readers1",
            "browser-profile",
            "my-photos",
        ];
        strangers.iter().for_each(|name| drop(root.with(name)));
        follow(&root.0.join("browser-profile-bbbbbbbb"));
        // As `OPENCODE_BROWSER_PROFILE` may name it.
        root.with("browser-profile-aaaaaaaa");
        follow(&root.0.join("my-browser"));
        assert!(strangers.iter().all(|name| root.0.join(name).exists()));
        assert!(root.0.join("browser-profile-aaaaaaaa").exists());
    }

    #[test]
    fn a_deleted_profile_goes_at_once_and_its_leftovers_too() {
        let root = Folder::new("discard");
        let gone = |what: &str| {
            let start = Instant::now();
            while std::fs::read_dir(&root.0).unwrap().count() > 1 {
                assert!(start.elapsed() < Duration::from_secs(5), "{what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let kept = root.with("profile-kept");
        let dir = root.with("profile-work");
        root.with("profile-work/Cache");
        discard(&dir).unwrap();
        assert!(!dir.exists());
        gone("the renamed folder");
        root.with(".discarded-profile-old-1/Cache");
        sweep(&root.0);
        gone("one a quit left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |dir: &Path, m| std::fs::set_permissions(dir, std::fs::Permissions::from_mode(m)).unwrap();
            // Nothing can be taken out of a folder that can't be written, as while Chromium fills one.
            let dir = root.with(".discarded-profile-busy-1");
            root.with(".discarded-profile-busy-1/Cache");
            mode(&dir, 0o500);
            sweep(&root.0);
            std::thread::sleep(Duration::from_millis(200));
            assert!(dir.exists());
            mode(&dir, 0o700);
            gone("one that was busy");
        }
        assert!(kept.exists());
        assert_eq!(discard(&dir).unwrap_err().kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn an_app_leaves_only_with_the_engine_it_was_tried_with() {
        let (source, sum) = ("https://x/index.json", "sha256:00");
        assert!(fit("", "", true), "with no browser at all");
        assert!(fit(source, sum, true));
        assert!(fit(source, "local", false));
        for trust in ["", "local", "sha256:", "publisher:7WYP3LRDL8"] {
            assert!(!fit(source, trust, true), "{trust}");
        }
        assert!(!fit(source, "", false), "which would be OpenCode's");
    }

    #[test]
    fn a_wheel_steps_as_far_as_the_client_went() {
        for (zoom, steps) in [
            (1.0, 0),
            (1.1, 1),
            (1.5, 3),
            (5.0, 9),
            (0.9, -1),
            (0.67, -4),
            (0.25, -7),
        ] {
            assert_eq!(presets(zoom), steps, "{zoom}");
        }
    }

    #[test]
    fn an_error_is_its_message() {
        assert_eq!(said(&json!({ "code": -32000, "message": "no" })), "no");
        assert_eq!(said(&json!("odd")), "\"odd\"");
    }
}
