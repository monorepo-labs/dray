//! What Dray's build of the engine adds: profiles that last, a few calls of its own, and pop-ups
//! that keep their opener. The app speaks to all three over the wire as it is, so its client crate
//! is OpenCode's unmodified: a profile travels as a `Preview` context, a call inside
//! `Page.getLayoutMetrics`' params, which Chromium itself takes none of.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use cef::rc::Rc as _;
use cef::{
    AudioHandler, Browser, BrowserHost, Callback, CefString, Client, CommandHandler,
    ContextMenuHandler, DialogHandler, DisplayHandler, DownloadHandler, FindHandler, Frame,
    FrameHandler, ImplBrowser, ImplBrowserHost, ImplCallback, ImplClient, ImplDisplayHandler,
    ImplDevToolsMessageObserver, ImplPreferenceManager, ImplValue, WrapDevToolsMessageObserver, wrap_dev_tools_message_observer, DevToolsMessageObserver,
    ImplFrame, ImplFrameHandler, ImplLifeSpanHandler, ImplLoadHandler, ImplNavigationEntry,
    ImplRenderHandler, ImplRequestHandler, ImplResourceRequestHandler, JsdialogHandler,
    LifeSpanHandler, LoadHandler, PaintElementType, PermissionHandler, ProcessId, ProcessMessage,
    Rect, RenderHandler, Request, RequestContext, RequestHandler, ResourceRequestHandler, Response,
    ReturnValue, RuntimeStyle, WindowInfo, WrapClient, WrapLifeSpanHandler, WrapRenderHandler,
    WrapRequestHandler, WrapResourceRequestHandler, wrap_client, wrap_life_span_handler,
    wrap_render_handler, wrap_request_handler, wrap_resource_request_handler,
};
#[cfg(target_os = "linux")]
use cef::{CefStringVisitor, ImplCefStringVisitor, WrapCefStringVisitor, wrap_string_visitor};
use serde_json::{Value, json};

use crate::output::Output;
use crate::wire::{ContextKind, EngineMsg, ExtensionMenuGroup, ExtensionMenuItem, ExtensionMenuItemKind};

/// `ContextKind::Preview { workspace }` of a lasting profile: this, then its folder's name.
const PROFILE: &str = "dray-profile:";

static PROFILES: OnceLock<PathBuf> = OnceLock::new();

/// Where the profiles' folders go. Chromium takes a profile only as a direct child of its root.
pub fn set_root(root: PathBuf) {
    let _ = PROFILES.set(root);
}

/// The folder name of a lasting profile's context. One that isn't a plain name is no profile, so
/// it stays a throwaway preview rather than reaching outside the root.
pub fn profile(context: &ContextKind) -> Option<&str> {
    let ContextKind::Preview { workspace, .. } = context else { return None };
    folder_name(workspace)
}

/// As [`profile`], of `ContextKind::Preview { workspace }`.
pub fn folder_name(workspace: &str) -> Option<&str> {
    let name = workspace.trim().strip_prefix(PROFILE)?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    // `Default` is OpenCode's own shared profile, whose cookies stay apart from these.
    (!name.is_empty() && name.len() <= 100 && name.chars().all(plain) && !name.eq_ignore_ascii_case("default"))
        .then_some(name)
}

pub fn is_profile(context: &ContextKind) -> bool {
    profile(context).is_some()
}

/// As [`is_profile`], of a tab known by `permissions::context_scope_id`.
pub fn is_profile_scope(scope: Option<&str>) -> bool {
    scope.is_some_and(|s| s.strip_prefix("preview:").is_some_and(|s| s.starts_with(PROFILE)))
}

/// A file a web page made, as an invoice or a report opens in a window of its own.
pub fn is_page_blob(url: &str) -> bool {
    ["blob:https://", "blob:http://"].iter().any(|p| url.starts_with(p))
}

/// The profile's folder, or None for every other context.
pub fn cache_path(context: &ContextKind) -> Option<PathBuf> {
    folder(profile(context)?)
}

/// A profile's folder, by name.
pub fn folder(name: &str) -> Option<PathBuf> {
    Some(PROFILES.get()?.join(name))
}

/// A lasting profile's own context.
pub fn context_for(folder: &str) -> ContextKind {
    ContextKind::Preview { workspace: format!("{PROFILE}{folder}"), grant: "dray".into() }
}

/// The preferences `Default` gets. A preview's stricter ones turn off QUIC and secure DNS too.
pub fn apply_prefs(ctx: &RequestContext) -> bool {
    crate::context::disable_non_proxied_udp(ctx);
    crate::permissions::block_device_permission_guards(ctx);
    crate::context::lock_chrome_services(ctx)
}

/// What this build answers to `hello`. Raise it when a call's shape changes.
pub const VERSION: u32 = 2;

/// The page calls Dray makes that are refused otherwise: a page shown, or shot, at a set size;
/// `dray browser press`, whose clipboard keys `browser_policy` turns away; a close the page may
/// refuse; and `dray browser eval`, which means the page itself where the ledger wants a frame's
/// context named.
pub const PASSED: [&str; 5] = [
    "Emulation.setDeviceMetricsOverride",
    "Emulation.clearDeviceMetricsOverride",
    "Input.dispatchKeyEvent",
    "Page.close",
    "Runtime.evaluate",
];

/// The one of [`PASSED`] the reader sends too, and it reaches an extension's page as any other.
pub const READERS: &str = "Input.dispatchKeyEvent";

/// Chromium's own range is wider, and a page at 20% or 500% is already past reading.
pub const ZOOM_LEVELS: (f64, f64) = (-5.0, 7.0);

/// Dray's call inside a typed one, or None where it is only `Page.getLayoutMetrics`.
pub fn call(method: &str, params: &Value) -> Option<Value> {
    (method == "Page.getLayoutMetrics").then(|| params.get("dray").cloned()).flatten()
}

/// A page's zoom after a call, as a factor.
pub fn factor(level: f64) -> f64 {
    1.2f64.powf(level)
}

wrap_client! {
    // DevTools' window. Its own, or CEF gives it the page's, whose handlers then run for both.
    struct DevToolsClient {
        tab: u64,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(DevToolsLifeSpan::new(self.tab))
        }
    }
}

wrap_life_span_handler! {
    struct DevToolsLifeSpan {
        tab: u64,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            DEV_TOOLS.lock().unwrap().insert(self.tab, browser.clone());
            to_front(browser);
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            DEV_TOOLS.lock().unwrap().remove(&self.tab);
        }
    }
}

/// Each tab's open DevTools.
static DEV_TOOLS: Mutex<BTreeMap<u64, Browser>> = Mutex::new(BTreeMap::new());

/// Opens a tab's DevTools in a window of its own, or brings the open one to the front.
pub fn show_dev_tools(tab: u64, host: &BrowserHost) {
    let open = DEV_TOOLS.lock().unwrap().get(&tab).cloned();
    if let Some(open) = open {
        to_front(&open);
    }
    let info = WindowInfo { runtime_style: RuntimeStyle::ALLOY, ..WindowInfo::default() };
    // Windows' default style makes a window nobody can see.
    #[cfg(windows)]
    let info = info.set_as_popup(Default::default(), "DevTools");
    // CEF gives an open one the focus.
    host.show_dev_tools(Some(&info), Some(&mut DevToolsClient::new(tab)), None, None);
}

/// Its own window manager brings a window forward elsewhere. On a Mac the engine is no program in
/// the Dock, so nobody does.
fn to_front(browser: &Browser) {
    #[cfg(target_os = "macos")]
    if let Some(host) = browser.host() {
        crate::mac_windows::front(host.window_handle());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = browser;
}

/// How long Chromium has to shut down, which takes it under a second.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(10);

/// The app's last connection, and whether it still holds.
static APP: Mutex<(u64, bool)> = Mutex::new((0, false));

pub fn app_is_back(connection: u64) {
    *APP.lock().unwrap() = (connection, true);
}

/// The main loop ends the engine a while after its app left. Should something hold that loop, this
/// ends it all the same, so that nothing of the engine outlives its app.
pub fn app_left(connection: u64) {
    let gone = {
        let mut app = APP.lock().unwrap();
        if app.0 == connection {
            app.1 = false;
        }
        *app
    };
    if gone == (connection, false) {
        end_after(crate::RECONNECT_GRACE + SHUTDOWN_WAIT, move || *APP.lock().unwrap() == gone);
    }
}

/// Ends the process if it is still here after `wait`.
pub fn ends_within(wait: Duration) {
    end_after(wait, || true);
}

fn end_after(wait: Duration, still: impl Fn() -> bool + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        if still() {
            // Nothing printed: the app that read it is gone, and `eprintln!` panics on that. No exit
            // handlers: one of Chromium's may be what it is stuck in. No abort either, which macOS and
            // Windows report to the person as a crash.
            #[cfg(unix)]
            // SAFETY: ends the process, whatever its threads are at.
            unsafe {
                libc::_exit(0)
            };
            #[cfg(windows)]
            // SAFETY: as above, of this process's own handle.
            unsafe {
                use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
                let _ = TerminateProcess(GetCurrentProcess(), 0);
            }
        }
    });
}

/// The group of a page's menu that holds what the client has no command for. It travels as an
/// extension's, whose picked item comes back by its id.
pub const MENU: &str = "dray-menu";

/// What Chromium's own menu offers and [`run_menu`] does, as `edit` flags say it can be.
pub fn menu(edit: u32) -> ExtensionMenuGroup {
    use cef::sys::cef_context_menu_edit_state_flags_t as Can;
    let item = |id: &str, enabled| ExtensionMenuItem {
        id: id.into(),
        title: String::new(),
        kind: ExtensionMenuItemKind::Normal,
        checked: false,
        enabled,
        children: Vec::new(),
    };
    ExtensionMenuGroup {
        ext_id: MENU.into(),
        title: String::new(),
        items: vec![
            item("undo", edit & Can::CM_EDITFLAG_CAN_UNDO.0 as u32 != 0),
            item("redo", edit & Can::CM_EDITFLAG_CAN_REDO.0 as u32 != 0),
            item("print", true),
            item("source", true),
        ],
    }
}

/// Does what a picked item of [`menu`] says.
pub fn run_menu(id: &str, browser: &Browser, host: &BrowserHost) {
    let field = || browser.focused_frame().or_else(|| browser.main_frame());
    match id {
        "undo" => field().iter().for_each(ImplFrame::undo),
        "redo" => field().iter().for_each(ImplFrame::redo),
        "print" => host.print(),
        "source" => browser.main_frame().iter().for_each(show_source),
        _ => {}
    }
}

#[cfg(not(target_os = "linux"))]
fn show_source(page: &Frame) {
    page.view_source();
}

/// As `view_source` does it, but for the wait: CEF's stops every page until `xdg-open` is done,
/// which can be when the editor is closed.
#[cfg(target_os = "linux")]
fn show_source(page: &Frame) {
    page.source(Some(&mut ShowSource::new()));
}

#[cfg(target_os = "linux")]
wrap_string_visitor! {
    struct ShowSource;

    impl CefStringVisitor {
        fn visit(&self, source: Option<&CefString>) {
            let source = source.map(CefString::to_string).unwrap_or_default();
            std::thread::spawn(move || {
                if let Err(error) = open_text(&source) {
                    eprintln!("page source not shown: {error}");
                }
            });
        }
    }
}

/// Opens `text` in the system's text editor, from a file only this user can read.
#[cfg(target_os = "linux")]
fn open_text(text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    static OPENED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nth = OPENED.fetch_add(1, Ordering::Relaxed);
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let name = format!("page-source-{}-{nth}.txt", since.unwrap_or_default().as_nanos());
    let path = std::env::temp_dir().join(name);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
    file.write_all(text.as_bytes())?;
    drop(file);
    std::process::Command::new("xdg-open").arg(&path).status().map(drop)
}

// Pop-ups. `window.open` has to answer the page at once, with the window that will be the tab, or
// a sign-in that posts back to its opener has nobody to post to. The app is who makes tabs, so
// CEF's own pop-up is kept, its first request held, until the app opens a tab for it: that tab's
// client then takes this one's place, and sees the page from its first event.

/// `ContextKind::Preview { grant }` of a tab opened for a pop-up: this, then its opener's id.
const POPUP: &str = "dray-popup:";

/// How long a pop-up waits for its tab. The app opens one within a frame or two.
const UNCLAIMED: Duration = Duration::from_secs(5);

static POPUPS: Mutex<Vec<Popup>> = Mutex::new(Vec::new());
/// Whether tabs draw through shared textures, which a pop-up has to be made with.
static SHARED_TEXTURE: AtomicBool = AtomicBool::new(false);

pub fn set_shared_texture(on: bool) {
    SHARED_TEXTURE.store(on, Ordering::Relaxed);
}

/// What stands in for a pop-up's tab, shared by every handler its stand-in client hands out.
#[derive(Default)]
pub struct Waiting {
    client: Mutex<Option<Client>>,
    /// The page's first requests; None once it may load.
    held: Mutex<Option<Vec<Callback>>>,
}

pub struct Popup {
    link: Arc<Waiting>,
    opener: u64,
    url: String,
    born: Instant,
    /// None until CEF made it, and again once it closed.
    pub browser: Option<Browser>,
    closed: bool,
}

/// The opener's tab id, where the app is opening a tab for a pop-up.
pub fn opener(context: &ContextKind) -> Option<u64> {
    let ContextKind::Preview { grant, .. } = context else { return None };
    is_profile(context).then(|| grant.trim().strip_prefix(POPUP)?.parse().ok()).flatten()
}

/// Rewrites a pop-up CEF is about to make into one of ours. Its tab is asked for once it exists.
pub fn adopt(opener: u64, url: String, background: bool, out_tx: Output, window: &mut WindowInfo, client: &mut Option<Client>) {
    let link = Arc::new(Waiting { client: Mutex::default(), held: Mutex::new(Some(Vec::new())) });
    *window = WindowInfo::default().set_as_windowless(Default::default());
    window.shared_texture_enabled = i32::from(SHARED_TEXTURE.load(Ordering::Relaxed));
    *client = Some(PopupClient::new(link.clone(), opener, url.clone(), background, out_tx));
    POPUPS.lock().unwrap().push(Popup { link, opener, url, born: Instant::now(), browser: None, closed: false });
}

/// Takes out the pop-up `opener` is waiting on: the one at `url`, else its oldest.
pub fn take(opener: u64, url: &str) -> Option<Popup> {
    let mut popups = POPUPS.lock().unwrap();
    let waiting = |p: &Popup| p.opener == opener && (p.closed || p.browser.is_some());
    let at = popups
        .iter()
        .position(|p| waiting(p) && p.url == url)
        .or_else(|| popups.iter().position(waiting))?;
    Some(popups.remove(at))
}

/// The link each tab is opening in a new one, and whether that goes behind.
static OPENING: Mutex<BTreeMap<u64, (String, bool)>> = Mutex::new(BTreeMap::new());

/// Has a page open one of its links in a new tab, by clicking a copy of it.
///
/// The page and not the app, or the load counts as an address the reader typed: another site is
/// then sent its `SameSite=Strict` cookies, which a link must never do, and no site is told where
/// the click came from. The copy keeps the link's own say on that. CEF names the address and not
/// the link, so where links to it disagree, or none is found, no site is told. The copy is never
/// in the page, so none of the page's click handlers see it.
pub fn open_link(tab: u64, frame: &mut Frame, url: String, behind: bool) {
    let script = link_opener(&url);
    OPENING.lock().unwrap().insert(tab, (url, behind));
    frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
}

/// Whether the pop-up `tab` is making is the link it was told to open, and then whether it goes
/// behind.
pub fn opened_link(tab: u64, url: &str) -> Option<bool> {
    let mut opening = OPENING.lock().unwrap();
    opening.get(&tab).filter(|(link, _)| link == url)?;
    opening.remove(&tab).map(|(_, behind)| behind)
}

fn link_opener(url: &str) -> String {
    let url = serde_json::to_string(url).unwrap_or_default();
    format!(
        "(() => {{ const url = {url}; const links = [...document.links].filter((l) => l.href === url); \
         const says = (l) => l.relList.contains('noreferrer') + l.referrerPolicy; \
         const link = links.every((l) => says(l) === says(links[0])) && links[0]; \
         const copy = document.createElement('a'); copy.href = url; copy.target = '_blank'; \
         copy.rel = link ? link.rel + ' noopener' : 'noreferrer'; \
         if (link) copy.referrerPolicy = link.referrerPolicy; copy.click(); }})()"
    )
}

/// Drops the pop-ups nobody claimed, answering the browsers still to close.
pub fn expired(now: Instant) -> Vec<Browser> {
    let mut popups = POPUPS.lock().unwrap();
    let mut out = Vec::new();
    popups.retain_mut(|p| {
        let keep = now.duration_since(p.born) < UNCLAIMED;
        if !keep {
            out.extend(p.browser.take());
        }
        keep
    });
    out
}

/// How long after it opened a pop-up a page may begin to wait, and how often it is told to go on.
const WAITS: Duration = Duration::from_secs(5);
const NUDGE: Duration = Duration::from_millis(50);

/// The tabs that opened a pop-up of late: since when, and when each was last told to go on.
static OPENERS: Mutex<Vec<(u64, Instant, Option<Instant>)>> = Mutex::new(Vec::new());

/// The tabs to tell to go on. While any extension is on, Chromium has every new page wait for a
/// debugger, and a page that opens a pop-up stands still with it. The extensions' host lets the
/// pop-up go, which leaves its opener waiting, and nothing says so.
pub fn stuck_openers(now: Instant) -> Vec<u64> {
    let mut openers = OPENERS.lock().unwrap();
    openers.retain(|(_, since, _)| now.duration_since(*since) < WAITS);
    let due = openers.iter_mut().filter(|(_, _, told)| told.is_none_or(|t| now.duration_since(t) >= NUDGE));
    due.map(|(opener, _, told)| {
        *told = Some(now);
        *opener
    })
    .collect()
}

/// Lets a page run that waits for a debugger. It does nothing to one that doesn't.
pub fn go_on(host: &BrowserHost) {
    const ID: i32 = crate::frame_authority::INTERNAL_ID_BASE + 499_999_999;
    let msg = json!({ "id": ID, "method": "Runtime.runIfWaitingForDebugger" }).to_string();
    host.send_dev_tools_message(Some(msg.as_bytes()));
}

impl Popup {
    /// Puts the tab's own client behind the pop-up's.
    pub fn attach(&self, client: Client) {
        *self.link.client.lock().unwrap() = Some(client);
    }

    /// Lets the page load, once its tab is ready to hear about it.
    pub fn release(&self) {
        for callback in self.link.held.lock().unwrap().take().unwrap_or_default() {
            callback.cont();
        }
    }

    /// Tells the tab's handlers what they missed. A page with nothing to fetch (`about:blank`, then
    /// written into by its opener) is already loaded by now.
    pub fn catch_up(&self, browser: &Browser) {
        let Some(client) = self.link.client.lock().unwrap().clone() else { return };
        let mut browser = browser.clone();
        let Some(host) = browser.host() else { return };
        host.notify_screen_info_changed();
        host.was_resized();
        host.invalidate(PaintElementType::VIEW);
        let mut frame = browser.main_frame();
        if let Some(handler) = client.frame_handler() {
            handler.on_main_frame_changed(Some(&mut browser.clone()), None, frame.as_mut());
        }
        if let (Some(display), Some(entry)) = (client.display_handler(), host.visible_navigation_entry()) {
            let url = CefString::from(&entry.url());
            if !url.to_string().is_empty() {
                display.on_address_change(Some(&mut browser.clone()), frame.as_mut(), Some(&url));
            }
            let title = CefString::from(&entry.title());
            if !title.to_string().is_empty() {
                display.on_title_change(Some(&mut browser.clone()), Some(&title));
            }
        }
        if let Some(load) = client.load_handler() {
            let (loading, back, forward) = (browser.is_loading(), browser.can_go_back(), browser.can_go_forward());
            load.on_loading_state_change(Some(&mut browser), loading, back, forward);
        }
    }
}

/// The tab's handler once there is a tab, else `$else`.
macro_rules! inner {
    ($self:ident . $get:ident) => {
        inner!($self.$get, None)
    };
    ($self:ident . $get:ident, $else:expr) => {{
        let client = $self.link.client.lock().unwrap().clone();
        match client {
            Some(client) => client.$get(),
            None => $else,
        }
    }};
}

wrap_client! {
    struct PopupClient {
        link: Arc<Waiting>,
        opener: u64,
        url: String,
        background: bool,
        out_tx: Output,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            inner!(self.render_handler, Some(PopupRender::new()))
        }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            inner!(self.life_span_handler, Some(PopupLifeSpan::new(
                self.link.clone(), self.opener, self.url.clone(), self.background, self.out_tx.clone(),
            )))
        }
        fn request_handler(&self) -> Option<RequestHandler> {
            inner!(self.request_handler, Some(PopupRequest::new(self.link.clone())))
        }
        fn display_handler(&self) -> Option<DisplayHandler> {
            inner!(self.display_handler)
        }
        fn audio_handler(&self) -> Option<AudioHandler> {
            inner!(self.audio_handler)
        }
        fn load_handler(&self) -> Option<LoadHandler> {
            inner!(self.load_handler)
        }
        fn download_handler(&self) -> Option<DownloadHandler> {
            inner!(self.download_handler)
        }
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            inner!(self.jsdialog_handler)
        }
        fn permission_handler(&self) -> Option<PermissionHandler> {
            inner!(self.permission_handler)
        }
        fn dialog_handler(&self) -> Option<DialogHandler> {
            inner!(self.dialog_handler)
        }
        fn find_handler(&self) -> Option<FindHandler> {
            inner!(self.find_handler)
        }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            inner!(self.context_menu_handler)
        }
        fn frame_handler(&self) -> Option<FrameHandler> {
            inner!(self.frame_handler)
        }
        fn command_handler(&self) -> Option<CommandHandler> {
            inner!(self.command_handler)
        }
        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let client = self.link.client.lock().unwrap().clone();
            client.map_or(0, |c| c.on_process_message_received(browser, frame, source_process, message))
        }
    }
}

wrap_render_handler! {
    // A size to lay out at until the tab says its own. CEF aborts without a handler.
    struct PopupRender;

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                *rect = Rect { x: 0, y: 0, width: 800, height: 600 };
            }
        }
    }
}

wrap_life_span_handler! {
    struct PopupLifeSpan {
        link: Arc<Waiting>,
        opener: u64,
        url: String,
        background: bool,
        out_tx: Output,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            OPENERS.lock().unwrap().push((self.opener, Instant::now(), None));
            if let Some(p) = POPUPS.lock().unwrap().iter_mut().find(|p| Arc::ptr_eq(&p.link, &self.link)) {
                p.browser = browser.cloned();
            }
            let _ = self.out_tx.send(EngineMsg::PopupOpen {
                tab_id: self.opener,
                url: self.url.clone(),
                background: self.background,
            });
        }

        // Kept, so the tab already on its way closes instead of opening the page again.
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            if let Some(p) = POPUPS.lock().unwrap().iter_mut().find(|p| Arc::ptr_eq(&p.link, &self.link)) {
                p.browser = None;
                p.closed = true;
            }
        }
    }
}

wrap_request_handler! {
    struct PopupRequest {
        link: Arc<Waiting>,
    }

    impl RequestHandler {
        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(PopupResource::new(self.link.clone()))
        }
    }
}

wrap_resource_request_handler! {
    // Holds the page's first request for its tab. It stays that request's handler to the end, so
    // it keeps the rules a tab's has on where one may lead.
    struct PopupResource {
        link: Arc<Waiting>,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            callback: Option<&mut Callback>,
        ) -> ReturnValue {
            use cef::ImplRequest;
            let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
            if !browser_policy::subresource_allowed(&url, &[]) {
                return ReturnValue::CANCEL;
            }
            match (self.link.held.lock().unwrap().as_mut(), callback) {
                (Some(held), Some(callback)) => {
                    held.push(callback.clone());
                    ReturnValue::CONTINUE_ASYNC
                }
                _ => ReturnValue::CONTINUE,
            }
        }

        fn on_resource_redirect(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _response: Option<&mut Response>,
            new_url: Option<&mut CefString>,
        ) {
            if let Some(target) = new_url
                && !browser_policy::subresource_allowed(&target.to_string(), &[])
            {
                *target = CefString::from("");
            }
        }
    }
}

// Extensions, which `crate::extensions::profiles` runs in each lasting profile.

thread_local! {
    static CONTEXT: std::cell::RefCell<Option<RequestContext>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` with [`extension_context`] answering this profile's.
pub fn in_context<T>(context: &RequestContext, f: impl FnOnce() -> T) -> T {
    let before = CONTEXT.replace(Some(context.clone()));
    let out = f();
    CONTEXT.set(before);
    out
}

/// The context whose preferences say what an extension may do.
pub fn extension_context() -> Option<RequestContext> {
    CONTEXT.with_borrow(Clone::clone).or_else(cef::request_context_get_global_context)
}

/// Has Chromium call `folder` its last used profile, which is where DevTools' `Extensions.*` go;
/// none for the empty name.
pub fn set_last_used(folder: &str) -> bool {
    let Some(prefs) = cef::preference_manager_get_global() else { return false };
    let Some(mut value) = cef::value_create() else { return false };
    let mut error = CefString::from(" ");
    value.set_string(Some(&CefString::from(folder)));
    prefs.set_preference(Some(&CefString::from("profile.last_used")), Some(&mut value), Some(&mut error)) != 0
}

/// DevTools' names for the profiles, by folder.
static CONTEXT_IDS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// The answer to [`ask_context_id`], once.
pub fn context_id(folder: &str) -> Option<String> {
    CONTEXT_IDS.lock().unwrap().remove(folder)
}

/// Asks what DevTools calls a profile, of an empty page made for it. The caller closes that.
pub fn ask_context_id(folder: &str, context: &mut RequestContext, events: Sender<crate::Event>) -> Option<Browser> {
    CONTEXT_IDS.lock().unwrap().remove(folder);
    let window = WindowInfo::default().set_as_windowless(Default::default());
    let mut client = AskingClient::new(());
    let settings = cef::BrowserSettings { windowless_frame_rate: 1, ..Default::default() };
    let blank = CefString::from("about:blank");
    let browser = cef::browser_host_create_browser_sync(
        Some(&window), Some(&mut client), Some(&blank), Some(&settings), None, Some(context),
    )?;
    made_browser();
    let host = browser.host()?;
    host.was_hidden(1);
    let registered = Arc::new(Mutex::new(None));
    let mut answer = ContextIdAnswer::new(folder.to_owned(), events, registered.clone());
    *registered.lock().unwrap() = host.add_dev_tools_message_observer(Some(&mut answer));
    host.send_dev_tools_message(Some(br#"{"id":1,"method":"Target.getTargetInfo"}"#));
    Some(browser)
}

wrap_client! {
    struct AskingClient {
        _none: (),
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(PopupRender::new())
        }
    }
}

wrap_dev_tools_message_observer! {
    struct ContextIdAnswer {
        folder: String,
        events: Sender<crate::Event>,
        // Its registration, kept for as long as the page is there.
        _registered: Arc<Mutex<Option<cef::Registration>>>,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            message_id: ::std::os::raw::c_int,
            _success: ::std::os::raw::c_int,
            result: Option<&[u8]>,
        ) {
            let answer: Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or_default();
            if message_id == 1 && let Some(id) = answer["targetInfo"]["browserContextId"].as_str() {
                CONTEXT_IDS.lock().unwrap().insert(self.folder.clone(), id.to_owned());
                let _ = self.events.send(crate::Event::Pump(0));
            }
        }
    }
}

/// Chromium numbers its tabs in one row for every profile, and an extension host finds its own by
/// trying numbers. The newest one seen, and how many browsers were made since.
static TAB_IDS: Mutex<(i32, i32)> = Mutex::new((0, 0));
const MAX_TAB_IDS: i32 = 512;

/// Counts a browser made.
pub fn made_browser() {
    TAB_IDS.lock().unwrap().1 += 1;
}

/// Notes a tab number Chromium gave.
pub fn saw_tab_id(id: i32) {
    let mut ids = TAB_IDS.lock().unwrap();
    if id > ids.0 {
        *ids = (id, 0);
    }
}

/// The numbers to try for tabs opened around `known` or since, or long before it too.
pub fn tab_ids(known: i32, older: bool) -> std::ops::RangeInclusive<i32> {
    let (newest, since) = *TAB_IDS.lock().unwrap();
    window_of_ids(known, newest, since, older)
}

fn window_of_ids(known: i32, newest: i32, since: i32, older: bool) -> std::ops::RangeInclusive<i32> {
    let end = known.max(newest).saturating_add(32).saturating_add(since.saturating_mul(2));
    let start = if older { 1 } else { known.saturating_sub(16) };
    start.max(end.saturating_sub(MAX_TAB_IDS)).max(1)..=end
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::window_of_ids;

    use super::link_opener;

    #[test]
    fn a_link_address_cannot_break_out_of_the_script_that_opens_it() {
        let script = link_opener("https://x.test/?q=\"+alert(1)+\"\\");
        assert!(
            script.contains(r#"const url = "https://x.test/?q=\"+alert(1)+\"\\";"#),
            "{script}"
        );
    }

    #[test]
    fn the_numbers_to_try_for_a_tab_reach_past_what_other_profiles_opened() {
        assert_eq!(window_of_ids(100, 100, 0, false), 84..=132);
        assert_eq!(window_of_ids(100, 300, 5, false), 84..=342, "another profile is further on");
        assert_eq!(window_of_ids(3, 0, 0, false), 1..=35);
        assert_eq!(window_of_ids(100, 300, 5, true), 1..=342, "one from before the first extension");
        assert_eq!(window_of_ids(10, 5000, 0, false), 4520..=5032, "never more than Chromium answers at once");
        assert_eq!(*window_of_ids(i32::MAX, i32::MAX, i32::MAX, false).end(), i32::MAX);
    }

    /// A password manager's menu is a frame in a frame. Chromium tells of the outer one alone as
    /// the page goes, and agents would get no picture of that tab again.
    #[test]
    fn a_menu_in_a_frame_goes_with_the_frame() {
        let mut ledger = crate::frame_authority::EngineCdpLedger::default();
        let main = json!({ "frame": { "id": "main", "url": "https://x.test/" } });
        ledger.observe_event("Page.frameNavigated", &main, None);
        let mut attach = |of: Option<&str>, parent: &str, id: &str| {
            let url = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/menu.html";
            let target = json!({ "type": "iframe", "targetId": id, "parentFrameId": parent, "url": url });
            let params = json!({ "sessionId": format!("of {id}"), "targetInfo": target, "waitingForDebugger": true });
            ledger.observe_event("Target.attachedToTarget", &params, of);
        };
        attach(None, "main", "outer");
        attach(Some("of outer"), "outer", "inner");
        attach(None, "main", "other");
        let gone = |id: &str| json!({ "sessionId": format!("of {id}"), "targetId": id });
        ledger.observe_event("Target.detachedFromTarget", &gone("outer"), None);
        assert!(ledger.has_excluded(), "the other one is still there");
        ledger.observe_event("Target.detachedFromTarget", &gone("other"), None);
        assert!(!ledger.has_excluded());
    }
}
