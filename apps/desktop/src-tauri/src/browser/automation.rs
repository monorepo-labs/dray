//! Driving a session's tabs for `dray browser`: the agent's half of the
//! browser, with agent-browser's verbs.
//!
//! No agent-browser and no debug port. Every tab has a DevTools channel of
//! its own, so each action is a few CDP calls on the agent's tab (`DRIVEN`),
//! and an agent can reach no other session's pages because the session is the
//! only address there is. Pointer and key actions go through Chromium's real
//! input path (`Input.dispatch*`) rather than `element.click()`, so what the
//! agent does is what a person's click does; reads and locators are page
//! JavaScript.
//!
//! **Two browsers sit under this one file**, and the module that includes it
//! is the seam: CEF's tabs inside the Mac app (`cef/cef.rs`), and a headless
//! Chromium on a server (`headless.rs`). Each answers the functions imported
//! from `super` below and nothing else, so the grammar and `HELPERS_JS` are one
//! copy for both. See HEADLESS-PLAN.md.

use super::{
    activate_tab, active_id, asleep, awake, browser_dir, close_tab, cover, emit, nav, open_url, relayout,
    reveal_for_input, send_cdp, set_zoom, tab_state, tabs_of, touch, uncover,
};
use base64::Engine;
use dray_proto::{BrowserAction, Get, Is, Locator};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering as AtomicOrdering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

pub(super) type Reply = Result<Value, String>;
/// Text for the agent, and the same answer as JSON.
type Answer = Result<(String, Value), String>;

static NEXT_ID: AtomicI32 = AtomicI32::new(1);
/// Replies land on the UI thread keyed by (browser, message id); the caller
/// waits on the other end of its channel.
static PENDING: Mutex<Option<HashMap<(i32, i32), Waiting>>> = Mutex::new(None);

/// When each tab's main frame last committed a new document (`navigated`).
static COMMITTED: Mutex<Option<HashMap<i32, Instant>>> = Mutex::new(None);

struct Waiting {
    tx: oneshot::Sender<Reply>,
    /// A `Page.captureScreenshot`, which a navigation can swallow (`navigated`).
    capture: bool,
}
/// What each tab's page logged since `console`/`errors` last drained it.
static CONSOLE: Mutex<Option<HashMap<i32, Vec<(bool, String)>>>> = Mutex::new(None);
/// The size `set viewport`/`set device` asked for, per session. Only
/// `screenshot` reads it: the widget stays the pane's size and the page is
/// laid out at this size for the capture alone.
///
/// It used to ride an event into the pane's own viewport store as well, so
/// the device bar would show what the agent set — and that store is what
/// puts the stage into device-preview layout, centred and padded inside the
/// pane. So an agent sizing one capture left the reader's page letterboxed
/// for the rest of the session, with the bar that explains it closed and
/// nothing clearing it (DRA-233). The override below is what sizes a
/// capture; shrinking the widget was never part of it.
static VIEWPORT: Mutex<Option<HashMap<String, (u32, u32)>>> = Mutex::new(None);
/// A laptop, since nearly everything looked at through here is a page built
/// for one; the pane itself is a third of a window and lays a page out at
/// phone breakpoints.
const DEFAULT_VIEWPORT: (u32, u32) = (1440, 900);
/// One capture at a time: the override is tab-wide, so two overlapping
/// screenshots would clear each other's, and requests off the socket are
/// not serialized. ponytail: one lock app-wide, per-tab if captures ever
/// queue behind each other.
pub(super) static CAPTURING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// The recordings under way, one per session at most.
static RECORDING: Mutex<std::collections::BTreeMap<String, Recording>> =
    Mutex::new(std::collections::BTreeMap::new());
/// The tab a screenshot is laying out at its own size, kept off the pane like
/// a recorded tab: the reader may pick it mid-shot, before the pane's cover
/// for it lands.
static SHOT_TAB: Mutex<Option<i32>> = Mutex::new(None);
/// Every tab a recording has laid out, for `navigated`.
static RECORDED: Mutex<Option<HashSet<i32>>> = Mutex::new(None);

struct Recording {
    tab: i32,
    /// The size the page is laid out at, which the parked view takes too.
    size: (u32, u32),
    /// The shutter it opened, closed again by `record stop`.
    shot: u64,
    /// Frames are dropped while set: a screenshot of this tab is laying it
    /// out at its own size, which is not what the video is of.
    paused: bool,
    /// Bumped on every pause, so a capture asked for before one and answered
    /// after it is refused even once `paused` is down again.
    layout: u64,
    /// The tab closed. The recording stays for `record stop`; `film` quits.
    closed: bool,
    recorder: crate::recording::Recorder,
}
/// One repaint's worth of time, spent at all three edges of a shot, each
/// one a frame where the wrong thing would otherwise be on screen: after
/// the view is hidden, since hiding lands on the window's next frame and
/// the override must not paint into one still holding it; after the
/// override goes on, or the shot catches the layout half-moved; and after
/// it comes off, or the view is handed back still showing the size it was
/// photographed at, which is this whole dance's own reflow arriving at the
/// end instead of the start. The first and last are the Mac's alone and
/// spent in its `cover`/`uncover`.
pub(super) const SETTLE: Duration = Duration::from_millis(150);

const TIMEOUT: Duration = Duration::from_secs(30);
pub(super) const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
/// Snapshots and page text are for a model to read; past this they cost more
/// than they say.
const MAX_TEXT: usize = 40_000;
const MAX_CONSOLE: usize = 200;

/// A ring where a recorded click lands, fading out after. Pointer events
/// off, so it never takes the click it marks.
const CLICK_MARK_JS: &str = "((x, y) => { const d = document.createElement('div'); \
  d.style.cssText = `position:fixed;left:${x - 16}px;top:${y - 16}px;width:32px;height:32px;box-sizing:border-box;\
border-radius:50%;background:rgba(250,204,21,.35);border:3px solid rgba(234,179,8,.95);pointer-events:none;\
z-index:2147483647;transition:transform .6s ease-out,opacity .6s ease-out`; \
  document.documentElement.appendChild(d); \
  setTimeout(() => { d.style.transform = 'scale(2)'; d.style.opacity = '0'; }, 250); \
  setTimeout(() => d.remove(), 900); })";

/// The pane's device presets, by name. Duplicated from `VIEWPORT_PRESETS`
/// in browser.ts, since the refusal for an unknown name has to come from
/// here; a test holds the two together.
const DEVICES: &[(&str, u32, u32)] = &[
    ("iPhone SE", 375, 667),
    ("iPhone 15", 393, 852),
    ("Pixel 8", 412, 915),
    ("iPad Mini", 768, 1024),
    ("iPad Air", 820, 1180),
    ("Laptop", 1280, 800),
    ("Desktop", 1440, 900),
    ("MacBook Pro 14", 1512, 982),
    ("MacBook Pro 16", 1728, 1117),
    ("1080p", 1920, 1080),
    ("4K", 3840, 2160),
];

/// A CDP reply arriving from the backend's channel, handed to the call that
/// is waiting on it. A failure carries the protocol's own message.
pub(super) fn answer(tab: i32, id: i32, reply: Reply) {
    if let Some(waiting) = PENDING.lock().unwrap().as_mut().and_then(|m| m.remove(&(tab, id))) {
        let _ = waiting.tx.send(reply);
    }
}

/// Fails every capture in flight on `tab`, for its main frame committing a
/// new document. Chromium swaps the renderer on every cross-document
/// navigation, same origin included, and a `Page.captureScreenshot` the old
/// one was holding is never answered, by CEF or headless: `film` sat out the
/// whole `TIMEOUT` on it, so a recording stopped within 30s of a navigation
/// kept nothing after it. A capture sent just after the commit may be failed
/// too, which costs one frame.
pub(super) fn navigated(tab: i32) {
    COMMITTED.lock().unwrap().get_or_insert_with(HashMap::new).insert(tab, Instant::now());
    // Both sides of a recording, after a commit, put the tab's override back
    // to what it should be (#1632). Chromium hands a page restored from the
    // back/forward cache the emulation it was cached with whenever none is
    // live, so after `record stop` a page cached mid-recording came back at
    // 1440×900 and 2x, every click at half; a bare clear is a no-op while
    // Chromium thinks none is on, so one is set first. And a navigation
    // mid-recording swallows a capture, which can leave the scale it changed
    // for the capture behind, so the recording's own override is sent again.
    let was_recorded = RECORDED.lock().unwrap().as_ref().is_some_and(|t| t.contains(&tab));
    if was_recorded {
        crate::spawn(async move {
            // Sent at the commit itself, it sometimes reached the page before
            // the restored one was current and left it as it was.
            tokio::time::sleep(SETTLE).await;
            // Under the lock every override is set under, so a recording or a
            // screenshot started meanwhile keeps its own.
            let _held = CAPTURING.lock().await;
            if let Some((w, h)) = parked(tab) {
                let _film = hold_film(tab).await;
                let _ = cdp(tab, "Emulation.setDeviceMetricsOverride", metrics(w, h)).await;
                return;
            }
            let unset = json!({ "width": 0, "height": 0, "deviceScaleFactor": 0, "mobile": false });
            let _ = cdp(tab, "Emulation.setDeviceMetricsOverride", unset).await;
            let _ = cdp(tab, "Emulation.clearDeviceMetricsOverride", json!({})).await;
        });
    }
    let lost: Vec<Waiting> = {
        let mut guard = PENDING.lock().unwrap();
        let Some(m) = guard.as_mut() else { return };
        let keys: Vec<(i32, i32)> = m.iter().filter(|(k, w)| k.0 == tab && w.capture).map(|(k, _)| *k).collect();
        keys.iter().filter_map(|k| m.remove(k)).collect()
    };
    for waiting in lost {
        let _ = waiting.tx.send(Err("the page navigated mid-capture".into()));
    }
}

/// Waits out `film`'s capture still in flight on `tab`, for whatever changes
/// its metrics next. Chromium puts a tab's emulation back the way it found it
/// when a capture answers, so an override cleared under one came back on with
/// the reply: after `record stop` a CEF tab on Linux stayed at the recording's
/// size and 2x, and ignored its own window's resizes (#1632).
async fn captures_settled(tab: i32) {
    let start = Instant::now();
    let in_flight = || {
        PENDING.lock().unwrap().as_ref().is_some_and(|m| m.iter().any(|(k, w)| k.0 == tab && w.capture))
    };
    while in_flight() && start.elapsed() < FRAME_TIMEOUT {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// How many pointer actions each tab has under way, which `film` asks no
/// frame of. A capture under the 2x override on a 1x screen rescales the tab's
/// emulation while it runs, and a click landing inside one is read at that
/// scale: at half its place (#1632, measured on Linux CEF and headless).
/// `film` captures back to back, so most clicks did. On a Retina Mac the
/// capture changes nothing, which is why its clicks always hit. Out of a
/// capture every Chromium here reads the click in CSS pixels, so it is never
/// scaled.
static POINTING: Mutex<Option<HashMap<i32, usize>>> = Mutex::new(None);

fn pointing(tab: i32) -> bool {
    POINTING.lock().unwrap().as_ref().is_some_and(|m| m.contains_key(&tab))
}

/// Held for one pointer action; dropping it lets `film` back on.
struct Pointing(i32);

impl Drop for Pointing {
    fn drop(&mut self) {
        let mut guard = POINTING.lock().unwrap();
        if let Some(m) = guard.as_mut() {
            if let Some(n) = m.get_mut(&self.0) {
                *n -= 1;
                if *n == 0 {
                    m.remove(&self.0);
                }
            }
        }
    }
}

/// Holds `film` off `tab` and waits out its capture in flight, for the
/// length of one pointer action.
async fn hold_film(tab: i32) -> Pointing {
    *POINTING.lock().unwrap().get_or_insert_with(HashMap::new).entry(tab).or_insert(0) += 1;
    let held = Pointing(tab);
    captures_settled(tab).await;
    held
}

/// Whether a screenshot holds the capture lock. `sweep` waits it out rather
/// than close a tab mid-shot.
pub(super) fn capturing() -> bool {
    CAPTURING.try_lock().is_err()
}

/// The size a recorded tab's view is parked at, off-screen, instead of being
/// hidden: a hidden view runs no `requestAnimationFrame`, so anything a page
/// animates from script would film frozen. See `apply_layout`.
pub(super) fn parked(tab: i32) -> Option<(u32, u32)> {
    RECORDING.lock().unwrap().values().find(|r| r.tab == tab).map(|r| r.size)
}

/// Whether `tab` must stay off the pane even while active: it is laid out at
/// a recording's or a screenshot's size, not the pane's. See `apply_layout`.
#[allow(dead_code)] // The headless copy of this module has no pane.
pub(super) fn off_pane(tab: i32) -> bool {
    parked(tab).is_some() || *SHOT_TAB.lock().unwrap() == Some(tab)
}

/// Whether `session` is recording a tab.
#[allow(dead_code)] // The headless copy has no profiles to switch.
pub(super) fn recording(session: &str) -> bool {
    RECORDING.lock().unwrap().contains_key(session)
}

/// The tab a session is recording and the size it is laid out at.
fn recording_of(session: &str) -> Option<(i32, (u32, u32))> {
    RECORDING.lock().unwrap().get(session).map(|r| (r.tab, r.size))
}

fn set_paused(session: &str, paused: bool) {
    if let Some(rec) = RECORDING.lock().unwrap().get_mut(session) {
        rec.paused = paused;
        rec.layout += paused as u64;
    }
}

/// Ends a session's recording without converting it, for settle and delete:
/// the child and its tabs are going, and nobody is left to watch it. The
/// half-written file goes too, off this thread, since the join waits on the
/// writer.
pub(super) fn drop_recording(session: &str) {
    if let Some(rec) = RECORDING.lock().unwrap().remove(session) {
        emit_recording(session, None);
        emit_shooting(session, false, rec.shot, None);
        std::thread::spawn(move || rec.recorder.discard());
    }
}

/// Device pixels per CSS pixel a recording is filmed at. At 1x text blurs, and
/// avconvert holds the bitrate flat, so 2x costs almost nothing in file size.
const RECORD_SCALE: u32 = 2;

fn metrics(w: u32, h: u32) -> Value {
    json!({ "width": w, "height": h, "deviceScaleFactor": RECORD_SCALE, "mobile": false })
}

/// The gap between frames a recording asks for.
const RECORD_FRAME: Duration = Duration::from_millis(33);
/// The longest `type` spends keying text into a recorded tab.
const TYPE_BUDGET: Duration = Duration::from_secs(4);

/// Films a recording by asking for a frame on a clock, until the recording it
/// was started for is gone or its tab closes. **Not `Page.startScreencast`**:
/// this CEF build sends a screencast frame only when scroll offset or size
/// changes, so typing, hover and animation never reached the video. A capture
/// forces a fresh frame whatever changed. Captures run one after another, so a
/// page slower to encode than the clock films at the rate it manages. `last`
/// is the digest of the frame `record start` took itself.
fn film(session: String, tab: i32, shot: u64, mut last: u64) {
    crate::spawn(async move {
        let mut tick = tokio::time::interval(RECORD_FRAME);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // The layout generation a frame may be filed under; `None` while paused.
        let state = || match RECORDING.lock().unwrap().get(&session) {
            Some(r) if r.shot == shot && !r.closed => Some((!r.paused).then_some(r.layout)),
            _ => None,
        };
        loop {
            tick.tick().await;
            let Some(state) = state() else { return };
            let Some(layout) = state else { continue };
            if pointing(tab) {
                continue;
            }
            // A new renderer's first frame can come before it has taken the
            // recording's metrics, and draws the page as tiles: measured on
            // the capture asked within ~10ms of a commit, 2 navigations in 15.
            if COMMITTED.lock().unwrap().as_ref().and_then(|m| m.get(&tab)).is_some_and(|at| at.elapsed() < SETTLE) {
                continue;
            }
            let Ok(data) = grab(tab).await else { continue };
            let at = Instant::now();
            // A frame identical to the last is dropped, so a still page leaves
            // a gap `GAP_CAP` can cut, and the agent thinking costs no video. A
            // blinking caret defeats it. ponytail: a pixel-diff threshold if
            // that ever matters.
            let hash = digest(&data);
            if hash == last {
                continue;
            }
            // A screenshot may have paused the tab while this capture was out,
            // and then the frame is of its layout, not ours. A pause bumps
            // `layout`, so an unchanged one also means not paused now. Only a
            // filed frame becomes the baseline, or a refused one would dedupe
            // away the same page state captured properly a moment later.
            if let Some(rec) = RECORDING.lock().unwrap().get(&session).filter(|r| r.shot == shot && r.layout == layout) {
                rec.recorder.frame(data, at);
                last = hash;
            }
        }
    });
}

/// How long one frame may take before it is given up as lost and asked for
/// again. A 4K page at 2x answers in ~300ms; a frame swallowed by a
/// navigation `navigated` did not catch would otherwise hold `film` for the
/// whole `TIMEOUT`.
const FRAME_TIMEOUT: Duration = Duration::from_secs(3);

/// One frame of a recorded tab, as base64 JPEG.
async fn grab(tab: i32) -> Result<String, String> {
    let params = json!({ "format": "jpeg", "quality": 90 });
    let mut reply = cdp_within(tab, "Page.captureScreenshot", params, FRAME_TIMEOUT).await?;
    match reply["data"].take() {
        Value::String(data) => Ok(data),
        _ => Err("no image came back".into()),
    }
}

fn digest(data: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

/// Removes a session's recordings, for session delete. Best effort, like the
/// attachments beside it. The id names a directory, so only a uuid's
/// characters are let through.
pub fn delete_recordings(session: &str) {
    if !session.is_empty() && session.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        let _ = std::fs::remove_dir_all(recordings_dir(session));
    }
}

/// What a condemned profile is renamed to before its removal.
const DISCARDED: &str = ".discarded-";

/// Moves a profile out of its session's name at once, then removes it on a
/// thread of its own. The rename is what makes it safe: a profile the
/// session makes again a moment later is a new directory nothing is
/// deleting. And a profile runs to hundreds of megabytes, which is no
/// removal to hold the caller on.
pub(super) fn discard(dir: std::path::PathBuf) {
    let Some(name) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else { return };
    // Unique, or a second discard of one session collides with a first still
    // being removed, and the rename fails with nothing to say so.
    let gone = dir.with_file_name(format!("{DISCARDED}{name}-{}", uuid::Uuid::new_v4()));
    if std::fs::rename(&dir, &gone).is_ok() {
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(gone);
        });
    }
}

/// Removes a session's browser profile — cookies, cache, history — for settle
/// and delete. Best effort. Chromium may still hold files open while the
/// tabs close; unlinking them is fine on macOS and Linux, and a write landing
/// after finds no directory to recreate.
pub fn delete_profile(session: &str) {
    if uuid::Uuid::parse_str(session).is_ok() {
        discard(browser_dir().join(session));
    }
}

/// Removes the profile of every session not in `live`, for the launch sweep,
/// along with any discard a quit interrupted. Only uuid-named directories are
/// judged, so `default`, `shots` and `recordings` are never touched. Returns
/// once the renames are done, so the caller can start serving.
pub fn sweep_profiles(live: &std::collections::HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(browser_dir()) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(DISCARDED) {
            std::thread::spawn(move || {
                let _ = std::fs::remove_dir_all(entry.path());
            });
        } else if uuid::Uuid::parse_str(&name).is_ok() && !live.contains(&name) {
            discard(entry.path());
        }
    }
}

/// Called from `on_console_message` for every line a page logs.
pub(super) fn log(tab: i32, error: bool, text: String) {
    let mut guard = CONSOLE.lock().unwrap();
    let lines = guard.get_or_insert_with(HashMap::new).entry(tab).or_default();
    if lines.len() >= MAX_CONSOLE {
        lines.remove(0);
    }
    lines.push((error, text));
}

pub(super) fn forget(tab: i32) {
    // The page it ended on, not the one the agent's last verb saw: a redirect
    // or the reader may have moved it since, and this is where it is found again.
    if let Some((url, _, _)) = tab_state(tab) {
        for d in DRIVEN.lock().unwrap().values_mut().filter(|d| d.tab == tab) {
            d.url = url.clone();
        }
    }
    for d in DRIVEN.lock().unwrap().values_mut().filter(|d| d.tab == tab) {
        d.closed |= d.closing;
    }
    if let Some(m) = CONSOLE.lock().unwrap().as_mut() {
        m.remove(&tab);
    }
    if let Some(m) = COMMITTED.lock().unwrap().as_mut() {
        m.remove(&tab);
    }
    // Dropping a call's sender is what answers it "the tab closed": left in the
    // map, a verb in flight sat out the whole timeout, a screenshot holding the
    // capture lock with it.
    if let Some(m) = PENDING.lock().unwrap().as_mut() {
        m.retain(|(owner, _), _| *owner != tab);
    }
    // A recorded tab closing uncovers the pane and unlocks its tabs, but the
    // recording stays until `record stop`, which still hands back what was
    // filmed before the close.
    let closed = RECORDING.lock().unwrap().iter_mut().find(|(_, r)| r.tab == tab).map(|(s, r)| {
        r.closed = true;
        (s.clone(), r.shot)
    });
    if let Some((session, shot)) = closed {
        emit_recording(&session, None);
        emit_shooting(&session, false, shot, None);
    }
}

/// One CDP call on one tab. The backend carries the message and answers
/// through `answer`, failing it there for a tab that is gone.
pub(super) async fn cdp(tab: i32, method: &str, params: Value) -> Reply {
    cdp_within(tab, method, params, TIMEOUT).await
}

/// `cdp`, failing once `limit` passes without an answer.
async fn cdp_within(tab: i32, method: &str, params: Value, limit: Duration) -> Reply {
    let id = NEXT_ID.fetch_add(1, AtomicOrdering::Relaxed);
    let (tx, rx) = oneshot::channel();
    let capture = method == "Page.captureScreenshot";
    PENDING.lock().unwrap().get_or_insert_with(HashMap::new).insert((tab, id), Waiting { tx, capture });
    let message = json!({ "id": id, "method": method, "params": params });
    if let Err(e) = send_cdp(tab, id, message) {
        if let Some(m) = PENDING.lock().unwrap().as_mut() {
            m.remove(&(tab, id));
        }
        return Err(e);
    }
    match tokio::time::timeout(limit, rx).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(_)) => Err("the tab closed before answering".into()),
        Err(_) => {
            if let Some(m) = PENDING.lock().unwrap().as_mut() {
                m.remove(&(tab, id));
            }
            Err(format!("{method} timed out after {}s", limit.as_secs()))
        }
    }
}

/// Runs `expression` in the page and answers its value. A thrown error is
/// the error.
pub(super) async fn eval(tab: i32, expression: &str) -> Reply {
    let reply = cdp(
        tab,
        "Runtime.evaluate",
        json!({ "expression": expression, "returnByValue": true, "awaitPromise": true }),
    )
    .await?;
    if let Some(exception) = reply.get("exceptionDetails") {
        let text = exception
            .pointer("/exception/description")
            .or_else(|| exception.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("the script threw");
        return Err(text.lines().next().unwrap_or(text).to_string());
    }
    Ok(reply.pointer("/result/value").cloned().unwrap_or(Value::Null))
}

/// Runs `body` with `el` bound to the located element, or fails naming what
/// was looked for.
async fn with_element(tab: i32, at: &Locator, body: &str) -> Reply {
    let js = format!(
        "(() => {{ {HELPERS_JS} const el = __find({})[0]; if (!el) return {{ __missing: true }}; {body} }})()",
        serde_json::to_string(at).unwrap()
    );
    let value = eval(tab, &js).await?;
    if value.get("__missing").is_some() {
        return Err(format!("nothing matches {}", describe_locator(at)));
    }
    Ok(value)
}

fn describe_locator(at: &Locator) -> String {
    match at {
        Locator::Target { target } => target.clone(),
        Locator::Role { role, name: Some(n), .. } => format!("{role} \"{n}\""),
        Locator::Role { role, .. } => role.clone(),
        Locator::Text { text, .. } => format!("text \"{text}\""),
        Locator::Label { label, .. } => format!("label \"{label}\""),
        Locator::Placeholder { placeholder, .. } => format!("placeholder \"{placeholder}\""),
        Locator::Alt { alt, .. } => format!("alt \"{alt}\""),
        Locator::Title { title, .. } => format!("title \"{title}\""),
        Locator::TestId { id } => format!("testid {id}"),
        Locator::Nth { selector, index } => format!("{selector}[{index}]"),
    }
}

/// Waits for the tab's load to settle. A navigation takes a moment to
/// start — a click's reply lands before the renderer has begun leaving the
/// page — so this first watches for loading to *begin*, up to a short
/// window, or "not loading" is answered before the previous page has even
/// been left and the next command reads the old URL. Still loading at the
/// deadline is an error, not a success with a half-loaded page behind it.
pub(super) async fn wait_loaded(tab: i32) -> Result<(), String> {
    let start = Instant::now();
    let mut seen_loading = false;
    while start.elapsed() < LOAD_TIMEOUT {
        match tab_state(tab) {
            Some((_, _, true)) => seen_loading = true,
            Some(_) if seen_loading || start.elapsed() > Duration::from_millis(600) => return Ok(()),
            Some(_) => {}
            None => return Ok(()),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(format!("the page is still loading after {}s", LOAD_TIMEOUT.as_secs()))
}

/// `dray browser` opens web pages. `file://` would hand an agent every file
/// the app can read, through `get text`; the other schemes are Chromium's
/// own. Judged on the *parsed* scheme, with the same WHATWG parser Chromium
/// applies, since that parser strips tabs and newlines and a hand-rolled
/// prefix check would pass `fi\tle://` as no scheme at all.
fn web_url(url: &str) -> Result<(), String> {
    if url.trim() == "about:blank" {
        return Ok(());
    }
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("{url:?} is not a URL: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => Ok(()),
        scheme => Err(format!("only http and https pages can be opened from here, not {scheme}:")),
    }
}

/// A tab id the caller may act on: one of this session's.
fn owned(session: &str, id: i32) -> Result<i32, String> {
    if tabs_of(session).iter().any(|t| t.id == id) {
        Ok(id)
    } else {
        Err(format!("no tab {id} in this session; `dray browser tab` lists them"))
    }
}

/// The tab each session's agent drives, kept apart from the reader's active
/// tab: shared, a reader who clicked or duplicated a tab moved the agent's
/// next verb into it (#738).
static DRIVEN: Mutex<std::collections::BTreeMap<String, Driven>> = Mutex::new(std::collections::BTreeMap::new());

struct Driven {
    tab: i32,
    /// Where it last was, to find it again once closed.
    url: String,
    /// The agent closed it itself, so its next verb asks for `open` rather
    /// than bring the tab back. A flag rather than the tab leaving the list,
    /// since CEF's close lands later and the closing tab is still listed.
    closed: bool,
    /// The agent's close is waiting on the page's "Leave site?": `forget` makes
    /// it `closed` where the reader answers Leave, `kept` takes it back.
    closing: bool,
}

fn drive(session: &str, tab: i32) {
    let url = tab_state(tab).map(|(url, _, _)| url).unwrap_or_default();
    let mut driven = DRIVEN.lock().unwrap();
    // Run again as each verb ends, the close included.
    let closing = driven.get(session).is_some_and(|d| d.tab == tab && d.closing);
    driven.insert(session.into(), Driven { tab, url, closed: false, closing });
}

/// Closes the agent's own tab or another it named, marked before the close so
/// one the reader has still to agree to is known as the agent's when it lands.
async fn close_by_agent(session: &str, tab: i32) -> Result<(), String> {
    if let Some(d) = DRIVEN.lock().unwrap().get_mut(session).filter(|d| d.tab == tab) {
        d.closing = true;
    }
    close_tab(session, tab).await?;
    closed_by_agent(session, tab);
    Ok(())
}

/// The reader kept a tab that was closing.
#[allow(dead_code)] // The headless copy asks nobody.
pub(super) fn kept(tab: i32) {
    for d in DRIVEN.lock().unwrap().values_mut().filter(|d| d.tab == tab) {
        d.closing = false;
    }
}

fn closed_by_agent(session: &str, tab: i32) {
    if let Some(d) = DRIVEN.lock().unwrap().get_mut(session).filter(|d| d.tab == tab) {
        d.closed = true;
    }
}

/// The agent's tab, while open.
fn driven_id(session: &str) -> Option<i32> {
    let tab = DRIVEN.lock().unwrap().get(session).filter(|d| !d.closed)?.tab;
    tabs_of(session).iter().any(|t| t.id == tab).then_some(tab)
}

/// The tab a verb acts on: the agent's, or the reader's active tab before
/// the agent has driven any — the reader handing a page over.
fn current(session: &str) -> Option<i32> {
    if DRIVEN.lock().unwrap().contains_key(session) {
        driven_id(session)
    } else {
        active_id(session)
    }
}

fn driven_tab(session: &str) -> Result<i32, String> {
    current(session).ok_or_else(|| {
        "you have no tab open in this session's browser; `dray browser open <url>` first".to_string()
    })
}

/// Finds the agent's tab again once it closed: a tab on the same origin —
/// the reader's copy of its dev server — or else a new tab at its last URL.
/// Never a tab on another site, which is the reader's own.
async fn resolve(session: &str) -> Result<(), String> {
    if current(session).is_some() {
        return Ok(());
    }
    let Some(url) = DRIVEN.lock().unwrap().get(session).filter(|d| !d.closed).map(|d| d.url.clone()) else {
        return Ok(());
    };
    let tabs = tabs_of(session);
    let tab = match tabs.iter().filter(|t| same_origin(&t.url, &url)).max_by_key(|t| t.active) {
        Some(t) => t.id,
        None if web_url(&url).is_ok() => {
            let tab = open_new(session, url).await?;
            wait_loaded(tab).await?;
            tab
        }
        None => return Ok(()),
    };
    drive(session, tab);
    Ok(())
}

fn same_origin(a: &str, b: &str) -> bool {
    let origin = |u: &str| reqwest::Url::parse(u).ok().map(|u| u.origin()).filter(|o| o.is_tuple());
    origin(a).is_some_and(|o| Some(o) == origin(b))
}

fn page(tab: i32) -> (String, Value) {
    match tab_state(tab) {
        Some((url, title, _)) => {
            let text = if title.is_empty() { url.clone() } else { format!("{title} — {url}") };
            (text, json!({ "url": url, "title": title }))
        }
        None => ("no tab".into(), json!({})),
    }
}

/// Opens `url` in a new tab and answers its id. Listing, opening and finding
/// the new tab run under one lock: two opens interleaved, from one agent's
/// parallel calls, would both find the first new tab and drive one page.
async fn open_new(session: &str, url: String) -> Result<i32, String> {
    static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one_at_a_time = OPENING.lock().await;
    let before: Vec<i32> = tabs_of(session).iter().map(|t| t.id).collect();
    open_url(session, url, None).await?;
    new_tab(session, &before).await
}

/// Waits for a tab that was not there when `before` was read.
async fn new_tab(session: &str, before: &[i32]) -> Result<i32, String> {
    let start = Instant::now();
    loop {
        if let Some(id) = tabs_of(session).iter().map(|t| t.id).find(|id| !before.contains(id)) {
            return Ok(id);
        }
        if start.elapsed() > LOAD_TIMEOUT {
            return Err("Chromium did not open a tab".into());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn mouse(tab: i32, kind: &str, x: f64, y: f64, extra: Value) -> Result<(), String> {
    let mut params = json!({ "type": kind, "x": x, "y": y });
    params.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
    cdp(tab, "Input.dispatchMouseEvent", params).await.map(|_| ())
}

/// The viewport centre of the element, scrolled into view first so a click
/// lands on it rather than on whatever covers an off-screen point — and
/// refused where something else *does* cover that point, since the click
/// would land on the cover and report success.
async fn center(tab: i32, at: &Locator) -> Result<(f64, f64), String> {
    let point = with_element(
        tab,
        at,
        "if (!__visible(el)) return { hidden: true }; \
         el.scrollIntoView({ block: 'center', inline: 'center' }); \
         const r = el.getBoundingClientRect(); \
         const x = r.left + r.width / 2, y = r.top + r.height / 2; \
         const hit = document.elementFromPoint(x, y); \
         if (!hit || !el.contains(hit)) \
           return { covered: hit ? hit.tagName.toLowerCase() + (hit.id ? '#' + hit.id : '') : 'nothing' }; \
         return { x, y };",
    )
    .await?;
    if point.get("hidden").is_some() {
        return Err(format!("{} is not visible", describe_locator(at)));
    }
    if let Some(cover) = point.get("covered").and_then(Value::as_str) {
        return Err(format!("{} is covered by <{cover}>", describe_locator(at)));
    }
    Ok((point["x"].as_f64().unwrap_or(0.0), point["y"].as_f64().unwrap_or(0.0)))
}

async fn click(tab: i32, at: &Locator, count: u32) -> Result<(), String> {
    let (x, y) = center(tab, at).await?;
    if parked(tab).is_some() {
        // CDP's clicks draw no cursor, so in a recording the page changes
        // with no visible cause. A frame has to land with the mark on it
        // before a click that navigates takes the page away.
        let _ = eval(tab, &format!("{CLICK_MARK_JS}({x}, {y})")).await;
        tokio::time::sleep(SETTLE).await;
    }
    let _held = hold_film(tab).await;
    mouse(tab, "mouseMoved", x, y, json!({})).await?;
    for n in 1..=count {
        let button = json!({ "button": "left", "clickCount": n });
        mouse(tab, "mousePressed", x, y, button.clone()).await?;
        mouse(tab, "mouseReleased", x, y, button).await?;
    }
    Ok(())
}

async fn focus(tab: i32, at: &Locator, clear: bool) -> Result<(), String> {
    let body = format!(
        "el.focus(); if ({clear}) {{ \
           if (el.isContentEditable) el.textContent = ''; \
           else if ('value' in el) {{ el.value = ''; el.dispatchEvent(new Event('input', {{ bubbles: true }})); }} \
         }} return true;"
    );
    with_element(tab, at, &body).await.map(|_| ())
}

/// The same reading `is checked` takes, so an ARIA switch is toggled rather
/// than reported already there.
const CHECKED_JS: &str = "if (!/^(checkbox|radio)$/.test(el.type || '') && !/^(checkbox|radio|switch|menuitemcheckbox)$/.test(el.getAttribute('role') || '')) \
       return { notCheckable: true }; \
     return !!el.checked || el.getAttribute('aria-checked') === 'true';";

async fn checked(tab: i32, at: &Locator) -> Result<bool, String> {
    let now = with_element(tab, at, CHECKED_JS).await?;
    if now.get("notCheckable").is_some() {
        return Err(format!("{} is not a checkbox", describe_locator(at)));
    }
    Ok(now == Value::Bool(true))
}

async fn set_checked(tab: i32, at: &Locator, on: bool) -> Result<(), String> {
    if checked(tab, at).await? == on {
        return Ok(());
    }
    click(tab, at, 1).await?;
    // A radio cannot be unchecked by clicking, and a custom control may
    // ignore the click; read it back rather than report the click as done.
    if checked(tab, at).await? != on {
        return Err(format!("{} did not change when clicked", describe_locator(at)));
    }
    Ok(())
}

/// The whole of `dray browser`: one action on the agent's tab.
///
/// An input verb first brings the tab's view out of hiding, off-screen —
/// see `reveal` — and the layout is put back after, whatever the outcome.
pub async fn run(session: &str, action: BrowserAction) -> Answer {
    let input = matches!(
        action,
        BrowserAction::Click { .. }
            | BrowserAction::DblClick { .. }
            | BrowserAction::Hover { .. }
            | BrowserAction::Type { .. }
            | BrowserAction::Fill { .. }
            | BrowserAction::Press { .. }
            | BrowserAction::Check { .. }
            | BrowserAction::Uncheck { .. }
    );
    let _driving = Driving::start(session);
    // The verb's wire name — `click`, `screenshot` — which the pane words.
    let verb = serde_json::to_value(&action).ok().and_then(|v| Some(v["action"].as_str()?.to_string()));
    // Every verb counts as the tab being seen. All but these act on the
    // agent's tab, so a discarded one is woken first.
    let wakes = !matches!(
        action,
        BrowserAction::Tabs
            | BrowserAction::TabNew { .. }
            | BrowserAction::TabSwitch { .. }
            | BrowserAction::TabClose { .. }
            | BrowserAction::Close
    );
    // `open` never lands in a tab the agent did not drive: with none of its
    // own it opens one, rather than navigate the reader's page away.
    let tab = if matches!(action, BrowserAction::Open { .. }) {
        driven_id(session)
    } else {
        if wakes {
            resolve(session).await?;
        }
        current(session)
    };
    if let Some(tab) = tab {
        // Claimed before the verb runs: a handed-over tab claimed after would
        // be whichever the reader clicked meanwhile.
        drive(session, tab);
        touch(tab);
        // `open` wakes a discarded tab on the new address, never the old one.
        let opening = matches!(action, BrowserAction::Open { .. }) && asleep(tab);
        if wakes && !opening {
            awake(tab).await?;
        }
    }
    if let (true, Some(tab)) = (input, tab) {
        reveal_for_input(tab).await?;
    }
    // Opened here, past the early returns above, so every opening send meets
    // its closing one below — the pane holds a running mark until it does.
    let run = NEXT_RUN.fetch_add(1, AtomicOrdering::Relaxed);
    RUN.scope(run, async {
        emit_driven(session, tab, verb.as_deref());
        let answer = perform(session, action).await;
        if input {
            let _ = relayout();
        }
        let after = current(session);
        if let Some(tab) = after {
            touch(tab);
            drive(session, tab);
        }
        // Closes every mark this run made, wherever the agent's tab went.
        emit_driven(session, after, None);
        answer
    })
    .await
}

static NEXT_RUN: AtomicU64 = AtomicU64::new(1);

tokio::task_local! {
    /// The `run` a verb is inside, so a mark made deep in `perform` — a tab
    /// it opened — closes with the rest of that verb's.
    static RUN: u64;
}

/// Tells the pane the agent is acting on `tab`, so the strip can mark it and
/// the reader knows to keep their hands off. `verb` names the one running,
/// and the pane holds the mark until the closing send (`None`) for the same
/// run, which ends that run's marks alone — two verbs can overlap in one
/// session. The pane then holds a few seconds more, since the agent thinks
/// between verbs and a mark per verb would only flicker.
fn emit_driven(session: &str, tab: Option<i32>, verb: Option<&str>) {
    let Ok(run) = RUN.try_with(|r| *r) else { return };
    if tab.is_some() || verb.is_none() {
        emit("browser_driven", json!({ "sessionId": session, "run": run, "tab": tab, "verb": verb }));
    }
}

/// Sessions a `dray browser` verb is running in, one entry per verb, so
/// `DrayFocus` can refuse Chromium focus the agent's actions would take.
static DRIVING: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Driving(String);

impl Driving {
    fn start(session: &str) -> Self {
        crate::idle::touch(crate::idle::Kind::Browser);
        DRIVING.lock().unwrap().push(session.to_string());
        Driving(session.to_string())
    }
}

impl Drop for Driving {
    fn drop(&mut self) {
        crate::idle::touch(crate::idle::Kind::Browser);
        let mut driving = DRIVING.lock().unwrap();
        if let Some(i) = driving.iter().position(|s| *s == self.0) {
            driving.remove(i);
        }
    }
}

pub fn driving(session: &str) -> bool {
    DRIVING.lock().unwrap().iter().any(|s| s == session)
}

/// Every session with a verb running or a recording under way, and whether
/// it records: what the idle report counts as the browser in use.
pub fn in_use() -> Vec<(String, bool)> {
    let recording: Vec<String> = RECORDING.lock().unwrap().keys().cloned().collect();
    let mut sessions: Vec<(String, bool)> = recording.iter().map(|s| (s.clone(), true)).collect();
    for session in DRIVING.lock().unwrap().iter() {
        if !sessions.iter().any(|(s, _)| s == session) {
            sessions.push((session.clone(), false));
        }
    }
    sessions
}

async fn perform(session: &str, action: BrowserAction) -> Answer {
    let ok = |text: String| Ok((text, json!({ "ok": true })));
    let clear = matches!(action, BrowserAction::Fill { .. });
    match action {
        BrowserAction::Open { url } => {
            web_url(&url)?;
            let tab = match driven_id(session) {
                Some(tab) => {
                    open_url(session, url, Some(tab)).await?;
                    tab
                }
                None => {
                    let tab = open_new(session, url).await?;
                    drive(session, tab);
                    // Marked before it loads: `run` had no tab to mark.
                    emit_driven(session, Some(tab), Some("open"));
                    tab
                }
            };
            wait_loaded(tab).await?;
            Ok(page(tab))
        }
        BrowserAction::Back | BrowserAction::Forward | BrowserAction::Reload => {
            let tab = driven_tab(session)?;
            let verb = match action {
                BrowserAction::Back => "back",
                BrowserAction::Forward => "forward",
                _ => "reload",
            };
            nav(tab, verb).await?;
            wait_loaded(tab).await?;
            Ok(page(tab))
        }
        BrowserAction::Close => {
            let tab = driven_tab(session)?;
            close_by_agent(session, tab).await?;
            ok(format!("closed tab {tab}"))
        }
        BrowserAction::Tabs => {
            let tabs = tabs_of(session);
            // `*` is the agent's tab, the one its verbs act on.
            let mine = current(session);
            let text = if tabs.is_empty() {
                "no tabs".to_string()
            } else {
                tabs.iter()
                    .map(|t| {
                        let mark = if Some(t.id) == mine { "* " } else { "  " };
                        let asleep = if t.discarded { " (discarded, reloads when used)" } else { "" };
                        format!("{} {mark}{}{asleep}", t.id, page(t.id).0)
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let data = tabs
                .iter()
                .map(|t| json!({ "id": t.id, "active": Some(t.id) == mine, "url": t.url, "title": t.title, "discarded": t.discarded }))
                .collect();
            Ok((text, Value::Array(data)))
        }
        BrowserAction::TabNew { url } => {
            let url = url.unwrap_or_else(|| "about:blank".into());
            web_url(&url)?;
            let tab = open_new(session, url).await?;
            drive(session, tab);
            // Marked before it loads: `run` marked the tab it was opened from.
            emit_driven(session, Some(tab), Some("tab_new"));
            wait_loaded(tab).await?;
            let (text, mut data) = page(tab);
            data["id"] = json!(tab);
            Ok((format!("{tab} {text}"), data))
        }
        BrowserAction::TabSwitch { id } => {
            let id = owned(session, id)?;
            activate_tab(session, id).await?;
            drive(session, id);
            Ok(page(id))
        }
        BrowserAction::TabClose { id } => {
            let id = match id {
                Some(id) => owned(session, id)?,
                None => driven_tab(session)?,
            };
            close_by_agent(session, id).await?;
            ok(format!("closed tab {id}"))
        }
        BrowserAction::Snapshot { interactive, compact, selector } => {
            let tab = driven_tab(session)?;
            let opts = json!({ "interactive": interactive, "compact": compact, "selector": selector });
            let text = eval(tab, &format!("(() => {{ {HELPERS_JS} return __snapshot({opts}); }})()")).await?;
            let text = clip(text.as_str().unwrap_or(""));
            Ok((text.clone(), json!({ "snapshot": text })))
        }
        BrowserAction::Click { at } => {
            let tab = driven_tab(session)?;
            click(tab, &at, 1).await?;
            wait_loaded(tab).await?;
            ok(format!("clicked {}", describe_locator(&at)))
        }
        BrowserAction::DblClick { at } => {
            let tab = driven_tab(session)?;
            click(tab, &at, 2).await?;
            ok(format!("double-clicked {}", describe_locator(&at)))
        }
        BrowserAction::Focus { at } => {
            focus(driven_tab(session)?, &at, false).await?;
            ok(format!("focused {}", describe_locator(&at)))
        }
        BrowserAction::Hover { at } => {
            let tab = driven_tab(session)?;
            let (x, y) = center(tab, &at).await?;
            let _held = hold_film(tab).await;
            mouse(tab, "mouseMoved", x, y, json!({})).await?;
            ok(format!("hovering {}", describe_locator(&at)))
        }
        BrowserAction::Type { at, text } | BrowserAction::Fill { at, text } => {
            let tab = driven_tab(session)?;
            focus(tab, &at, clear).await?;
            if parked(tab).is_some() {
                // Keyed in a character at a time while filmed, or the video
                // shows a paste. Capped so a long text costs seconds, not minutes.
                let n = text.chars().count().max(1) as u64;
                let gap = Duration::from_millis((TYPE_BUDGET.as_millis() as u64 / n).min(70));
                for c in text.chars() {
                    cdp(tab, "Input.insertText", json!({ "text": c.to_string() })).await?;
                    tokio::time::sleep(gap).await;
                }
            } else {
                cdp(tab, "Input.insertText", json!({ "text": text })).await?;
            }
            ok(format!("{} {}", if clear { "filled" } else { "typed into" }, describe_locator(&at)))
        }
        BrowserAction::Press { key } => {
            let tab = driven_tab(session)?;
            let (down, up) = key_events(&key)?;
            cdp(tab, "Input.dispatchKeyEvent", down).await?;
            cdp(tab, "Input.dispatchKeyEvent", up).await?;
            wait_loaded(tab).await?;
            ok(format!("pressed {key}"))
        }
        BrowserAction::Check { at } => {
            set_checked(driven_tab(session)?, &at, true).await?;
            ok(format!("checked {}", describe_locator(&at)))
        }
        BrowserAction::Uncheck { at } => {
            set_checked(driven_tab(session)?, &at, false).await?;
            ok(format!("unchecked {}", describe_locator(&at)))
        }
        BrowserAction::Select { at, value } => {
            let tab = driven_tab(session)?;
            let body = format!(
                "const want = {}; const opt = [...el.options || []].find(o => o.value === want || o.label.trim() === want); \
                 if (!opt) return {{ found: false }}; el.value = opt.value; \
                 el.dispatchEvent(new Event('input', {{ bubbles: true }})); el.dispatchEvent(new Event('change', {{ bubbles: true }})); \
                 return {{ found: true, value: opt.value }};",
                Value::String(value.clone())
            );
            let reply = with_element(tab, &at, &body).await?;
            if reply["found"] != Value::Bool(true) {
                return Err(format!("{} has no option {value:?}", describe_locator(&at)));
            }
            ok(format!("selected {value} in {}", describe_locator(&at)))
        }
        BrowserAction::Scroll { direction, amount } => {
            let tab = driven_tab(session)?;
            let (dx, dy) = match direction.as_str() {
                "up" => (0.0, -amount),
                "down" => (0.0, amount),
                "left" => (-amount, 0.0),
                "right" => (amount, 0.0),
                other => return Err(format!("scroll up, down, left or right — not {other}")),
            };
            // `Input.dispatchMouseEvent` of `mouseWheel` never answers on a
            // page with nothing to scroll; the page's own API always does.
            eval(tab, &format!("window.scrollBy({dx}, {dy}); window.scrollY")).await?;
            ok(format!("scrolled {direction} {amount}"))
        }
        BrowserAction::ScrollIntoView { at } => {
            with_element(driven_tab(session)?, &at, "el.scrollIntoView({ block: 'center' }); return true;").await?;
            ok(format!("scrolled to {}", describe_locator(&at)))
        }
        BrowserAction::Get { what, at } => {
            let tab = driven_tab(session)?;
            let at = at.unwrap_or(Locator::Target { target: "html".into() });
            let value = match what {
                Get::Title => page(tab).1["title"].clone(),
                Get::Url => page(tab).1["url"].clone(),
                Get::Text => with_element(tab, &at, "return el.innerText ?? el.textContent ?? '';").await?,
                Get::Html => with_element(tab, &at, "return el.outerHTML;").await?,
                Get::Value => with_element(tab, &at, "return el.value ?? null;").await?,
                Get::Attr { name } => {
                    let body = format!("return el.getAttribute({});", Value::String(name));
                    with_element(tab, &at, &body).await?
                }
                Get::Box => {
                    with_element(
                        tab,
                        &at,
                        "const r = el.getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height };",
                    )
                    .await?
                }
                Get::Count => {
                    let js = format!(
                        "(() => {{ {HELPERS_JS} return __find({}).length; }})()",
                        serde_json::to_string(&at).unwrap()
                    );
                    eval(tab, &js).await?
                }
            };
            let text = match &value {
                Value::String(s) => clip(s),
                Value::Null => "null".into(),
                other => other.to_string(),
            };
            Ok((text, json!({ "value": value })))
        }
        BrowserAction::Is { what, at } => {
            let tab = driven_tab(session)?;
            let body = match what {
                Is::Visible => "return __visible(el);",
                Is::Enabled => "return !el.disabled && el.getAttribute('aria-disabled') !== 'true';",
                Is::Checked => "return !!el.checked || el.getAttribute('aria-checked') === 'true';",
            };
            // No match is `false`; a broken selector or a dead tab is an
            // error, or a typo reads as page state.
            let value = match with_element(tab, &at, body).await {
                Ok(value) => value,
                Err(e) if e.starts_with("nothing matches") => Value::Bool(false),
                Err(e) => return Err(e),
            };
            let yes = value == Value::Bool(true);
            Ok((yes.to_string(), json!({ "value": yes })))
        }
        BrowserAction::Wait { selector, ms, url, text, load } => {
            let tab = driven_tab(session)?;
            if let Some(ms) = ms {
                let ms = ms.min(60_000);
                tokio::time::sleep(Duration::from_millis(ms)).await;
                return ok(format!("waited {ms}ms"));
            }
            if let Some(state) = load {
                if state != "load" {
                    return Err(format!("wait --load takes `load`; nothing here measures {state}"));
                }
                wait_loaded(tab).await?;
                return ok(format!("loaded: {}", page(tab).0));
            }
            let (probe, what) = if let Some(sel) = selector {
                let at = serde_json::to_string(&Locator::Target { target: sel.clone() }).unwrap();
                (format!("(() => {{ {HELPERS_JS} return __find({at}).length > 0; }})()"), sel)
            } else if let Some(url) = url {
                (format!("location.href.includes({})", Value::String(url.clone())), url)
            } else if let Some(text) = text {
                (format!("(document.body?.innerText || '').includes({})", Value::String(text.clone())), text)
            } else {
                return Err("wait for what? a selector, --url, --text, --load or a number of ms".into());
            };
            let start = Instant::now();
            while start.elapsed() < LOAD_TIMEOUT {
                if eval(tab, &probe).await.unwrap_or(Value::Bool(false)) == Value::Bool(true) {
                    return ok(format!("{what} is there"));
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Err(format!("{what} did not appear within {}s", LOAD_TIMEOUT.as_secs()))
        }
        BrowserAction::Screenshot { path, full } => {
            let tab = driven_tab(session)?;
            let (w, h) = screenshot_size(session);
            let held = CAPTURING.lock().await;
            // A recording already holds its tab's shutter open, so that tab is
            // covered: opening it again adds nothing. Any other tab is live
            // and gets a shutter of its own.
            // The screenshot's size may not be the recording's — a phone shot
            // of a desktop recording — so the video holds its last frame for
            // the length of the capture rather than show the page reflowing.
            let recorded = recording_of(session).filter(|(rec_tab, _)| *rec_tab == tab);
            let shot = if recorded.is_some() {
                None
            } else {
                // One at a time, under `CAPTURING`.
                *SHOT_TAB.lock().unwrap() = Some(tab);
                Some(cover(session, tab).await)
            };
            if recorded.is_some() {
                set_paused(session, true);
                captures_settled(tab).await;
            }
            let bytes = capture(tab, w, h, full).await;
            // Put back on the failing path too, or one timed-out capture leaves
            // the tab laid out at a width nobody asked for and every later
            // verb reads a page that isn't the one on screen. A tab being
            // recorded goes back to the recording's size rather than the
            // pane's, and resumes once it has repainted there.
            if let Some((_, (rw, rh))) = recorded {
                let _ = cdp(tab, "Emulation.setDeviceMetricsOverride", metrics(rw, rh)).await;
                tokio::time::sleep(SETTLE).await;
                set_paused(session, false);
            } else {
                let _ = cdp(tab, "Emulation.clearDeviceMetricsOverride", json!({})).await;
            }
            if let Some(shot) = shot {
                uncover(session, shot).await;
                *SHOT_TAB.lock().unwrap() = None;
                // The reader may have picked it meanwhile, and the pane's
                // layout call has already come and found it held off.
                let _ = relayout();
            }
            drop(held);
            let bytes = bytes?;
            let path = match path {
                Some(p) => screenshot_path(session, &p).await?,
                None => {
                    let dir = browser_dir().join("shots");
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    dir.join(format!("{}-{stamp}.png", &session[..8.min(session.len())]))
                }
            };
            write_nofollow(&path, &bytes).map_err(|e| format!("could not write {}: {e}", path.display()))?;
            let shown = path.display().to_string();
            Ok((shown.clone(), json!({ "path": shown })))
        }
        BrowserAction::Eval { js } => {
            let value = eval(driven_tab(session)?, &js).await?;
            let text = match &value {
                Value::String(s) => s.clone(),
                Value::Null => "undefined".into(),
                other => serde_json::to_string_pretty(other).unwrap_or_default(),
            };
            Ok((text, json!({ "value": value })))
        }
        BrowserAction::Console | BrowserAction::Errors => {
            let tab = driven_tab(session)?;
            let errors_only = matches!(action, BrowserAction::Errors);
            let lines: Vec<(bool, String)> = CONSOLE
                .lock()
                .unwrap()
                .as_mut()
                .and_then(|m| m.remove(&tab))
                .unwrap_or_default()
                .into_iter()
                .filter(|(error, _)| *error || !errors_only)
                .collect();
            let text = if lines.is_empty() {
                if errors_only { "no errors" } else { "nothing logged" }.to_string()
            } else {
                lines
                    .iter()
                    .map(|(e, t)| format!("{} {t}", if *e { "[error]" } else { "[log]" }))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let data = lines
                .into_iter()
                .map(|(e, t)| json!({ "level": if e { "error" } else { "log" }, "text": t }))
                .collect();
            Ok((text, Value::Array(data)))
        }
        BrowserAction::RecordStart => {
            let tab = driven_tab(session)?;
            let (w, h) = screenshot_size(session);
            let held = CAPTURING.lock().await;
            if RECORDING.lock().unwrap().contains_key(session) {
                return Err("already recording; `dray browser record stop` first".into());
            }
            let stem = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
                .to_string();
            let recorder = crate::recording::Recorder::start(&recordings_dir(session), &stem)?;
            // The shutter a screenshot opens, held for the whole recording: the
            // page is laid out at w×h throughout, and the pane keeps its still
            // up rather than show that layout squeezed into itself. Its number
            // is also the recording's own, which `film` checks it is still for.
            let shot = cover(session, tab).await;
            let rec = Recording { tab, size: (w, h), shot, paused: false, layout: 0, closed: false, recorder };
            RECORDING.lock().unwrap().insert(session.into(), rec);
            RECORDED.lock().unwrap().get_or_insert_with(HashSet::new).insert(tab);
            emit_recording(session, Some(tab));
            let started = async {
                relayout()?;
                cdp(tab, "Emulation.setDeviceMetricsOverride", metrics(w, h)).await?;
                tokio::time::sleep(SETTLE).await;
                // One frame before answering, so a `record stop` straight after
                // still has a clip to hand back rather than racing `film`'s first.
                // Asked again where a navigation swallowed it.
                let mut first = grab(tab).await;
                for _ in 0..2 {
                    if first.is_ok() {
                        break;
                    }
                    first = grab(tab).await;
                }
                first
            }
            .await;
            let first = match started {
                Ok(first) => first,
                Err(e) => {
                    if let Some(rec) = RECORDING.lock().unwrap().remove(session) {
                        std::thread::spawn(move || rec.recorder.discard());
                    }
                    end_recording(session, tab, shot).await;
                    return Err(format!("could not start recording: {e}"));
                }
            };
            let baseline = digest(&first);
            if let Some(rec) = RECORDING.lock().unwrap().get(session) {
                rec.recorder.frame(first, Instant::now());
            }
            film(session.to_string(), tab, shot, baseline);
            drop(held);
            ok(format!("recording at {w}×{h}; `dray browser record stop` when done"))
        }
        BrowserAction::RecordStop { name } => {
            let held = CAPTURING.lock().await;
            let (tab, _) = recording_of(session)
                .ok_or("nothing is recording; `dray browser record start` first")?;
            // Taking the recording out is what stops `film`.
            let rec = RECORDING.lock().unwrap().remove(session).ok_or("the recording was dropped")?;
            end_recording(session, tab, rec.shot).await;
            drop(held);
            let (path, truncated) = tokio::task::spawn_blocking(move || rec.recorder.finish(name.as_deref()))
                .await
                .map_err(|e| e.to_string())??;
            let shown = path.display().to_string();
            let text = if truncated { format!("{shown} (cut short at the size limit)") } else { shown.clone() };
            Ok((text, json!({ "path": shown, "truncated": truncated })))
        }
        BrowserAction::SetViewport { width, height } => {
            driven_tab(session)?;
            remember_viewport(session, width, height);
            ok(format!("viewport {width}×{height}"))
        }
        BrowserAction::SetDevice { name } => {
            driven_tab(session)?;
            let (label, w, h) = DEVICES
                .iter()
                .find(|(n, _, _)| n.eq_ignore_ascii_case(&name))
                .ok_or_else(|| {
                    let names = DEVICES.iter().map(|d| d.0).collect::<Vec<_>>().join(", ");
                    format!("no device {name:?}; one of {names}")
                })?;
            remember_viewport(session, *w, *h);
            ok(format!("{label} {w}×{h}"))
        }
        BrowserAction::Zoom { percent } => {
            let tab = driven_tab(session)?;
            // Chromium's own zoom range.
            if !(25..=500).contains(&percent) {
                return Err(format!("zoom {percent}? between 25 and 500"));
            }
            set_zoom(tab, percent).await?;
            // The renderer lays the page out again a frame later, and a
            // screenshot straight after must not catch the old layout.
            tokio::time::sleep(SETTLE).await;
            ok(format!("zoom {percent}%"))
        }
    }
}

fn remember_viewport(session: &str, width: u32, height: u32) {
    VIEWPORT.lock().unwrap().get_or_insert_with(HashMap::new).insert(session.into(), (width, height));
}

/// What `screenshot` lays the page out at: the session's own pick, else a laptop.
fn screenshot_size(session: &str) -> (u32, u32) {
    VIEWPORT
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get(session).copied())
        .unwrap_or(DEFAULT_VIEWPORT)
}

/// Where a session's recordings go, deleted with it (`delete_recordings`).
fn recordings_dir(session: &str) -> PathBuf {
    browser_dir().join("recordings").join(session)
}

/// Puts the tab back the way a recording found it: the override off, the
/// view unparked, and the pane's shutter closed once the page has repainted
/// at the pane's size, or the reader is handed the recording's layout.
async fn end_recording(session: &str, tab: i32, shot: u64) {
    captures_settled(tab).await;
    let _ = cdp(tab, "Emulation.clearDeviceMetricsOverride", json!({})).await;
    let _ = relayout();
    tokio::time::sleep(SETTLE).await;
    emit_recording(session, None);
    emit_shooting(session, false, shot, None);
}

/// Tells the pane which tab a session is recording, so it covers that tab
/// alone and says so over its still. Its own event rather than a reading of
/// `browser_shooting`: a screenshot holds the same shutter for a moment, and
/// a notice flashing up for every screenshot is the flash `Snapshot` exists
/// to avoid.
fn emit_recording(session: &str, tab: Option<i32>) {
    emit("browser_recording", json!({ "sessionId": session, "recording": tab.is_some(), "tab": tab }));
}

/// The PNG of the page laid out at `w`×`h`. The widget is the pane's size,
/// so `Page.captureScreenshot` alone answers a desktop layout as a phone; the
/// metrics override is the one thing that sizes a page independently of the
/// widget drawing it. `deviceScaleFactor: 1`, or a 1440-wide request answers
/// a 2880-wide PNG on a retina screen. The caller clears the override.
async fn capture(tab: i32, w: u32, h: u32, full: bool) -> Result<Vec<u8>, String> {
    cdp(
        tab,
        "Emulation.setDeviceMetricsOverride",
        json!({ "width": w, "height": h, "deviceScaleFactor": 1, "mobile": false }),
    )
    .await?;
    // A page that reflows paints a frame or two later; capturing inside that
    // window catches the layout half-moved.
    tokio::time::sleep(SETTLE).await;
    let mut params = json!({ "format": "png" });
    if full {
        let size = eval(tab, "({ w: document.documentElement.scrollWidth, h: document.documentElement.scrollHeight })").await?;
        params["captureBeyondViewport"] = json!(true);
        params["clip"] = json!({ "x": 0, "y": 0, "width": size["w"], "height": size["h"], "scale": 1 });
    }
    let reply = cdp(tab, "Page.captureScreenshot", params).await?;
    let data = reply["data"].as_str().ok_or("no image came back")?;
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| format!("bad image data: {e}"))
}

/// Opens and closes the pane's shutter. The capture lays the page out at
/// the asked-for size, and the widget the reader is watching is the one
/// doing it — so the pane hides the view behind a still of the page for the
/// length of the shot, rather than showing a page reflowing to a size
/// nobody asked to look at. `shot` names it, so the pane's ack can name it
/// back; see the Mac's `cover`. `tab` is the page being laid out, on open:
/// the pane covers only while that tab is the one on screen.
pub(super) fn emit_shooting(session: &str, shooting: bool, shot: u64, tab: Option<i32>) {
    emit("browser_shooting", json!({ "sessionId": session, "shooting": shooting, "shot": shot, "tab": tab }));
}

/// Truncating write that refuses a symlink at the leaf, so a link planted
/// between `screenshot_path`'s check and this open cannot point the write
/// elsewhere. The parent was canonicalized a moment earlier; a parent
/// swapped in that window is the one race left, and it needs write access to
/// the checkout, which is the agent's own.
fn write_nofollow(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    // Windows has no O_NOFOLLOW; a link there takes an administrator or
    // developer mode to plant, so a check before the open is the guard.
    #[cfg(windows)]
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(std::io::Error::other("refusing to write through a symlink"));
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)
}

/// A caller's screenshot path, admitted only under the session's own
/// checkout. `dray` runs with no consent card and this write truncates, so
/// an open path would let a page-steered agent overwrite any file the app
/// can; the parent is canonicalized so a symlink cannot point back out.
async fn screenshot_path(session: &str, given: &str) -> Result<PathBuf, String> {
    let cwd = crate::store::get_session_index_item(session)
        .await
        .ok()
        .flatten()
        .map(|item| PathBuf::from(item.cwd))
        .ok_or("this session has no checkout to write under")?;
    let cwd = dunce::canonicalize(&cwd).map_err(|e| format!("{}: {e}", cwd.display()))?;
    let full = if Path::new(given).is_absolute() { PathBuf::from(given) } else { cwd.join(given) };
    let name = full.file_name().ok_or("the path names no file")?.to_owned();
    let parent = full.parent().ok_or("the path names no directory")?;
    let parent = dunce::canonicalize(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    if !parent.starts_with(&cwd) {
        return Err(format!(
            "screenshots go under the session's checkout ({}); with no path, under ~/.dray/browser/shots",
            cwd.display()
        ));
    }
    let path = parent.join(name);
    if path.symlink_metadata().map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        return Err(format!("{} is a symlink", path.display()));
    }
    Ok(path)
}

/// `keyDown`/`keyUp` for a key name with optional modifier prefixes. Named
/// keys carry their virtual key code, which is what a page's key handling
/// reads; a printable key carries its text, which is what an input reads.
fn key_events(spec: &str) -> Result<(Value, Value), String> {
    let mut modifiers = 0;
    let mut key = spec;
    while let Some((prefix, rest)) = key.split_once('+').filter(|(_, r)| !r.is_empty()) {
        modifiers |= match prefix.to_ascii_lowercase().as_str() {
            "alt" | "option" => 1,
            "ctrl" | "control" => 2,
            "meta" | "cmd" | "command" => 4,
            "shift" => 8,
            _ => return Err(format!("unknown modifier {prefix}")),
        };
        key = rest;
    }
    let (name, code, vk, text): (&str, String, i32, Option<String>) = match key {
        "Enter" | "Return" => ("Enter", "Enter".into(), 13, Some("\r".into())),
        "Tab" => ("Tab", "Tab".into(), 9, None),
        "Escape" | "Esc" => ("Escape", "Escape".into(), 27, None),
        "Backspace" => ("Backspace", "Backspace".into(), 8, None),
        "Delete" => ("Delete", "Delete".into(), 46, None),
        "Space" => (" ", "Space".into(), 32, Some(" ".into())),
        "ArrowUp" | "Up" => ("ArrowUp", "ArrowUp".into(), 38, None),
        "ArrowDown" | "Down" => ("ArrowDown", "ArrowDown".into(), 40, None),
        "ArrowLeft" | "Left" => ("ArrowLeft", "ArrowLeft".into(), 37, None),
        "ArrowRight" | "Right" => ("ArrowRight", "ArrowRight".into(), 39, None),
        "Home" => ("Home", "Home".into(), 36, None),
        "End" => ("End", "End".into(), 35, None),
        "PageUp" => ("PageUp", "PageUp".into(), 33, None),
        "PageDown" => ("PageDown", "PageDown".into(), 34, None),
        k if k.chars().count() == 1 => {
            let c = k.chars().next().unwrap();
            let code = if c.is_ascii_alphabetic() {
                format!("Key{}", c.to_ascii_uppercase())
            } else if c.is_ascii_digit() {
                format!("Digit{c}")
            } else {
                String::new()
            };
            // A letter's or digit's virtual key is its ASCII code, and nothing
            // else's is: `.` is 46, which is Delete, and `%` is 37, which is
            // Left — so punctuation sent that way ran an editing command before
            // its own character landed. Zero names no key; `text` types it.
            let vk = if c.is_ascii_alphanumeric() || c == ' ' {
                c.to_ascii_uppercase() as i32
            } else {
                0
            };
            // A chord is a command, not text: ⌘A must select all, not type "a".
            let text = (modifiers & !8 == 0).then(|| c.to_string());
            (k, code, vk, text)
        }
        other => return Err(format!("unknown key {other}")),
    };
    let base = json!({ "key": name, "code": code, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk, "modifiers": modifiers });
    let mut down = base.clone();
    down["type"] = json!(if text.is_some() { "keyDown" } else { "rawKeyDown" });
    if let Some(text) = text {
        // Both, as Puppeteer sends them: `text` alone types but does not
        // submit a form on Enter.
        down["text"] = json!(text);
        down["unmodifiedText"] = json!(text);
    }
    let mut up = base;
    up["type"] = json!("keyUp");
    Ok((down, up))
}

fn clip(text: &str) -> String {
    if text.len() <= MAX_TEXT {
        return text.to_string();
    }
    let cut = text.char_indices().map(|(i, _)| i).take_while(|&i| i <= MAX_TEXT).last().unwrap_or(0);
    format!("{}\n… [{} more characters]", &text[..cut], text.len() - cut)
}

/// Page-side helpers every script above opens with: what an element is
/// called and what it is, one locator over every `Locator` shape, and the
/// snapshot. One copy, so `find role button --name Submit` names exactly the
/// element `snapshot` would list as `button "Submit"`.
const HELPERS_JS: &str = r#"
  const __visible = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width === 0 && r.height === 0) return false;
    const cs = getComputedStyle(el);
    return cs.visibility !== 'hidden' && cs.display !== 'none';
  };
  const __text = (s) => (s || '').trim().replace(/\s+/g, ' ');
  const __name = (el) => __text(el.getAttribute('aria-label')
    || (el.labels && el.labels[0] && el.labels[0].innerText)
    || el.getAttribute('placeholder') || el.getAttribute('title') || el.getAttribute('alt')
    || el.innerText || el.textContent || el.getAttribute('name')).slice(0, 80);
  const __role = (el) => {
    const r = el.getAttribute('role');
    if (r) return r;
    const t = el.tagName.toLowerCase();
    if (t === 'a') return el.hasAttribute('href') ? 'link' : 'generic';
    if (t === 'button' || (t === 'input' && /^(button|submit|reset)$/.test(el.type))) return 'button';
    if (t === 'input') return el.type === 'checkbox' ? 'checkbox' : el.type === 'radio' ? 'radio' : 'textbox';
    if (t === 'textarea') return 'textbox';
    if (t === 'select') return 'combobox';
    if (t === 'option') return 'option';
    if (t === 'img') return 'img';
    if (/^h[1-6]$/.test(t)) return 'heading';
    if (t === 'li') return 'listitem';
    if (t === 'ul' || t === 'ol') return 'list';
    if (t === 'nav') return 'navigation';
    if (t === 'main') return 'main';
    if (t === 'form') return 'form';
    if (t === 'table') return 'table';
    if (el.isContentEditable) return 'textbox';
    return 'generic';
  };
  const __match = (have, want, exact) => {
    have = __text(have); want = __text(want);
    return exact ? have === want : have.toLowerCase().includes(want.toLowerCase());
  };
  const __attrMatch = (attr, want, exact) => [...document.querySelectorAll('[' + attr + ']')]
    .filter(el => __visible(el) && __match(el.getAttribute(attr), want, exact));
  const __find = (loc) => {
    switch (loc.by) {
      case 'target': {
        const sel = loc.target.startsWith('@') ? '[data-dray-ref="' + CSS.escape(loc.target.slice(1)) + '"]' : loc.target;
        return [...document.querySelectorAll(sel)];
      }
      case 'nth': {
        const all = [...document.querySelectorAll(loc.selector)];
        const el = all[loc.index < 0 ? all.length + loc.index : loc.index];
        return el ? [el] : [];
      }
      case 'role':
        return [...document.querySelectorAll('*')].filter(el => __visible(el) && __role(el) === loc.role
          && (loc.name == null || __match(__name(el), loc.name, loc.exact)));
      case 'text': {
        const hits = [...document.querySelectorAll('body *')].filter(el => __visible(el)
          && el.children.length < 20 && __match(el.innerText, loc.text, loc.exact));
        // The deepest match is the element the words belong to, not its ancestors.
        return hits.filter(el => !hits.some(o => o !== el && el.contains(o)));
      }
      case 'label': {
        const byLabel = [...document.querySelectorAll('label')]
          .filter(l => __match(l.innerText, loc.label, loc.exact))
          .map(l => l.control || (l.htmlFor && document.getElementById(l.htmlFor)))
          .filter(Boolean);
        return byLabel.length ? byLabel : __attrMatch('aria-label', loc.label, loc.exact);
      }
      case 'placeholder': return __attrMatch('placeholder', loc.placeholder, loc.exact);
      case 'alt': return __attrMatch('alt', loc.alt, loc.exact);
      case 'title': return __attrMatch('title', loc.title, loc.exact);
      case 'test_id': {
        const id = CSS.escape(loc.id);
        return [...document.querySelectorAll('[data-testid="' + id + '"], [data-test-id="' + id + '"]')];
      }
    }
    return [];
  };
  const __snapshot = (opts) => {
    document.querySelectorAll('[data-dray-ref]').forEach(el => el.removeAttribute('data-dray-ref'));
    const root = opts.selector ? document.querySelector(opts.selector) : document;
    if (!root) return 'nothing matches ' + opts.selector;
    const lines = [];
    let n = 0;
    const interactive = /^(link|button|textbox|checkbox|radio|combobox|option|tab|menuitem|switch|slider|searchbox)$/;
    for (const el of root.querySelectorAll('*')) {
      const r = __role(el);
      if (r === 'generic' || r === 'listitem' || r === 'list') continue;
      if (opts.interactive && !interactive.test(r)) continue;
      if (opts.compact && !(interactive.test(r) || r === 'heading')) continue;
      if (!__visible(el) || el.closest('[aria-hidden="true"]')) continue;
      if (n >= 400) { lines.push('… more elements not listed'); break; }
      const label = __name(el);
      if (!interactive.test(r)) { if (label) lines.push(r + ' "' + label + '"'); continue; }
      const ref = 'e' + (++n);
      el.setAttribute('data-dray-ref', ref);
      let line = '@' + ref + ' ' + r + ' "' + label + '"';
      if (r === 'link' && el.href) line += ' → ' + el.href;
      if ((r === 'textbox' || r === 'combobox') && 'value' in el && el.value) line += ' value="' + String(el.value).slice(0, 60) + '"';
      if (r === 'checkbox' || r === 'radio' || r === 'switch') line += (el.checked || el.getAttribute('aria-checked') === 'true') ? ' [checked]' : ' [ ]';
      if (el.disabled) line += ' [disabled]';
      lines.push(line);
    }
    return document.title + ' — ' + location.href + '\n' + lines.join('\n');
  };
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// A verb running is the browser in use for the idle report, and its end
    /// leaves it idle again.
    #[test]
    fn a_running_verb_is_the_browser_in_use() {
        let session = format!("idle-{}", uuid::Uuid::new_v4());
        let driving = Driving::start(&session);
        assert!(in_use().contains(&(session.clone(), false)));
        drop(driving);
        assert!(!in_use().iter().any(|(s, _)| *s == session));
    }

    #[test]
    fn locators_serialize_the_way_the_page_script_reads_them() {
        let js = serde_json::to_string(&Locator::Role { role: "button".into(), name: Some("Go".into()), exact: false }).unwrap();
        assert_eq!(js, r#"{"by":"role","role":"button","name":"Go","exact":false}"#);
        let js = serde_json::to_string(&Locator::TestId { id: "x".into() }).unwrap();
        assert!(js.contains(r#""by":"test_id""#), "the switch in HELPERS_JS spells it test_id");
    }

    /// The page asks the reader about the agent's close: Leave makes it the
    /// agent's own close, Cancel leaves a tab it may lose like any other.
    #[test]
    fn the_agents_close_is_its_own_once_the_reader_agrees() {
        let closed = |s: &str| DRIVEN.lock().unwrap()[s].closed;
        for (session, tab, cancel) in [("leave", -71, false), ("cancel", -72, true)] {
            drive(session, tab);
            DRIVEN.lock().unwrap().get_mut(session).unwrap().closing = true;
            drive(session, tab);
            if cancel {
                kept(tab);
            }
            assert!(!closed(session));
            forget(tab);
            assert_eq!(closed(session), !cancel);
        }
    }

    #[test]
    fn a_closed_tab_is_found_again_on_its_origin_alone() {
        assert!(same_origin("http://localhost:3000/a?b", "http://localhost:3000/"));
        assert!(!same_origin("http://localhost:3000/", "http://localhost:3001/"));
        assert!(!same_origin("http://localhost:3000/", "https://localhost:3000/"));
        assert!(!same_origin("about:blank", "about:blank"));
        assert!(!same_origin("", ""));
    }

    #[test]
    fn chords_carry_no_text() {
        let (down, _) = key_events("Meta+a").unwrap();
        assert_eq!(down["modifiers"], 4);
        assert_eq!(down["type"], "rawKeyDown");
        let (down, _) = key_events("a").unwrap();
        assert_eq!(down["text"], "a");
        let (down, up) = key_events("Enter").unwrap();
        assert_eq!(down["windowsVirtualKeyCode"], 13);
        assert_eq!(up["type"], "keyUp");
    }

    /// Punctuation's ASCII codes are other keys' virtual codes.
    #[test]
    fn punctuation_never_borrows_another_keys_code() {
        for key in [".", "%", "&", "'", "(", "#", "$", "!"] {
            let (down, _) = key_events(key).unwrap();
            assert_eq!(down["windowsVirtualKeyCode"], 0, "{key}");
            assert_eq!(down["text"], key);
        }
        assert_eq!(key_events("a").unwrap().0["windowsVirtualKeyCode"], 65);
        assert_eq!(key_events("7").unwrap().0["windowsVirtualKeyCode"], 55);
    }

    #[test]
    fn screenshot_size_is_the_last_set_or_a_laptop() {
        assert_eq!(screenshot_size("unset"), (1440, 900));
        remember_viewport("s1", 375, 667);
        assert_eq!(screenshot_size("s1"), (375, 667));
        assert_eq!(screenshot_size("unset"), (1440, 900));
    }

    #[test]
    fn devices_match_the_pane_presets() {
        let ts = include_str!("../../../src/lib/browser.ts");
        for (name, w, h) in DEVICES {
            assert!(
                ts.contains(&format!("label: \"{name}\", width: {w}, height: {h}")),
                "{name} drifted from VIEWPORT_PRESETS"
            );
        }
    }
}
