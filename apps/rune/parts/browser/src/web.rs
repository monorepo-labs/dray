//! What the app knows of every session's browser (`lib/browser.ts`): the tabs
//! as the engine reports them, and what the engine never hears of, such as blank
//! tabs, half-typed addresses, device sizes and dev servers that stopped.
//!
//! Pure state. Calls are in `calls.rs`. Where React hides the page behind a
//! picture of itself so a menu can be read over it, this does nothing: the page
//! is one more thing the window draws.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::address::{Visit, host_of, loopback, matching};
use crate::extensions::Extension;
use crate::icons::Icons;
use crate::page_menu;
use crate::prompts::Prompts;

/// One page, as `browser_tabs` carries it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Tab {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub favicon: String,
    pub loading: bool,
    pub active: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The main frame's last load failure, in Chromium's own words.
    pub error: Option<String>,
    /// Its page crashed, and no other has come up since.
    pub crashed: bool,
    /// The colour at the top of the page, `rgb(r, g, b)`, once it has loaded.
    pub background: Option<String>,
}

/// A new tab is nothing until it has an address: the engine is not told of it,
/// and the start page is drawn where the page would be.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blanks {
    pub ids: Vec<u32>,
    pub active: Option<u32>,
}

/// The built-in shared profile, every session's unless something says otherwise.
pub const SHARED: &str = "default";
/// A session's pick of a profile of its own.
pub const OWN: &str = "task";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

/// The shared profile is first, always.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Profiles {
    pub per_task: bool,
    pub profiles: Vec<Profile>,
    /// Session to a profile's id or [`OWN`], where the reader picked one.
    pub sessions: HashMap<String, String>,
    /// Space to the same, for its sessions with no pick.
    pub spaces: HashMap<String, String>,
}

impl Profiles {
    pub fn named(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    fn valid<'a>(&self, id: Option<&'a String>) -> Option<&'a str> {
        id.map(String::as_str)
            .filter(|id| *id == OWN || self.named(id).is_some())
    }

    /// Where a session in `space` with no pick of its own opens.
    pub fn usual(&self, space: Option<&str>) -> &str {
        self.valid(space.and_then(|s| self.spaces.get(s)))
            .unwrap_or(if self.per_task { OWN } else { SHARED })
    }

    /// The session's pick, else its space's, else the setting's. A pick of a
    /// deleted profile reads as none.
    pub fn of(&self, session: &str, space: Option<&str>) -> &str {
        self.valid(self.sessions.get(session))
            .unwrap_or_else(|| self.usual(space))
    }
}

/// A size to lay the page out at. `preset` is a device's id, or `responsive`.
#[derive(Clone, Debug, PartialEq)]
pub struct Viewport {
    pub preset: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Device {
    pub id: String,
    pub label: String,
    pub width: u32,
    pub height: u32,
}

/// `share` is the server's public link, where somebody shared it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct LocalServer {
    pub port: u16,
    pub process: String,
    pub mine: bool,
    pub share: Option<String>,
}

/// A tab left on a dev server that stopped. `session` runs it; `None` is a port
/// this app never opened for one, which nobody can be asked about. `retrying`
/// is a load under way since: the page stays put through it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stopped {
    pub port: u16,
    pub session: Option<String>,
    pub since: i64,
    pub retrying: bool,
}

struct Failure {
    url: String,
    at: i64,
    error: String,
}

/// Whose server one of this machine's loopback ports was opened as, and its
/// port where it runs: a forward hides both.
struct Served {
    session: String,
    port: u16,
    forwarded: bool,
}

/// The address of a tab the engine is still making, and the blank that asked.
struct Opening {
    url: String,
    blank: Option<u32>,
}

/// A tab an agent's verb touched lately.
#[derive(Default)]
struct Driven {
    /// The verbs still running, by run.
    runs: BTreeMap<u64, String>,
    doing: String,
    until: i64,
}

/// Held past the verb, since the agent thinks between verbs, and a mark that
/// blinks off meanwhile says the tab is the reader's again a moment too soon.
const DRIVEN_HOLD: i64 = 8_000;
/// Past the longest a verb runs.
const RUNNING_CAP: i64 = 60_000;

/// One pane of a browser: a session's, or a split pane pinned to one tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub session: String,
    pub tab: Option<i64>,
}

impl Pane {
    pub fn key(&self) -> String {
        match self.tab {
            Some(tab) => format!("browser/{}/{tab}", self.session),
            None => format!("browser/{}", self.session),
        }
    }
}

/// A pane's URL field.
#[derive(Default)]
pub struct Field {
    pub edit: TextEdit,
    pub focused: bool,
    pub highlight: Option<usize>,
    pub dismissed: bool,
    pub visits: Vec<Visit>,
    /// Its width, which the suggestions under it take.
    pub width: f32,
}

/// The load line: whether this load has been drawn at nothing yet, to grow from
/// there, and the row's width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crawl {
    pub begun: bool,
    pub width: f32,
}

/// The size bar's fields and question, one browser at a time.
#[derive(Default)]
pub struct Sizes {
    pub of: String,
    pub width: TextEdit,
    pub height: TextEdit,
    pub name: TextEdit,
    pub deleting: Option<String>,
    /// The page's room, which responsive mode shows and keeps.
    pub room: (u32, u32),
}

/// Each browser's tasks, with the `list_version` they were worked out at.
pub type Tasks = HashMap<String, (u64, Rc<[String]>)>;

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Sending,
    Sent,
    Failed(String),
}

/// The dev servers a page on screen lists, from its coming up to its going: the
/// next one starts with none, or it would offer a port that has stopped since.
pub struct Servers {
    pub pane: Pane,
    /// The element that wants them read, and which run of the reads is its own.
    pub watch: String,
    /// `None` while the window is behind another.
    pub run: Option<u64>,
    /// Each owner's, as last read.
    pub lists: HashMap<String, Vec<LocalServer>>,
    /// Owners still to answer.
    pub asking: HashSet<String>,
    /// The stopped server the page is about is listed again.
    pub back: bool,
}

impl Servers {
    /// None read yet.
    pub fn new(pane: &Pane) -> Servers {
        Servers {
            pane: pane.clone(),
            watch: String::new(),
            run: None,
            lists: HashMap::new(),
            asking: HashSet::new(),
            back: false,
        }
    }
}

/// A page with no tab of its own: closed, or back and not loaded yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParkedPage {
    pub url: String,
    pub title: String,
    pub favicon: String,
}

#[derive(Default)]
pub struct Web {
    /// This computer's own name, once read.
    pub host: Option<String>,
    pub tabs: HashMap<String, Vec<Tab>>,
    /// Sessions whose tabs were asked for. The events keep them after that.
    pub fetched: HashSet<String>,
    blanks: HashMap<String, Blanks>,
    last_blank: u32,
    /// The blank whose address is on its way to being a page.
    submitted: HashMap<String, u32>,
    opening: HashMap<String, Opening>,
    drafts: HashMap<String, String>,
    parked: HashMap<(String, u32), ParkedPage>,
    /// Why the last open in a session failed.
    pub errors: HashMap<String, String>,
    recording: HashMap<String, (i64, i64)>,
    driven: HashMap<i64, Driven>,
    failed: HashMap<i64, Failure>,
    served: HashMap<u16, Served>,
    pub profiles: Option<Profiles>,
    /// The extensions installed, once read.
    pub extensions: Vec<Extension>,
    /// The one whose popup was asked for last, which comes up under its icon.
    pub popup_of: Option<String>,
    /// Session to the space it is filed in, as last told to the engine.
    pub spaces: BTreeMap<String, String>,
    pub viewports: HashMap<String, Viewport>,
    pub responsive: HashSet<String>,

    pub fields: HashMap<String, Field>,
    pub crawls: HashMap<String, Crawl>,
    pub sizes: Sizes,
    pub icons: Icons,
    /// By the page that lists them.
    pub servers: HashMap<String, Servers>,
    pub last_run: u64,
    /// As last worked out, since a draw asks for them more than once.
    pub tasks: RefCell<Tasks>,
    pub recent: HashMap<String, Vec<Visit>>,
    /// The `session:port` being shared, and whether it waits on a certificate.
    pub sharing: HashMap<String, (String, bool)>,
    pub copied: Option<String>,
    /// The start page's row or button under the pointer.
    pub over: Option<String>,
    /// How wide each of the share button's labels is, to slide out to.
    pub labels: HashMap<&'static str, f32>,
    pub asked: HashMap<(String, i64), Ask>,
    /// The session to show the Browser view of, once the page a link opened is there.
    pub wanted: Option<String>,
    /// What each tab's page is asking the reader.
    pub prompts: Prompts,
    pub page_menu: Option<page_menu::Asked>,
    /// Where a field's keys go once its question is gone.
    pub nowhere: TextEdit,
    /// How wide the download's bar has to fill.
    pub download: f32,
    /// How many times the profiles have been told, not asked for.
    pub heard: u32,
    /// Whether the browser last on screen was a new tab.
    pub typing: bool,
    /// When the timer already running fires, for the marks that run out.
    pub alarm: Option<i64>,
    /// Whether a recording's clock is being drawn again each second.
    pub ticking: bool,
}

impl Web {
    /// Tabs as the engine reports them. One arriving is what the new tab on
    /// screen was waiting for, whoever opened it, and it becomes that page.
    pub fn land(&mut self, session: &str, tabs: Vec<Tab>, now: i64) {
        if tabs.len() > self.tabs.get(session).map_or(0, Vec::len) {
            let from = self.submitted.remove(session).or(self.blanks(session).active);
            if let Some((b, from)) = self.blanks.get_mut(session).zip(from)
                && b.ids.contains(&from)
            {
                b.ids.retain(|id| *id != from);
                if b.active == Some(from) {
                    b.active = None;
                }
                self.drafts.remove(&blank_key(session, from));
            }
            self.errors.remove(session);
            self.opening.remove(session);
        }
        self.know(session, tabs, now);
    }

    /// Says that an extension was kept from filling a session's page, until that page has gone.
    pub fn unfilled(&mut self, session: String, kept: bool) -> bool {
        const WHY: &str = "An agent ran a script in this page. Reload it to fill it in.";
        if kept {
            self.errors.insert(session, WHY.into());
        } else if self.errors.get(&session).is_some_and(|e| e == WHY) {
            self.errors.remove(&session);
        } else {
            return false;
        }
        true
    }

    /// The first read of a session's tabs, which is no tab arriving.
    pub fn know(&mut self, session: &str, tabs: Vec<Tab>, now: i64) {
        self.note_failures(&tabs, now);
        for old in self.tabs.get(session).into_iter().flatten() {
            self.icons.turn(old, tabs.iter().find(|t| t.id == old.id));
        }
        self.fetched.insert(session.into());
        self.tabs.insert(session.into(), tabs);
        self.sync();
    }

    fn note_failures(&mut self, tabs: &[Tab], now: i64) {
        for t in tabs {
            let seen = self.failed.get(&t.id).filter(|f| f.url == t.url);
            if let Some(error) = &t.error {
                let at = seen.map_or(now, |f| f.at);
                let (url, error) = (t.url.clone(), error.clone());
                self.failed.insert(t.id, Failure { url, at, error });
            } else if !t.loading || seen.is_none() {
                // Kept through a retry's load, so Retry does not restart the clock.
                self.failed.remove(&t.id);
            }
        }
    }

    pub fn pages(&self, session: &str) -> &[Tab] {
        self.tabs.get(session).map_or(&[], Vec::as_slice)
    }

    pub fn page(&self, session: &str, id: i64) -> Option<&Tab> {
        self.pages(session).iter().find(|t| t.id == id)
    }

    pub fn active(&self, session: &str) -> Option<&Tab> {
        self.pages(session).iter().find(|t| t.active)
    }

    /// The page a pane shows: none under a blank tab, or a split pane's once closed.
    pub fn current(&self, pane: &Pane) -> Option<&Tab> {
        match pane.tab {
            Some(id) => self.page(&pane.session, id),
            None if self.blanks(&pane.session).active.is_some() => None,
            None => self.active(&pane.session),
        }
    }

    /// Marks the tab active ahead of the event saying so, or a second step
    /// pressed before it lands starts from the tab it just left.
    pub fn activate(&mut self, session: &str, id: i64) {
        if self.page(session, id).is_none() {
            return;
        }
        for t in self.tabs.get_mut(session).into_iter().flatten() {
            t.active = t.id == id;
        }
        self.sync();
    }

    pub fn blanks(&self, session: &str) -> Blanks {
        self.blanks.get(session).cloned().unwrap_or_default()
    }

    /// Opens another blank tab and shows it.
    pub fn new_blank(&mut self, session: &str) -> u32 {
        let id = self.add_blank(session, None);
        self.blanks.entry(session.into()).or_default().active = Some(id);
        self.sync();
        id
    }

    /// Adds a blank without showing it, or a reopened page held unloaded until
    /// it is picked, as a browser restores a tab.
    pub fn add_blank(&mut self, session: &str, page: Option<ParkedPage>) -> u32 {
        self.last_blank += 1;
        let id = self.last_blank;
        if let Some(page) = page {
            self.parked.insert((session.into(), id), page);
        }
        self.blanks.entry(session.into()).or_default().ids.push(id);
        id
    }

    /// Leaves the blank tabs where they are, for a page to be shown instead.
    pub fn leave_blanks(&mut self, session: &str) {
        self.errors.remove(session);
        if let Some(b) = self.blanks.get_mut(session) {
            b.active = None;
        }
        self.sync();
    }

    /// Leaves the blank on screen for another view, closing one with nothing
    /// typed in it and no page on its way.
    pub fn leave_blank(&mut self, session: &str) {
        let Some(id) = self.blanks(session).active else { return };
        let loading = self.opening.get(session).is_some_and(|o| o.blank == Some(id));
        let typed = self.drafts.get(&blank_key(session, id));
        if loading || typed.is_some_and(|t| !t.trim().is_empty()) {
            self.leave_blanks(session);
        } else {
            self.close_blank(session, id);
        }
    }

    /// Shows a blank. A parked page in it is taken out, for the caller to load.
    pub fn pick_blank(&mut self, session: &str, id: u32) -> Option<ParkedPage> {
        self.errors.remove(session);
        self.blanks.entry(session.into()).or_default().active = Some(id);
        self.sync();
        self.parked.remove(&(session.into(), id))
    }

    /// Drops a blank, answering the page it held.
    pub fn close_blank(&mut self, session: &str, id: u32) -> Option<ParkedPage> {
        self.drafts.remove(&blank_key(session, id));
        if self.blanks(session).active == Some(id) {
            self.errors.remove(session);
        }
        if let Some(b) = self.blanks.get_mut(session) {
            b.ids.retain(|i| *i != id);
            b.active = b.active.filter(|a| *a != id);
        }
        self.sync();
        self.parked.remove(&(session.into(), id))
    }

    pub fn parked(&self, session: &str, id: u32) -> Option<&ParkedPage> {
        self.parked.get(&(session.into(), id))
    }

    /// An open sent off: its address shows at once where a tab must be made first.
    pub fn opens(&mut self, session: &str, url: &str, new_tab: bool, blank: Option<u32>) {
        self.errors.remove(session);
        if let Some(blank) = blank {
            self.submitted.insert(session.into(), blank);
        }
        if new_tab || self.active(session).is_none() {
            let blank = blank.or(self.blanks(session).active);
            self.opening.insert(session.into(), Opening { url: url.into(), blank });
        }
        self.sync();
    }

    pub fn open_failed(&mut self, session: &str, url: &str, blank: Option<u32>, error: String) {
        if self.submitted.get(session).copied() == blank {
            self.submitted.remove(session);
        }
        if self.opening.get(session).is_some_and(|o| o.url == url) {
            self.opening.remove(session);
        }
        self.errors.insert(session.into(), error);
        self.sync();
    }

    /// Only on the blank that asked for it, so another blank stays empty.
    pub fn opening(&self, session: &str) -> Option<&str> {
        let held = self.opening.get(session)?;
        (held.blank == self.blanks(session).active).then_some(held.url.as_str())
    }

    /// The address a pane's field shows with nothing typed into it.
    pub fn address(&self, pane: &Pane) -> &str {
        match self.current(pane) {
            Some(tab) => &tab.url,
            None => self.opening(&pane.session).unwrap_or_default(),
        }
    }

    pub fn loading(&self, pane: &Pane) -> bool {
        match self.current(pane) {
            Some(tab) => tab.loading,
            None => self.opening(&pane.session).is_some(),
        }
    }

    /// Per tab, as a browser's are: each new tab keeps what was typed into it.
    fn draft_key(&self, pane: &Pane) -> String {
        match self.blanks(&pane.session).active.filter(|_| pane.tab.is_none()) {
            Some(blank) => blank_key(&pane.session, blank),
            None => format!("{}:page:{}", pane.session, self.current(pane).map_or(-1, |t| t.id)),
        }
    }

    pub fn draft(&self, pane: &Pane) -> Option<&str> {
        self.drafts.get(&self.draft_key(pane)).map(String::as_str)
    }

    pub fn set_draft(&mut self, pane: &Pane, typed: Option<String>) {
        let key = self.draft_key(pane);
        match typed {
            Some(typed) => self.drafts.insert(key, typed),
            None => self.drafts.remove(&key),
        };
        self.sync();
    }

    /// Makes every field show its tab's draft, or that tab's address.
    pub fn sync(&mut self) {
        let mut fields = std::mem::take(&mut self.fields);
        for (key, field) in &mut fields {
            let pane = pane_of(key);
            let shown = self.draft(&pane).unwrap_or_else(|| self.address(&pane));
            if field.edit.text != shown {
                field.edit.replace_text(shown);
                field.edit.set_caret(shown.len());
            }
        }
        self.fields = fields;
    }

    /// What the field offers under itself: the pages this session visited that
    /// match what is typed. Empty while it is not taking keys.
    pub fn suggestions(&self, pane: &Pane) -> Vec<Visit> {
        let Some(field) = self.fields.get(&pane.key()).filter(|f| f.focused && !f.dismissed) else {
            return Vec::new();
        };
        self.draft(pane)
            .map(|typed| matching(&field.visits, typed, 6))
            .unwrap_or_default()
    }

    /// The tab being recorded, and when this app first heard so.
    pub fn recorded(&self, session: &str) -> Option<(i64, i64)> {
        self.recording.get(session).copied()
    }

    /// Every tab being recorded, as the engine numbers them.
    pub fn recorded_tabs(&self) -> Vec<i32> {
        let tabs = self.recording.values().map(|(tab, _)| *tab);
        tabs.filter_map(|tab| i32::try_from(tab).ok()).collect()
    }

    pub fn recording_any(&self) -> bool {
        !self.recording.is_empty()
    }

    pub fn record(&mut self, session: &str, tab: Option<i64>, now: i64) {
        match tab {
            Some(tab) => {
                let since = self.recorded(session).map_or(now, |(_, since)| since);
                self.recording.insert(session.into(), (tab, since));
            }
            None => drop(self.recording.remove(session)),
        }
    }

    /// One `browser_driven`: a verb starting on a tab, or a run ending.
    pub fn drive(&mut self, run: u64, tab: Option<i64>, verb: Option<&str>, now: i64) {
        let mark = |d: &mut Driven| {
            // Worded after the newest verb still running, so one ending under
            // another hands the tooltip back to the one still going.
            let newest = d.runs.values().next_back().cloned();
            d.doing = newest.unwrap_or_else(|| "Agent is using this tab".into());
            d.until = now + if d.runs.is_empty() { DRIVEN_HOLD } else { RUNNING_CAP };
        };
        if let (Some(tab), Some(verb)) = (tab, verb) {
            let d = self.driven.entry(tab).or_default();
            d.runs.insert(run, format!("Agent is {}", doing(verb)));
            return mark(d);
        }
        // Ends this run's marks wherever they are, and nothing another run holds.
        for d in self.driven.values_mut() {
            if d.runs.remove(&run).is_some() {
                mark(d);
            }
        }
        if let Some(tab) = tab {
            let d = self.driven.entry(tab).or_default();
            if d.runs.is_empty() {
                mark(d);
            }
        }
    }

    /// The sentence for a tab the agent is driving.
    pub fn driven(&self, tab: i64) -> Option<&str> {
        self.driven.get(&tab).map(|d| d.doing.as_str())
    }

    /// Whether a verb runs on the tab now. [`Self::driven`] outlasts it.
    pub fn driving(&self, tab: i64) -> bool {
        self.driven.get(&tab).is_some_and(|d| !d.runs.is_empty())
    }

    /// Lets go of the marks whose time is up, and says when the next one's is.
    pub fn undrive(&mut self, now: i64) -> Option<i64> {
        self.driven.retain(|_, d| d.until > now);
        self.driven.values().map(|d| d.until).min()
    }

    /// Notes whose server a port of this machine's was opened as.
    pub fn serves(&mut self, local: u16, session: &str, port: u16, forwarded: bool) {
        let session = session.to_string();
        self.served.insert(
            local,
            Served {
                session,
                port,
                forwarded,
            },
        );
    }

    /// Whether this tab is on a dev server that stopped. `here` is the session
    /// whose tabs these are, where it runs on this machine: the owner of a port
    /// nothing recorded.
    pub fn stopped(&self, tab: &Tab, here: Option<&str>, now: i64) -> Option<Stopped> {
        let failed = self.failed.get(&tab.id);
        let retry = failed.filter(|f| tab.error.is_none() && tab.loading && f.url == tab.url);
        let error = tab.error.as_deref().or(retry.map(|f| f.error.as_str()))?;
        let (_, local) = loopback(&tab.url).filter(|(u, _)| u.scheme() == "http")?;
        let served = self.served.get(&local);
        // A forward accepts the connection and drops it once the far end refuses.
        let forwarded = served.is_some_and(|s| s.forwarded);
        let gone = error.ends_with("ERR_CONNECTION_REFUSED")
            || forwarded
                && ["ERR_EMPTY_RESPONSE", "ERR_CONNECTION_CLOSED", "ERR_CONNECTION_RESET"]
                    .iter()
                    .any(|e| error.ends_with(e));
        gone.then(|| Stopped {
            port: served.map_or(local, |s| s.port),
            session: match served {
                Some(s) => Some(s.session.clone()),
                None => here.map(Into::into),
            },
            since: failed.map_or(now, |f| f.at),
            retrying: retry.is_some(),
        })
    }

    /// The colour `tab`'s page shows, which its tab and URL row wear. None under
    /// a stopped server's page, Chromium's error page reporting its own, nor under a crashed one.
    pub fn colour(&self, tab: &Tab) -> Option<[u8; 3]> {
        if tab.crashed || self.stopped(tab, None, 0).is_some() {
            return None;
        }
        Some(rgb(tab.background.as_deref()?))
    }

    /// What a tab is called: its page's title, else its host.
    pub fn label(&self, tab: &Tab) -> String {
        match self.stopped(tab, None, 0) {
            Some(gone) => format!("localhost:{}", gone.port),
            None if tab.crashed => crate::stopped::CRASHED.into(),
            None if tab.error.is_some() => "Can't reach page".into(),
            None if tab.title.is_empty() => host_of(&tab.url),
            None => tab.title.clone(),
        }
    }

    /// Files sessions under their spaces. Those not named keep what they had.
    /// True where something moved, so the engine is told.
    pub fn file_spaces(&mut self, changes: impl IntoIterator<Item = (String, Option<String>)>) -> bool {
        let before = self.spaces.clone();
        for (session, space) in changes {
            match space {
                Some(space) => self.spaces.insert(session, space),
                None => self.spaces.remove(&session),
            };
        }
        self.spaces != before
    }

    pub fn viewport(&self, session: &str) -> Option<&Viewport> {
        self.viewports.get(session)
    }

    /// `None` is the default: the page fills the pane. Any pick leaves
    /// responsive mode, which is a pick of its own.
    pub fn set_viewport(&mut self, session: &str, viewport: Option<Viewport>) {
        self.responsive.remove(session);
        self.viewports.remove(session);
        if let Some(v) = viewport {
            self.viewports.insert(session.into(), v);
        }
    }

    pub fn set_responsive(&mut self, session: &str) {
        self.set_viewport(session, None);
        self.responsive.insert(session.into());
    }

    /// What is left of a deleted session.
    pub fn forget(&mut self, session: &str) {
        self.parked.retain(|(of, _), _| of != session);
        self.blanks.remove(session);
        for old in self.tabs.remove(session).into_iter().flatten() {
            self.icons.turn(&old, None);
        }
        self.fetched.remove(session);
        self.fields.retain(|key, _| pane_of(key).session != session);
    }
}

fn blank_key(session: &str, id: u32) -> String {
    format!("{session}:blank:{id}")
}

fn pane_of(key: &str) -> Pane {
    let mut parts = key.splitn(3, '/').skip(1);
    Pane {
        session: parts.next().unwrap_or_default().into(),
        tab: parts.next().and_then(|t| t.parse().ok()),
    }
}

/// `rgb(12, 34, 56)`, white where it is something else.
fn rgb(colour: &str) -> [u8; 3] {
    let mut n = colour
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok());
    match (n.next(), n.next(), n.next()) {
        (Some(r), Some(g), Some(b)) => [r, g, b],
        _ => [255; 3],
    }
}

/// The payload of `browser_tabs`, or its reply.
pub fn tabs_from(value: &Value) -> Vec<Tab> {
    let list = value.as_array().into_iter().flatten();
    list.filter_map(|t| Tab::deserialize(t).ok()).collect()
}

/// What the agent is doing, by `dray browser` verb.
fn doing(verb: &str) -> &'static str {
    match verb {
        "open" => "opening a page",
        "back" => "going back",
        "forward" => "going forward",
        "reload" => "reloading the page",
        "close" => "closing the tab",
        "tabs" => "listing tabs",
        "tab_new" => "opening a tab",
        "tab_switch" => "switching tabs",
        "tab_close" => "closing a tab",
        "snapshot" | "get" | "is" => "reading the page",
        "click" => "clicking",
        "dbl_click" => "double-clicking",
        "focus" => "focusing a field",
        "hover" => "hovering",
        "type" => "typing",
        "fill" => "filling a field",
        "press" => "pressing a key",
        "check" => "ticking a box",
        "uncheck" => "unticking a box",
        "select" => "picking an option",
        "scroll" | "scroll_into_view" => "scrolling",
        "wait" => "waiting on the page",
        "screenshot" => "taking a screenshot",
        "eval" => "running a script",
        "console" => "reading the console",
        "errors" => "reading the page's errors",
        "set_viewport" | "set_device" => "resizing the page",
        "zoom" => "zooming",
        "record_start" => "recording",
        "record_stop" => "saving a recording",
        _ => "using this tab",
    }
}

#[cfg(test)]
#[path = "web_tests.rs"]
mod tests;
