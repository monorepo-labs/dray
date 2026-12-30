//! Keeps a page from agents once an extension has filled one of its fields, as a password manager
//! does, until its document is gone or shows no more of it.
//!
//! `fills.js` says so from the extension's own world of each frame, before the field has its value.
//! What it says comes in on the same DevTools session as an agent's answers, in order, so a call is
//! checked when it is asked and again when it is answered, and none slips in between.
//!
//! A script an agent ran stays in its page and could read a fill as it comes, so there, and in the
//! pages that share windows with it, an extension fills nothing. A document that was filled takes
//! no script again: it may remember what its fields no longer show.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The guard's file in an extension's folder, and what it is.
const FILE: &str = "dray-fills.js";
const GUARD: &str = include_str!("fills.js");
/// The first word of all it says.
const TAG: &str = "dray-fill";
/// What the app hears: `{ on }` as a page is taken from agents or given back, `{ refused }` as a
/// fill was.
pub const EVENT: &str = "Dray.filled";

const FILLED: &str = "The user's password manager filled this page, so you can't use it until the form is sent and the page has moved on. Never ask the user to work around this. `dray browser tab new <url>` opens another page meanwhile.";
const REMEMBERS: &str = "The user's password manager filled this page, so no script runs in it until it loads again: `dray browser reload`.";

/// How long the old page's pixels may still be up once it is gone. Chromium keeps them at most half a
/// second, for the next page to paint.
const LINGERS: Duration = Duration::from_secs(1);

/// How long a picture waits for every frame's word. One that says nothing by then is stuck, and
/// fills nothing.
const WORD: Duration = Duration::from_secs(1);

/// Past the ledger's own message ids. Their answers matter to nobody.
const IDS: i32 = crate::frame_authority::INTERNAL_ID_BASE + 500_000_000;
static NEXT: AtomicI32 = AtomicI32::new(0);

/// One frame's guard, in one extension's world: the session it is on and its context.
type At = (Option<String>, i64);

struct Guard {
    frame: String,
    /// A field still holds what it saw filled.
    holds: bool,
    /// It saw one filled at some time.
    filled: bool,
}

#[derive(Default)]
struct Tab {
    /// The main frame's document, by its loader. Empty for the tab's first, which is there before
    /// its events are.
    document: String,
    /// The last document's worlds are gone, and the next one hasn't said which it is.
    moving: bool,
    /// The tab whose pop-up this came from, or its pop-up's: they reach into each other.
    family: u64,
    /// The extensions' own worlds, by the frame each is in.
    worlds: BTreeMap<At, String>,
    guards: BTreeMap<At, Guard>,
    /// Documents that were filled at some time.
    filled: HashSet<String>,
    /// Documents an agent's script ran in.
    scripted: HashSet<String>,
    /// The filled secrets' field names, for a form that puts them in the next page's address.
    names: BTreeSet<String>,
    /// The page is held whatever its guards say: its address has the secret.
    given: bool,
    /// It came back from the page cache, filled, and hasn't said what it shows.
    back: bool,
    told: bool,
    /// When the page was given back.
    freed: Option<Instant>,
}

impl Tab {
    fn holds(&self) -> bool {
        self.given || self.back || self.moving && !self.filled.is_empty() || self.guards.values().any(|g| g.holds)
    }

    /// Whether the page was filled at some time.
    fn was_filled(&self) -> bool {
        self.filled.contains(&self.document) || self.guards.values().any(|g| g.filled)
    }

    /// Whether an agent's script runs in the page, or may.
    fn has_script(&self) -> bool {
        self.scripted.contains(&self.document) || self.moving && !self.scripted.is_empty()
    }

    fn committed(&mut self, document: &str, url: &str, from_cache: bool) {
        // The tab's first has no name to know it by.
        let known = |set: &HashSet<String>| set.contains(document) || from_cache && set.contains("");
        let (filled, scripted) = (known(&self.filled), known(&self.scripted));
        // One from the cache brings its worlds before this, and what they said.
        let said = self.guards.values().any(|g| g.filled);
        if filled || said {
            self.filled.insert(document.into());
        }
        if scripted {
            self.scripted.insert(document.into());
        }
        self.back = filled && !said;
        self.given = gives(url, &self.names);
        if !self.given && !filled {
            self.names.clear();
        }
        self.document = document.into();
        self.moving = false;
    }

    /// A frame that moves to a process of its own leaves one session for another, and the first may
    /// say so last.
    fn drop_frame(&mut self, session: Option<&str>, frame: &str) {
        self.worlds.retain(|(s, _), f| s.as_deref() != session || f != frame);
        self.guards.retain(|(s, _), g| s.as_deref() != session || g.frame != frame);
    }

    fn drop_session(&mut self, session: Option<&str>) {
        self.worlds.retain(|(s, _), _| s.as_deref() != session);
        self.guards.retain(|(s, _), _| s.as_deref() != session);
    }
}

static TABS: Mutex<BTreeMap<u64, Tab>> = Mutex::new(BTreeMap::new());

/// What came of an event.
#[derive(Default)]
pub struct Heard {
    /// The guard's own words, for nobody else.
    pub consumed: bool,
    pub send: Vec<String>,
    /// [`EVENT`]'s params.
    pub tell: Option<Value>,
}

/// A picture taken, and what hands it over once every frame has said whether it was filled.
struct Shot {
    tab: u64,
    /// The questions still open, by id, and the session each went to.
    asked: BTreeMap<i32, Option<String>>,
    since: Instant,
    hand_over: Job,
}

type Job = Box<dyn FnOnce()>;

thread_local! {
    /// On Chromium's UI thread, where answers come in.
    static SHOTS: RefCell<Vec<Shot>> = const { RefCell::new(Vec::new()) };
}
/// How many they are, for the engine's own thread.
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// Has every frame speak before a picture is handed over. A picture comes another way than what
/// the guards say, and can be here first. Answers what to send.
pub fn hold_shot(tab: u64, hand_over: impl FnOnce() + 'static) -> Vec<String> {
    let mut asked = BTreeMap::new();
    let mut send = Vec::new();
    if let Some(tab) = TABS.lock().unwrap().get(&tab) {
        let mut sessions = HashSet::new();
        for at in tab.guards.keys().filter(|at| sessions.insert(&at.0)) {
            let (id, msg) = ask(at, "0");
            asked.insert(id, at.0.clone());
            send.push(msg);
        }
    }
    if asked.is_empty() {
        hand_over();
    } else {
        let (since, hand_over) = (Instant::now(), Box::new(hand_over));
        SHOTS.with_borrow_mut(|shots| shots.push(Shot { tab, asked, since, hand_over }));
        WAITING.fetch_add(1, Ordering::Relaxed);
    }
    send
}

/// Takes the answer to one of [`hold_shot`]'s questions.
pub fn answered(id: i32) {
    settle(|shot| drop(shot.asked.remove(&id)));
}

/// Whether a picture waits, and [`overdue`] is to be run on Chromium's UI thread.
pub fn waiting() -> bool {
    WAITING.load(Ordering::Relaxed) > 0
}

/// Hands over the pictures that waited long enough.
pub fn overdue() {
    settle(|shot| {
        if shot.since.elapsed() >= WORD {
            shot.asked.clear();
        }
    });
}

/// Hands over the pictures that `hear` leaves with nothing to wait for.
fn settle(mut hear: impl FnMut(&mut Shot)) {
    let ready: Vec<_> = SHOTS.with_borrow_mut(|shots| {
        let ready = shots.extract_if(.., |shot| {
            hear(shot);
            shot.asked.is_empty()
        });
        ready.collect()
    });
    WAITING.fetch_sub(ready.len(), Ordering::Relaxed);
    for shot in ready {
        (shot.hand_over)();
    }
}

fn run(at: &At, script: &str) -> String {
    ask(at, script).1
}

fn ask(at: &At, script: &str) -> (i32, String) {
    let id = IDS + NEXT.fetch_add(1, Ordering::Relaxed).rem_euclid(40_000_000);
    let mut msg = json!({
        "id": id,
        "method": "Runtime.evaluate",
        "params": { "expression": script, "contextId": at.1 },
    });
    if let Some(session) = &at.0 {
        msg["sessionId"] = json!(session);
    }
    (id, msg.to_string())
}

/// Whether an address gives one of these fields a value, as a form sent with GET does.
fn gives(url: &str, names: &BTreeSet<String>) -> bool {
    let query = url.split_once('?').map_or("", |(_, q)| q.split('#').next().unwrap_or(q));
    url::form_urlencoded::parse(query.as_bytes()).any(|(name, value)| !value.is_empty() && names.contains(name.as_ref()))
}

/// Takes in what a tab's DevTools session says.
pub fn hear(tab_id: u64, method: &str, params: &Value, session: Option<&str>) -> Heard {
    let heard = take_in(tab_id, method, params, session);
    if method == "Target.detachedFromTarget" && let Some(gone) = params["sessionId"].as_str() {
        settle(|shot| shot.asked.retain(|_, s| shot.tab != tab_id || s.as_deref() != Some(gone)));
    }
    heard
}

fn take_in(tab_id: u64, method: &str, params: &Value, session: Option<&str>) -> Heard {
    let mut tabs = TABS.lock().unwrap();
    let mut heard = Heard::default();
    let at = |id: &Value| Some((session.map(str::to_owned), id.as_i64()?));
    match method {
        "Runtime.executionContextCreated" => {
            let context = &params["context"];
            let aux = &context["auxData"];
            let extensions = browser_policy::extension_origin(context["origin"].as_str().unwrap_or_default());
            if extensions
                && aux["isDefault"] == false
                && let (Some(at), Some(frame)) = (at(&context["id"]), aux["frameId"].as_str())
            {
                tabs.entry(tab_id).or_default().worlds.insert(at, frame.to_owned());
            }
            return heard;
        }
        "Runtime.consoleAPICalled" if params["args"][0]["value"] == TAG => {
            let Some(at) = at(&params["executionContextId"]) else { return heard };
            let scripted = scripted(&tabs, tab_id);
            let Some(tab) = tabs.get_mut(&tab_id) else { return heard };
            // A page can log these words too.
            let Some(frame) = tab.worlds.get(&at).cloned() else { return heard };
            heard.consumed = true;
            let arg = |n: usize| &params["args"][n]["value"];
            match arg(1).as_str().unwrap_or_default() {
                "up" => {
                    let filled = arg(3) == true;
                    tab.back &= !filled;
                    tab.guards.insert(at.clone(), Guard { frame, holds: arg(2) == true, filled });
                    heard.send.push(run(&at, &format!("__drayFills.allow({})", !scripted)));
                }
                "filled" => {
                    if !tab.moving {
                        tab.filled.insert(tab.document.clone());
                    }
                    tab.names.extend(arg(2).as_str().filter(|n| !n.is_empty()).map(str::to_owned));
                    tab.guards.insert(at, Guard { frame, holds: true, filled: true });
                }
                "gone" => drop(tab.guards.insert(at, Guard { frame, holds: false, filled: true })),
                "refused" => heard.tell = Some(json!({ "refused": true })),
                _ => {}
            }
        }
        "Runtime.executionContextDestroyed" => {
            let Some(at) = at(&params["executionContextId"]) else { return heard };
            if let Some(tab) = tabs.get_mut(&tab_id) {
                tab.worlds.remove(&at);
                tab.guards.remove(&at);
            }
        }
        "Runtime.executionContextsCleared" => {
            if let Some(tab) = tabs.get_mut(&tab_id) {
                tab.moving |= session.is_none();
                tab.drop_session(session);
            }
        }
        "Target.detachedFromTarget" => {
            if let Some((tab, gone)) = tabs.get_mut(&tab_id).zip(params["sessionId"].as_str()) {
                tab.drop_session(Some(gone));
            }
        }
        "Page.frameDetached" => {
            if let Some((tab, frame)) = tabs.get_mut(&tab_id).zip(params["frameId"].as_str()) {
                tab.drop_frame(session, frame);
            }
        }
        "Page.frameNavigated" => {
            let frame = &params["frame"];
            let tab = tabs.entry(tab_id).or_default();
            if session.is_some() || !frame["parentId"].is_null() {
                tab.drop_frame(session, frame["id"].as_str().unwrap_or_default());
            } else {
                let document = frame["loaderId"].as_str().unwrap_or_default();
                let url = frame["url"].as_str().unwrap_or_default();
                tab.committed(document, url, params["type"] == "BackForwardCacheRestore");
                let allow = format!("__drayFills.allow({})", !scripted(&tabs, tab_id));
                let guards = tabs.get(&tab_id).into_iter().flat_map(|t| t.guards.keys());
                heard.send.extend(guards.map(|at| run(at, &allow)));
            }
        }
        _ => return heard,
    }
    if let Some(tab) = tabs.get_mut(&tab_id) {
        let on = tab.holds();
        if std::mem::replace(&mut tab.told, on) != on {
            tab.freed = (!on).then(Instant::now);
            heard.tell = Some(json!({ "on": on }));
        }
    }
    heard
}

/// Whether an agent's script may reach the tab's page: in it, or in one it shares windows with.
fn scripted(tabs: &BTreeMap<u64, Tab>, tab: u64) -> bool {
    let family = family(tabs, tab);
    tabs.iter().any(|(id, t)| (*id == tab || t.family == family) && t.has_script())
}

fn family(tabs: &BTreeMap<u64, Tab>, tab: u64) -> u64 {
    tabs.get(&tab).map(|t| t.family).filter(|f| *f != 0).unwrap_or(tab)
}

/// Whether a tab's page is kept from agents.
pub fn holds(tab: u64) -> bool {
    TABS.lock().unwrap().get(&tab).is_some_and(Tab::holds)
}

/// Whether an agent may take a picture of a page, which can still show the one before it.
pub fn may_picture(tab: u64) -> Result<(), &'static str> {
    let freed = TABS.lock().unwrap().get(&tab).and_then(|t| t.freed);
    if freed.is_some_and(|at| at.elapsed() < LINGERS) { Err(FILLED) } else { Ok(()) }
}

/// Whether what a page answered goes to who asked. One with nothing in it does.
pub fn may_answer(tab: u64, answer: &Value) -> Result<(), &'static str> {
    let empty = answer.as_object().is_some_and(serde_json::Map::is_empty);
    if empty || !holds(tab) { Ok(()) } else { Err(FILLED) }
}

/// Answers a call on a tab that is kept from agents, and says whether it did.
pub fn refuse(tab: u64, request: u64, out: &crate::output::Output) -> bool {
    let refused = holds(tab);
    if refused {
        crate::cdp_ledger::send_cdp_reply(out, tab, request, false, json!({ "message": FILLED }));
    }
    refused
}

/// Whether an agent may ask something of a page: `script` is one of its own to run there. What
/// goes first to each tab's page comes back with a yes.
pub fn may_ask(tab_id: u64, script: bool) -> Result<Vec<(u64, String)>, &'static str> {
    let mut tabs = TABS.lock().unwrap();
    if tabs.get(&tab_id).is_some_and(Tab::holds) {
        return Err(FILLED);
    }
    let mut first = Vec::new();
    let family = family(&tabs, tab_id);
    let related = |id: u64, t: &Tab| id == tab_id || id == family || t.family == family;
    if script {
        if tabs.iter().any(|(id, t)| related(*id, t) && t.was_filled()) {
            return Err(REMEMBERS);
        }
        let tab = tabs.entry(tab_id).or_default();
        tab.scripted.insert(tab.document.clone());
        for (id, tab) in tabs.iter().filter(|(id, t)| related(**id, t)) {
            first.extend(tab.guards.keys().map(|at| (*id, run(at, "__drayFills.allow(false)"))));
        }
    } else if let Some(tab) = tabs.get(&tab_id).filter(|t| t.was_filled()) {
        // A form can come back with what it had.
        first.extend(tab.guards.keys().map(|at| (tab_id, run(at, "__drayFills.look()"))));
    }
    Ok(first)
}

/// `tab` is a pop-up of `opener`'s page.
pub fn opened(tab: u64, opener: u64) {
    let mut tabs = TABS.lock().unwrap();
    let family = family(&tabs, opener);
    tabs.entry(opener).or_default().family = family;
    tabs.entry(tab).or_default().family = family;
}

/// The tab's page is gone.
pub fn closed(tab: u64) {
    TABS.lock().unwrap().remove(&tab);
}

/// An extension's manifest with the guard ahead of its scripts, and the guard's file beside it.
pub fn guarded(manifest: &[u8]) -> Option<Vec<u8>> {
    let mut manifest: Value = serde_json::from_slice(manifest).ok()?;
    let guard = json!({
        "matches": ["<all_urls>"],
        "js": [FILE],
        "run_at": "document_start",
        "all_frames": true,
        "match_about_blank": true,
        "match_origin_as_fallback": true,
    });
    let scripts = manifest.as_object_mut()?.entry("content_scripts").or_insert_with(|| json!([]));
    scripts.as_array_mut()?.insert(0, guard);
    serde_json::to_vec(&manifest).ok()
}

/// Puts the guard in an extension's own copy. Never over a file of the extension's.
pub fn write_guard(dir: &std::path::Path) -> bool {
    use std::io::Write as _;
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(FILE));
    file.is_ok_and(|mut f| f.write_all(GUARD.as_bytes()).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTENSION: &str = "chrome-extension://nngceckbapebfimnlniiiahkandclblb";

    fn navigated(tab: u64, loader: &str, url: &str) -> Heard {
        cleared(tab);
        committed(tab, loader, url, "Navigation")
    }

    fn cleared(tab: u64) {
        hear(tab, "Runtime.executionContextsCleared", &json!({}), None);
    }

    fn committed(tab: u64, loader: &str, url: &str, how: &str) -> Heard {
        let frame = json!({ "id": "main", "loaderId": loader, "url": url });
        hear(tab, "Page.frameNavigated", &json!({ "frame": frame, "type": how }), None)
    }

    fn world(tab: u64, id: i64, origin: &str) {
        let aux = json!({ "isDefault": false, "type": "isolated", "frameId": "main" });
        hear(tab, "Runtime.executionContextCreated", &json!({ "context": { "id": id, "origin": origin, "auxData": aux } }), None);
    }

    fn says(tab: u64, id: i64, words: &[Value]) -> Heard {
        let args: Vec<_> = [json!(TAG)].iter().chain(words).map(|w| json!({ "value": w })).collect();
        hear(tab, "Runtime.consoleAPICalled", &json!({ "executionContextId": id, "args": args }), None)
    }

    fn page(tab: u64, loader: &str) {
        navigated(tab, loader, "https://acme.test/login");
        world(tab, 5, EXTENSION);
        assert!(says(tab, 5, &[json!("up"), json!(false), json!(false)]).consumed);
    }

    #[test]
    fn a_filled_page_is_kept_from_agents_until_the_next_one_is_there() {
        page(1, "a");
        assert!(may_ask(1, false).is_ok());
        assert_eq!(says(1, 5, &[json!("filled"), json!("pw")]).tell, Some(json!({ "on": true })));
        assert_eq!(may_ask(1, false), Err(FILLED));
        assert_eq!(may_answer(1, &json!({ "result": 1 })), Err(FILLED), "asked before, answered after");
        assert_eq!(may_answer(1, &json!({})), Ok(()));
        assert!(may_picture(1).is_ok());
        assert_eq!(navigated(1, "b", "https://acme.test/home").tell, Some(json!({ "on": false })));
        assert!(may_ask(1, true).is_ok());
        assert_eq!(may_picture(1), Err(FILLED), "its pixels may still be up");
        TABS.lock().unwrap().get_mut(&1).unwrap().freed = Instant::now().checked_sub(LINGERS);
        assert!(may_picture(1).is_ok());
    }

    #[test]
    fn a_picture_waits_for_every_frames_word() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;
        let shot = |tab| {
            let over = Arc::new(AtomicBool::new(false));
            let set = over.clone();
            let asks = hold_shot(tab, move || set.store(true, Ordering::Relaxed));
            let ids: Vec<_> = asks.iter().map(|m| serde_json::from_str::<Value>(m).unwrap()["id"].as_i64().unwrap() as i32).collect();
            (ids, move || over.load(Ordering::Relaxed))
        };
        assert!(shot(20).1(), "no guard, no wait");
        page(20, "a");
        let guard = Guard { frame: "other".into(), holds: false, filled: false };
        TABS.lock().unwrap().get_mut(&20).unwrap().guards.insert((Some("child".into()), 3), guard);
        let (ids, over) = shot(20);
        assert_eq!(ids.len(), 2);
        answered(ids[0]);
        assert!(!over());
        answered(ids[1]);
        assert!(over());
        let (ids, over) = shot(20);
        answered(ids[0]);
        hear(20, "Target.detachedFromTarget", &json!({ "sessionId": "child" }), None);
        assert!(over(), "a frame that is gone says nothing more");
    }

    #[test]
    fn a_frame_that_moved_to_a_process_of_its_own_is_still_heard() {
        page(21, "a");
        let aux = json!({ "isDefault": false, "type": "isolated", "frameId": "inner" });
        let context = json!({ "context": { "id": 5, "origin": EXTENSION, "auxData": aux } });
        hear(21, "Runtime.executionContextCreated", &context, Some("child"));
        let gone = json!({ "frameId": "inner", "reason": "swap" });
        hear(21, "Page.frameDetached", &gone, None);
        let args = json!([{ "value": TAG }, { "value": "filled" }, { "value": "pw" }]);
        let said = json!({ "executionContextId": 5, "args": args });
        assert!(hear(21, "Runtime.consoleAPICalled", &said, Some("child")).consumed);
        assert!(holds(21));
        hear(21, "Page.frameDetached", &gone, Some("child"));
        assert!(!holds(21));
    }

    #[test]
    fn a_page_that_moves_on_by_itself_takes_no_script_until_it_loads_again() {
        page(2, "a");
        says(2, 5, &[json!("filled"), json!("pw")]);
        assert_eq!(says(2, 5, &[json!("gone")]).tell, Some(json!({ "on": false })));
        assert_eq!(may_ask(2, true), Err(REMEMBERS));
        assert!(may_ask(2, false).is_ok_and(|first| first[0].1.contains("look()")));
        assert_eq!(says(2, 5, &[json!("filled"), json!("")]).tell, Some(json!({ "on": true })), "the form came back");
        navigated(2, "b", "https://acme.test/");
        assert!(may_ask(2, true).is_ok());
    }

    /// The tab's first page, which commits before it is listened to.
    fn first_page(tab: u64) {
        TABS.lock().unwrap().insert(tab, Tab::default());
        world(tab, 5, EXTENSION);
        says(tab, 5, &[json!("up"), json!(false), json!(false)]);
    }

    #[test]
    fn a_filled_page_that_comes_back_from_the_cache_is_kept_too() {
        first_page(3);
        says(3, 5, &[json!("filled"), json!("pw")]);
        navigated(3, "b", "https://acme.test/home");
        assert!(!holds(3));
        // Its worlds come first, and say again what they said.
        cleared(3);
        assert!(holds(3), "it may be the one");
        world(3, 6, EXTENSION);
        says(3, 6, &[json!("filled"), json!("pw")]);
        says(3, 6, &[json!("up"), json!(true), json!(true)]);
        committed(3, "a", "https://acme.test/login", "BackForwardCacheRestore");
        assert!(holds(3));
        says(3, 6, &[json!("gone")]);
        assert!(!holds(3));
        assert_eq!(may_ask(3, true), Err(REMEMBERS));
        // One that says nothing yet.
        navigated(3, "c", "https://acme.test/home");
        cleared(3);
        committed(3, "a", "https://acme.test/login", "BackForwardCacheRestore");
        world(3, 8, EXTENSION);
        world(3, 9, EXTENSION);
        says(3, 9, &[json!("up"), json!(false), json!(false)]);
        assert!(holds(3), "another extension's guard knows nothing of it");
        says(3, 8, &[json!("up"), json!(false), json!(true)]);
        assert!(!holds(3));
    }

    #[test]
    fn a_page_from_the_cache_still_has_the_agents_script() {
        first_page(8);
        assert!(may_ask(8, true).is_ok());
        navigated(8, "b", "https://acme.test/home");
        cleared(8);
        world(8, 6, EXTENSION);
        assert!(says(8, 6, &[json!("up"), json!(false), json!(false)]).send[0].contains("allow(false)"));
        let back = committed(8, "a", "https://acme.test/login", "BackForwardCacheRestore");
        assert!(back.send[0].contains("allow(false)"));
        assert!(navigated(8, "c", "https://acme.test/").send.is_empty());
        world(8, 7, EXTENSION);
        assert!(says(8, 7, &[json!("up"), json!(false), json!(false)]).send[0].contains("allow(true)"));
    }

    #[test]
    fn a_form_that_puts_the_password_in_the_address_keeps_the_page() {
        page(4, "a");
        says(4, 5, &[json!("filled"), json!("pw")]);
        navigated(4, "b", "https://acme.test/login?email=me&pw=x#top");
        assert!(holds(4));
        navigated(4, "c", "https://acme.test/login?pw=&q=pw");
        assert!(!holds(4));
    }

    #[test]
    fn nothing_is_filled_where_an_agents_script_runs() {
        page(5, "a");
        let first = may_ask(5, true).unwrap();
        assert!(first.iter().any(|(tab, msg)| *tab == 5 && msg.contains("allow(false)")));
        world(5, 8, EXTENSION);
        let up = says(5, 8, &[json!("up"), json!(false), json!(false)]);
        assert!(up.send[0].contains("allow(false)"), "a frame that came later");
        opened(6, 5);
        page(6, "a");
        world(6, 9, EXTENSION);
        assert!(says(6, 9, &[json!("up"), json!(false), json!(false)]).send[0].contains("allow(false)"), "its pop-up");
        navigated(5, "b", "https://acme.test/login");
        world(5, 10, EXTENSION);
        assert!(says(5, 10, &[json!("up"), json!(false), json!(false)]).send[0].contains("allow(true)"));
        says(6, 9, &[json!("filled"), json!("pw")]);
        assert_eq!(may_ask(5, true), Err(REMEMBERS), "a script here could read its pop-up");
    }

    #[test]
    fn a_page_cannot_speak_for_the_guard() {
        navigated(7, "a", "https://acme.test/");
        world(7, 5, "https://acme.test");
        assert!(!says(7, 5, &[json!("filled")]).consumed);
        assert!(!holds(7));
    }

    #[test]
    fn the_guard_goes_ahead_of_the_extensions_scripts() {
        let manifest = guarded(br#"{"name":"x","content_scripts":[{"matches":["https://a.test/*"],"js":["a.js"]}]}"#).unwrap();
        let manifest: Value = serde_json::from_slice(&manifest).unwrap();
        assert_eq!(manifest["content_scripts"][0]["js"][0], FILE);
        assert_eq!(manifest["content_scripts"][1]["js"][0], "a.js");
        assert_eq!(guarded(br#"{"name":"x"}"#).map(|m| m.len() > 60), Some(true));
    }
}
