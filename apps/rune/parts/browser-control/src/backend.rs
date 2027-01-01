//! The third browser under `automation.rs`, after CEF in the Tauri app and the
//! headless one on a server: it answers the functions that file reads from
//! `super`, over a [`Pages`] that lives on the UI thread.
//!
//! The verbs run on threads of their own and read tabs from a copy, since they
//! ask in the middle of sync code. What changes a page is posted to the UI
//! thread, in order, and the copy is read again after each.

// The verbs themselves, one copy for every browser. Not ours to format or lint.
#[allow(dead_code, clippy::all)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/browser/automation.rs"]
mod automation;
#[path = "backend/full.rs"]
mod full;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use dray_proto::{BrowserAction, BrowserRequest, Response};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use tokio::sync::oneshot;

use ui_base::pages::{FILLED, Gauge, Pages, Reply, Size, Tab, asking, crashed};

/// Work for the UI thread, handed the browser there. Answers whether the tabs
/// changed, which is all that needs a redraw: a recording asks 30 times a second.
pub type Job = Box<dyn FnOnce(&mut dyn Pages) -> bool + Send>;

/// The ways off this module's threads. Neither may run its work before it
/// returns: a job is posted from inside locks that a refresh takes.
pub struct Ui {
    /// Runs jobs on the UI thread, in the order posted.
    pub post: Box<dyn Fn(Job) + Send + Sync>,
    /// Raises one of React's browser events for the parts that draw it.
    pub emit: Box<dyn Fn(&'static str, Value) + Send + Sync>,
    /// Runs [`sweep`] on the UI thread, told of the turns that run ([`turns`]) and
    /// of the browser's memory, where it was read.
    pub sweep: Box<dyn Fn(Option<u64>) + Send + Sync>,
    pub gauge: Gauge,
}

/// When a tab was last on screen or driven, and whether an agent ever drove it.
#[derive(Clone, Copy)]
struct Used {
    at: Instant,
    driven: bool,
}

/// The browsers whose task has a turn running, and when each other's last one ended.
#[derive(Default)]
struct Turns {
    running: HashSet<String>,
    ended: HashMap<String, Instant>,
}

impl Turns {
    fn now(&mut self, running: HashSet<String>, at: Instant) {
        let over = self.running.difference(&running).cloned();
        self.ended.extend(over.map(|session| (session, at)));
        self.ended
            .retain(|_, end| at.saturating_duration_since(*end) < *MINUTE * AGENTS_SLEEP);
        self.running = running;
    }

    /// Whether the agent has had no turn for long enough to be done with its pages.
    fn done(&self, session: &str, now: Instant) -> bool {
        let long = |end: &Instant| now.saturating_duration_since(*end) >= *MINUTE * AGENTS_SLEEP;
        !self.running.contains(session) && self.ended.get(session).is_none_or(long)
    }
}

static UI: RwLock<Option<Arc<Ui>>> = RwLock::new(None);
static TABS: Mutex<Vec<Tab>> = Mutex::new(Vec::new());
/// How each tab was last used, for [`sweep`].
static USED: LazyLock<Mutex<HashMap<i32, Used>>> = LazyLock::new(Default::default);
static TURNS: LazyLock<Mutex<Turns>> = LazyLock::new(Default::default);
/// Tabs put to sleep for their memory in the middle of a turn, which their agent
/// has not been told yet.
static TAKEN: Mutex<BTreeSet<i32>> = Mutex::new(BTreeSet::new());
/// Tabs a verb needs awake to take its input.
static REVEALED: Mutex<BTreeSet<i32>> = Mutex::new(BTreeSet::new());
/// Tabs told to stay live, so each is told once.
static LIVE: Mutex<BTreeSet<i32>> = Mutex::new(BTreeSet::new());
/// Tabs being laid out, which one asleep never is.
static LAYING: Mutex<Vec<i32>> = Mutex::new(Vec::new());
/// The size each tab is laid out at, where it is not the pane's.
static LAID: LazyLock<Mutex<HashMap<i32, Size>>> = LazyLock::new(Default::default);
/// The tab each open shot holds a frame of.
static HELD: LazyLock<Mutex<HashMap<u64, i32>>> = LazyLock::new(Default::default);

/// The sessions whose recording ended because the reader's password manager filled its page.
static CUT: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

static VERBS: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("browser-control")
        .enable_all()
        .build()
        .expect("could not start the browser verbs' runtime")
});

const CUT_SHORT: &str = "The recording ended and was thrown away: the user's password manager filled its page.";

/// How long the UI thread may take over one job.
const ANSWER: Duration = Duration::from_secs(10);
/// A minute of the sleeping rule. A debug build takes its seconds from
/// `DRAY_BROWSER_MINUTE`, to try the rule without the wait.
static MINUTE: LazyLock<Duration> = LazyLock::new(|| {
    let asked = std::env::var("DRAY_BROWSER_MINUTE")
        .ok()
        .filter(|_| cfg!(debug_assertions));
    Duration::from_secs(asked.and_then(|s| s.parse().ok()).unwrap_or(60))
});
/// How many minutes a tab goes unused before it gives its renderer back. Measured in
/// the Tauri app: one tab on a page failing against a dead server reached 5.7GB in 20h.
const READERS_SLEEP: u32 = 15;
/// The same for one agents alone have used, whose task has had no turn for as long.
const AGENTS_SLEEP: u32 = 5;
/// What the browser may use before an agent's page sleeps though its turn runs.
/// Measured on a Mac: three tasks, each with a 3D game on a page, reached 11 GB.
const ROOMY: u64 = 2 << 30;
/// How long a verb waits to see a tab go. Chromium gives a page that never
/// answers a second before closing it anyway.
const CLOSES_WITHIN: Duration = Duration::from_secs(3);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

// What the rest of the crate calls.

/// Starts the verbs on `ui`.
pub fn connect(ui: Ui) {
    let first = UI
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .replace(Arc::new(ui))
        .is_none();
    if first {
        VERBS.spawn(async {
            loop {
                tokio::time::sleep(*MINUTE / 2).await;
                if let Some(ui) = self::ui() {
                    (ui.sweep)(measure(ui.gauge, Instant::now()).await);
                }
            }
        });
    }
}

/// The browser's memory, read only while there is a page to put to sleep for it.
async fn measure(gauge: Gauge, now: Instant) -> Option<u64> {
    let any = {
        let (tabs, used) = (held(&TABS).clone(), held(&USED).clone());
        forgotten(&tabs, &used, now).next().is_some()
    };
    if !any {
        return None;
    }
    let memory = tokio::task::spawn_blocking(gauge).await.ok()??;
    log::debug!("the browser uses {} MB", memory >> 20);
    Some(memory)
}

/// Runs `task` where the verbs run.
pub fn spawn(task: impl Future<Output = ()> + Send + 'static) {
    VERBS.spawn(task);
}

/// The step a call belongs to.
#[derive(Default)]
struct Step {
    /// `eval`, whose script is the agent's own.
    script: bool,
    /// It met a page that is kept from agents. A verb that keeps asking, as `wait` does, would only
    /// say what it didn't find.
    kept_out: AtomicBool,
    /// What it may do on a page that crashed.
    dead: OnDead,
    /// The tab it last used, or 0.
    tab: AtomicI32,
    /// The tab it found [`TAKEN`], or 0.
    taken: AtomicI32,
}

/// How long after a page is said to have loaded it may still prove to have crashed instead: the
/// engine tells of the two a moment apart.
const CRASH_HEARD_WITHIN: Duration = Duration::from_millis(100);

/// What a step may do on a page that crashed.
#[derive(Clone, Copy, Default, PartialEq)]
enum OnDead {
    /// Nothing: the page would never answer.
    #[default]
    Refused,
    /// It puts another page there, which may crash as well.
    Moves,
    /// It asks nothing of the page.
    Runs,
}

fn on_dead(action: &BrowserAction) -> OnDead {
    match action {
        BrowserAction::Open { .. }
        | BrowserAction::TabNew { url: Some(_) }
        | BrowserAction::Back
        | BrowserAction::Forward
        | BrowserAction::Reload => OnDead::Moves,
        // What the page logged says why it crashed.
        BrowserAction::Console | BrowserAction::Errors => OnDead::Runs,
        BrowserAction::Tabs
        | BrowserAction::TabSwitch { .. }
        | BrowserAction::TabClose { .. }
        | BrowserAction::Close
        | BrowserAction::RecordStop { .. }
        | BrowserAction::Wait { ms: Some(_), .. } => OnDead::Runs,
        _ => OnDead::Refused,
    }
}

tokio::task_local! {
    static STEP: Step;
}

/// Refuses a page an extension of the reader's filled.
fn unfilled(tab: &Tab) -> Result<(), String> {
    if !tab.filled {
        return Ok(());
    }
    let _ = STEP.try_with(|step| step.kept_out.store(true, Ordering::Relaxed));
    Err(FILLED.into())
}

/// Refuses a page that crashed to a step that needs one.
fn alive(tab: &Tab) -> Result<(), String> {
    let refused = STEP.try_with(|step| step.dead == OnDead::Refused).unwrap_or_default();
    if tab.crashed && refused {
        return Err(crashed(tab.id));
    }
    Ok(())
}

/// Ends the recording of a page that was just filled: no more of it may be taken, and the reader has
/// to see it to send the form.
fn give_back(tab: &Tab) {
    if automation::parked(tab.id).is_none() {
        return;
    }
    automation::drop_recording(&tab.session);
    held(&CUT).insert(tab.session.clone());
    held(&LAID).remove(&tab.id);
    let id = tab.id;
    post(move |pages| pages.lay_out(id, None));
}

/// One `dray browser` step, answered as the CLI reads it.
pub async fn run(step: BrowserRequest) -> Response {
    match step.action {
        BrowserAction::RecordStop { .. } if held(&CUT).remove(&step.session_id) => {
            return Response::error(CUT_SHORT);
        }
        BrowserAction::RecordStart => drop(held(&CUT).remove(&step.session_id)),
        _ => (),
    }
    let of = Step {
        script: matches!(step.action, BrowserAction::Eval { .. }),
        dead: on_dead(&step.action),
        ..Step::default()
    };
    let answer = STEP.scope(of, async {
        let answer = perform(&step.session_id, step.action).await;
        match STEP.with(|step| step.taken.load(Ordering::Relaxed)) {
            0 => answer,
            taken => told_taken(taken, answer),
        }
    });
    let answer = answer.await;
    // Again now its session is no longer being driven: see `relayout`.
    let _ = relayout();
    match answer {
        Ok((output, data)) => Response::Browser { output, data },
        Err(message) => Response::error(message),
    }
}

async fn perform(session: &str, action: BrowserAction) -> Result<(String, Value), String> {
    let answer = automation::run(session, action).await;
    let (kept_out, dead, last) = STEP.with(|step| {
        let (kept_out, last) = (&step.kept_out, &step.tab);
        (
            kept_out.load(Ordering::Relaxed),
            step.dead,
            last.load(Ordering::Relaxed),
        )
    });
    if dead == OnDead::Moves && answer.is_ok() {
        tokio::time::sleep(CRASH_HEARD_WITHIN).await;
    }
    // Its page may have crashed under it, whatever it says itself.
    if dead != OnDead::Runs && tab(last).is_some_and(|t| t.crashed) {
        return Err(crashed(last));
    }
    answer.map_err(|e| if kept_out { FILLED.into() } else { e })
}

/// An answer with the line saying that the tab's page is not the one the agent left.
fn told_taken(id: i32, answer: Result<(String, Value), String>) -> Result<(String, Value), String> {
    let line = format!(
        "Tab {id}'s page was put to sleep to save memory and has loaded anew: what was in it is gone, \
         and @refs taken before no longer work."
    );
    match answer {
        Ok((output, mut data)) => {
            if let Some(data) = data.as_object_mut() {
                data.insert("notice".into(), line.clone().into());
            }
            Ok((format!("{line}\n{output}"), data))
        }
        Err(why) => Err(format!("{why}\n{line}")),
    }
}

/// Takes the tabs as they are now, and answers whether any moved. UI thread.
pub fn refresh(pages: &dyn Pages) -> bool {
    let now = pages.tabs();
    let before = held(&TABS).clone();
    if before == now {
        return false;
    }
    let was = |id: i32| before.iter().find(|t| t.id == id);
    // While the copy still holds where each ended, which is where the agent's
    // next verb looks for it.
    for gone in before
        .iter()
        .filter(|t| !t.discarded && !now.iter().any(|n| n.id == t.id && !n.discarded))
    {
        automation::forget(gone.id);
    }
    for tab in now.iter().filter(|t| t.filled && was(t.id).is_some_and(|b| !b.filled)) {
        give_back(tab);
    }
    // Cancel: the page asked, and its tab is no longer on its way out.
    let stays = |t: &&Tab| now.iter().any(|n| n.id == t.id && !n.closing);
    for tab in before.iter().filter(|t| t.closing).filter(stays) {
        automation::kept(tab.id);
    }
    {
        let mut used = held(&USED);
        used.retain(|id, _| now.iter().any(|t| t.id == *id));
        for tab in &now {
            let fresh = was(tab.id).is_none_or(|b| b.shown || (b.discarded && !tab.discarded));
            if tab.shown || fresh {
                let at = Instant::now();
                used.entry(tab.id).or_insert(Used { at, driven: false }).at = at;
            }
        }
    }
    held(&TAKEN).retain(|id| now.iter().any(|t| t.id == *id));
    let live: BTreeSet<i32> = now.iter().filter(|t| !t.discarded).map(|t| t.id).collect();
    // Before `LIVE`, or `sync_live` could put back a tab only just discarded.
    *held(&TABS) = now;
    held(&LIVE).retain(|id| live.contains(id));
    held(&LAID).retain(|id, _| live.contains(id));
    true
}

/// A tab's main frame committed a new document, a page-cache restore included
/// and a same-document move not.
pub fn navigated(tab: i32) {
    let _on = VERBS.enter();
    automation::navigated(tab);
    full::stop(tab);
}

/// A page wrote to its console, or threw.
pub fn logged(tab: i32, error: bool, text: String) {
    automation::log(tab, error, text);
}

/// Closes what a session holds, for its settle or delete. Its profile's folder
/// is the lender's to delete.
pub fn close_session(session: &str) {
    automation::drop_recording(session);
    let session = session.to_string();
    post(move |pages| {
        pages.close_session(&session);
        refresh(pages);
    });
    let _ = relayout();
}

// What `automation.rs` reads.

fn tabs_of(session: &str) -> Vec<Tab> {
    held(&TABS).iter().filter(|t| t.session == session).cloned().collect()
}

fn tab(id: i32) -> Option<Tab> {
    held(&TABS).iter().find(|t| t.id == id).cloned()
}

fn active_id(session: &str) -> Option<i32> {
    held(&TABS)
        .iter()
        .find(|t| t.session == session && t.active)
        .map(|t| t.id)
}

fn tab_state(id: i32) -> Option<(String, String, bool)> {
    tab(id).map(|t| (t.url, t.title, t.loading || t.waking))
}

/// An agent uses the tab.
fn touch(id: i32) {
    let _ = STEP.try_with(|step| step.tab.store(id, Ordering::Relaxed));
    if let Some(used) = held(&USED).get_mut(&id) {
        let at = Instant::now();
        *used = Used { at, driven: true };
    }
}

/// The step has the page of a tab, awake. Notes for its answer that the page was
/// [`TAKEN`], once: the reader may have woken it since.
fn has_page(id: i32) {
    if held(&TAKEN).remove(&id) {
        let _ = STEP.try_with(|step| step.taken.store(id, Ordering::Relaxed));
    }
}

fn asleep(id: i32) -> bool {
    tab(id).is_some_and(|t| t.discarded)
}

/// Wakes a discarded tab and waits for its page, one the pane is waking included.
async fn awake(id: i32) -> Result<(), String> {
    let closed = || format!("tab {id} closed");
    let found = tab(id).ok_or_else(closed)?;
    unfilled(&found)?;
    alive(&found)?;
    if !found.discarded && !found.waking {
        has_page(id);
        return Ok(());
    }
    let start = Instant::now();
    while tab(id).ok_or_else(closed)?.discarded {
        if start.elapsed() > automation::LOAD_TIMEOUT {
            return Err("Chromium did not reopen the discarded tab".into());
        }
        post(move |pages| pages.wake(id));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    has_page(id);
    automation::wait_loaded(id).await
}

/// Refuses to move a page on from under the question it has up, or what was filled in.
fn unasked(id: i32) -> Result<(), String> {
    match tab(id) {
        Some(t) if t.asks => Err(asking(id)),
        Some(t) => unfilled(&t),
        None => Ok(()),
    }
}

async fn open_url(session: &str, url: String, id: Option<i32>) -> Result<(), String> {
    id.map_or(Ok(()), unasked)?;
    let session = session.to_string();
    ask(move |pages| pages.open(&session, &url, id)).await??;
    id.into_iter().for_each(has_page);
    Ok(())
}

async fn nav(id: i32, verb: &str) -> Result<(), String> {
    unasked(id)?;
    let verb = verb.to_string();
    ask(move |pages| pages.nav(id, &verb)).await
}

/// Waited on, since the page may ask the reader first and keep the tab.
async fn close_tab(session: &str, id: i32) -> Result<(), String> {
    let Some(found) = tab(id).filter(|t| t.session == session) else {
        return Ok(());
    };
    unfilled(&found)?;
    ask(move |pages| pages.close(id)).await?;
    let start = Instant::now();
    while start.elapsed() < CLOSES_WITHIN {
        match tab(id) {
            None => return Ok(()),
            Some(t) if t.asks => return Err(asking(id)),
            Some(t) if t.closing => tokio::time::sleep(Duration::from_millis(25)).await,
            Some(t) if t.dialog => {
                return Err(format!(
                    "tab {id} is still open: its page is asking the user something, and only they can answer"
                ));
            }
            Some(_) => return Err(format!("tab {id} is still open: the user chose to keep it")),
        }
    }
    Err(format!(
        "tab {id} has not closed yet; `dray browser tab` says whether it has"
    ))
}

async fn activate_tab(session: &str, id: i32) -> Result<(), String> {
    if tab(id).is_none_or(|t| t.session != session) {
        return Ok(());
    }
    ask(move |pages| pages.activate(id)).await
}

async fn set_zoom(id: i32, percent: u32) -> Result<(), String> {
    ask(move |pages| pages.zoom(id, percent)).await?
}

/// Brings a page nobody is looking at to life, or it takes no input.
async fn reveal_for_input(id: i32) -> Result<(), String> {
    held(&REVEALED).insert(id);
    sync_live();
    // The renderer learns it is visible a frame later.
    tokio::time::sleep(Duration::from_millis(80)).await;
    Ok(())
}

/// Lets go of every page no longer filmed, shot or driven. A tab revealed for
/// one session's click stays while that session is driven, so another's verb
/// ending does not take the page away mid-click.
fn relayout() -> Result<(), String> {
    held(&REVEALED).retain(|id| tab(*id).is_some_and(|t| automation::driving(&t.session)));
    sync_live();
    Ok(())
}

/// All of it is read under the lock, or a verb ending could put to sleep the page
/// another had only just woken.
fn sync_live() {
    let mut live = held(&LIVE);
    let revealed = held(&REVEALED).clone();
    let laying = held(&LAYING).clone();
    let tabs: Vec<i32> = held(&TABS).iter().filter(|t| !t.discarded).map(|t| t.id).collect();
    for id in tabs {
        let want = revealed.contains(&id) || laying.contains(&id) || automation::off_pane(id);
        let changed = if want { live.insert(id) } else { live.remove(&id) };
        if changed {
            post(move |pages| pages.keep_live(id, want));
        }
    }
}

/// Opens a shot: the pane keeps the frame it has, and the page behind it may be
/// laid out at any size. Nothing to wait for, unlike the Tauri app, whose page
/// is a native view that has to be hidden first.
async fn cover(session: &str, id: i32) -> u64 {
    static SHOT: AtomicU64 = AtomicU64::new(0);
    let shot = SHOT.fetch_add(1, Ordering::Relaxed) + 1;
    automation::emit_shooting(session, true, shot, Some(id));
    sync_live();
    shot
}

/// Closes one, once the page has painted at the pane's size again.
async fn uncover(session: &str, shot: u64) {
    tokio::time::sleep(automation::SETTLE).await;
    automation::emit_shooting(session, false, shot, None);
}

/// `browser_shooting` is also what holds and frees the frame, since a recording
/// ends its shot with the event alone.
fn emit(event: &'static str, payload: Value) {
    if event == "browser_shooting" {
        let shot = payload["shot"].as_u64().unwrap_or_default();
        let opened = payload["tab"].as_i64().and_then(|id| i32::try_from(id).ok());
        match opened.filter(|_| payload["shooting"] == true) {
            Some(id) => {
                held(&HELD).insert(shot, id);
                post(move |pages| pages.hold_frame(id, true));
            }
            None => {
                let mut open = held(&HELD);
                let freed = open.remove(&shot).filter(|id| !open.values().any(|o| o == id));
                drop(open);
                if let Some(id) = freed {
                    post(move |pages| pages.hold_frame(id, false));
                }
            }
        }
    }
    if let Some(ui) = ui() {
        (ui.emit)(event, payload);
    }
}

/// Every profile, shot and recording: `browser/` in the server's home, which is
/// where the server deletes a session's from.
fn browser_dir() -> PathBuf {
    dray_core::store::home_override()
        .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".dray"))
        .join("browser")
}

/// One DevTools call. Sizing the page is not one here: the engine refuses
/// `Emulation`, and a page with no window can simply be laid out at the size.
fn send_cdp(id: i32, call: i32, mut message: Value) -> Result<(), String> {
    let Some(found) = tab(id).filter(|t| !t.discarded) else {
        return Err("that tab is gone".into());
    };
    let method = message["method"].as_str().unwrap_or_default().to_string();
    let params = message["params"].take();
    // The pane's own size is put back after a screenshot whatever became of the page meanwhile.
    if method != "Emulation.clearDeviceMetricsOverride" {
        unfilled(&found)?;
    }
    let waiting = Waiting(id, call);
    let done = move |reply: Reply| waiting.answer(reply);
    match method.as_str() {
        "Emulation.setDeviceMetricsOverride" => lay_out(id, size_of(&params), done),
        "Emulation.clearDeviceMetricsOverride" => lay_out(id, None, done),
        "Page.captureScreenshot" if params["captureBeyondViewport"] == true => {
            let shot = full::begin(id);
            VERBS.spawn(async move { done(full::capture(shot).await) });
        }
        "Runtime.evaluate" if STEP.try_with(|step| step.script).unwrap_or_default() => {
            post(move |pages| pages.script(id, params, Box::new(done)))
        }
        _ => post(move |pages| pages.cdp(id, &method, params, Box::new(done))),
    }
    Ok(())
}

/// Lays a page out and answers once it is, as Chromium does its own override. The
/// size reaches a page with a later frame, and one put to sleep before that, by
/// another task's verb ending say, would keep the old one.
fn lay_out(id: i32, size: Option<Size>, done: impl FnOnce(Reply) + Send + 'static) {
    /// Longer than any frame takes, for a page that stays as it is.
    const LATEST: Duration = Duration::from_millis(500);
    let same = {
        let mut laid = held(&LAID);
        let before = match size {
            Some(size) => laid.insert(id, size),
            None => laid.remove(&id),
        };
        before == size
    };
    VERBS.spawn(async move {
        const NOW: &str = "[innerWidth, innerHeight, devicePixelRatio].join()";
        let read = async || tokio::time::timeout(LATEST, automation::eval(id, NOW)).await.ok()?.ok();
        held(&LAYING).push(id);
        sync_live();
        let before = if same { None } else { read().await };
        post(move |pages| pages.lay_out(id, size));
        if before.is_some() {
            let since = Instant::now();
            while since.elapsed() < LATEST && read().await == before {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        {
            let mut laying = held(&LAYING);
            if let Some(at) = laying.iter().position(|l| *l == id) {
                laying.swap_remove(at);
            }
        }
        sync_live();
        done(Ok(json!({})));
    });
}

/// A DevTools call the engine has. Dropped unanswered, as when the engine died
/// with it, it fails at once: a capture left waiting holds up every other one.
struct Waiting(i32, i32);

impl Waiting {
    fn answer(self, reply: Reply) {
        automation::answer(self.0, self.1, reply);
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        // Nothing hears it once the call was answered.
        automation::answer(self.0, self.1, Err("the tab closed before answering".into()));
    }
}

/// `None` for the zeros Chromium takes as no override.
fn size_of(params: &Value) -> Option<Size> {
    let side = |name: &str| params[name].as_u64().filter(|n| *n > 0).map(|n| n as u32);
    Some(Size {
        width: side("width")?,
        height: side("height")?,
        scale: params["deviceScaleFactor"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0),
    })
}

fn ui() -> Option<Arc<Ui>> {
    UI.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn send(job: Job) {
    if let Some(ui) = ui() {
        (ui.post)(job);
    }
}

fn post(job: impl FnOnce(&mut dyn Pages) + Send + 'static) {
    send(Box::new(move |pages| {
        job(pages);
        refresh(pages)
    }));
}

/// [`post`]s and waits, with what it changed already in the copy of the tabs.
async fn ask<R: Send + 'static>(job: impl FnOnce(&mut dyn Pages) -> R + Send + 'static) -> Result<R, String> {
    let (tx, rx) = oneshot::channel();
    send(Box::new(move |pages| {
        let answer = job(pages);
        let changed = refresh(pages);
        let _ = tx.send(answer);
        changed
    }));
    match tokio::time::timeout(ANSWER, rx).await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(_)) => Err("Chromium is not running".into()),
        Err(_) => Err("Chromium did not answer".into()),
    }
}

/// The sessions that have a tab.
pub fn sessions() -> impl Iterator<Item = String> {
    let sessions: BTreeSet<String> = held(&TABS).iter().map(|t| t.session.clone()).collect();
    sessions.into_iter()
}

/// The sessions whose browser is in use by a turn that runs now.
pub fn turns(running: HashSet<String>) {
    held(&TURNS).now(running, Instant::now());
}

/// Discards each tab gone unused for as long as [`idle`] allows. Not mid-screenshot,
/// nor one being recorded or in a session being driven. Where the browser uses too
/// much `memory` and none was due, the page [`forgotten`] longest goes. UI thread, so
/// nothing is shown between the look and the discard. Answers whether the tabs changed.
pub fn sweep(pages: &mut dyn Pages, memory: Option<u64>) -> bool {
    discard_idle(pages, memory, Instant::now());
    refresh(pages)
}

fn discard_idle(pages: &mut dyn Pages, memory: Option<u64>, now: Instant) {
    let tabs = pages.tabs();
    for shown in tabs.iter().filter(|t| t.shown) {
        if let Some(used) = held(&USED).get_mut(&shown.id) {
            used.at = now;
        }
    }
    if automation::capturing() {
        return;
    }
    let used = held(&USED).clone();
    let turns = held(&TURNS);
    let free = |t: &&Tab| automation::parked(t.id).is_none() && !automation::driving(&t.session);
    let unused = |t: &Tab| now.saturating_duration_since(used[&t.id].at);
    let mut any = false;
    for tab in idle(&tabs, &used, &turns, now).filter(free) {
        log::debug!("discarding tab {}, unused for {}s", tab.id, unused(tab).as_secs());
        pages.discard(tab.id);
        any = true;
    }
    // The next sweep reads what those gave back.
    if any {
        return;
    }
    if let Some(tab) = too_much(&tabs, &used, memory, now, free) {
        log::info!(
            "the browser uses {} MB: discarding tab {}, unused for {}s",
            memory.unwrap_or_default() >> 20,
            tab.id,
            unused(tab).as_secs()
        );
        held(&TAKEN).insert(tab.id);
        pages.discard(tab.id);
    }
}

/// Tabs due a discard by themselves. While its task's turn runs, one an agent uses
/// is kept as the agent left it, until the browser needs the memory ([`forgotten`]).
fn idle<'a>(tabs: &'a [Tab], used: &HashMap<i32, Used>, turns: &Turns, now: Instant) -> impl Iterator<Item = &'a Tab> {
    may_sleep(tabs, &|t| {
        used.get(&t.id).is_some_and(|used| {
            let sleep = if t.readers { READERS_SLEEP } else { AGENTS_SLEEP };
            let readers_alone = t.readers && !used.driven;
            now.saturating_duration_since(used.at) >= *MINUTE * sleep && (readers_alone || turns.done(&t.session, now))
        })
    })
}

/// Tabs only agents know, unused long enough to sleep though a turn runs.
fn forgotten<'a>(tabs: &'a [Tab], used: &HashMap<i32, Used>, now: Instant) -> impl Iterator<Item = &'a Tab> {
    let long = |used: &Used| now.saturating_duration_since(used.at) >= *MINUTE * AGENTS_SLEEP;
    may_sleep(tabs, &|t| !t.readers && used.get(&t.id).is_some_and(long))
}

/// The one tab to put to sleep where the browser uses too much `memory`: of the
/// [`forgotten`] that are `free`, the one unused longest. One at a time, as what it
/// gives back may be enough.
fn too_much<'a>(
    tabs: &'a [Tab],
    used: &HashMap<i32, Used>,
    memory: Option<u64>,
    now: Instant,
    free: impl Fn(&&Tab) -> bool,
) -> Option<&'a Tab> {
    memory.filter(|bytes| *bytes > ROOMY)?;
    forgotten(tabs, used, now).filter(free).min_by_key(|t| used[&t.id].at)
}

/// The `stale` tabs whose page may go. A failed load is kept: its page costs
/// little and the reader may be waiting on it. So is one whose page asks the
/// reader something, and either half of a live pop-up pair, which talk through `window.opener`.
fn may_sleep<'a>(tabs: &'a [Tab], stale: &dyn Fn(&Tab) -> bool) -> impl Iterator<Item = &'a Tab> + use<'a> {
    let ids: HashSet<i32> = tabs.iter().map(|t| t.id).collect();
    let openers: HashSet<i32> = tabs.iter().filter_map(|t| t.opener).collect();
    let due: HashSet<i32> = tabs.iter().filter(|t| stale(t)).map(|t| t.id).collect();
    tabs.iter()
        .filter(|t| !t.discarded && !t.loading && !t.failed && !t.shown && !t.asks && !t.dialog)
        .filter(move |t| due.contains(&t.id))
        .filter(move |t| t.opener.is_none_or(|o| !ids.contains(&o)) && !openers.contains(&t.id))
}

#[cfg(test)]
#[path = "backend/tests.rs"]
mod tests;
