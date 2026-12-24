//! The issue data these screens read: a slice of `hooks/useIssues.ts`,
//! `lib/issue.ts` and `lib/trackerPlugins.ts`.
//!
//! A stand-in for `ui-issues`, which is to hold it for all five screens that
//! draw issues. When that lands, this file goes and its callers read the crate.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use ui_base::dray_core::issues::{
    Issue, IssueDetail, IssuePriority, IssueRef, IssueState, IssueTracker, TrackerAccount, parse_identifier,
};
use ui_base::rune::Tx;
use ui_base::store::time::now_millis;
use ui_base::{Action, App, Reply, Value, error_text, json};

/// How long an answer counts as fresh.
const FRESH_MS: i64 = 60_000;
/// How many bodies are held, the oldest going first.
const MAX_DETAILS: usize = 24;

const FINISHING_UPDATE: &str = "Dray is still finishing its update. Try again once no agent is working.";

/// Why a tracker did not answer. The server's `IssueUnavailable`, which only it can build.
#[derive(Clone, Debug, PartialEq)]
pub enum Unavailable {
    NotConnected,
    Unauthorized,
    Offline(String),
    Other(String),
}

impl Unavailable {
    pub fn read(e: &Value) -> Unavailable {
        let detail = || e["detail"].as_str().unwrap_or_default().to_string();
        match e["kind"].as_str() {
            Some("not_connected") => Self::NotConnected,
            Some("unauthorized") => Self::Unauthorized,
            Some("offline") => Self::Offline(detail()),
            Some(_) => Self::Other(detail()),
            None => Self::Other(error_text(e)),
        }
    }

    /// For a write a server may be too old to know.
    fn of_write(e: &Value) -> Unavailable {
        if error_text(e).starts_with("unknown command") {
            return Self::Other(FINISHING_UPDATE.into());
        }
        Self::read(e)
    }
}

/// A tracker that is a plugin, as far as these screens ask.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PluginTracker {
    pub id: IssueTracker,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub account: Option<TrackerAccount>,
    #[serde(default)]
    pub commands: Vec<String>,
}

/// What `get_integrations` answers. The fields an older server leaves out are optional.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trackers {
    linear: Option<TrackerAccount>,
    github: Option<TrackerAccount>,
    gitlab: Option<TrackerAccount>,
    off: Option<Vec<IssueTracker>>,
    on: Option<Vec<IssueTracker>>,
    plugins: Vec<PluginTracker>,
    /// glab's sign-ins were still being read, and are left out.
    gitlab_reading: bool,
}

/// The tracker's id, as preferences are filed under.
pub fn id_of(tracker: IssueTracker) -> &'static str {
    match tracker {
        IssueTracker::Linear => "linear",
        IssueTracker::Github => "github",
        IssueTracker::Gitlab => "gitlab",
        IssueTracker::Plugin(id) => id,
    }
}

/// Whether issues there are only open or closed.
pub fn open_or_closed(tracker: IssueTracker) -> bool {
    matches!(tracker, IssueTracker::Github | IssueTracker::Gitlab)
}

impl Trackers {
    pub fn plugin(&self, tracker: IssueTracker) -> Option<&PluginTracker> {
        self.plugins.iter().find(|p| p.id == tracker)
    }

    pub fn name(&self, tracker: IssueTracker) -> &str {
        match tracker {
            IssueTracker::Linear => "Linear",
            IssueTracker::Github => "GitHub",
            IssueTracker::Gitlab => "GitLab",
            IssueTracker::Plugin(id) => self.plugin(tracker).map_or(id, |p| &p.name),
        }
    }

    fn plugin_can(&self, tracker: IssueTracker, command: &str) -> bool {
        self.plugin(tracker)
            .is_some_and(|p| p.commands.iter().any(|c| c == command))
    }

    pub fn has_priority(&self, tracker: IssueTracker) -> bool {
        tracker == IssueTracker::Linear || self.plugin_can(tracker, "priority")
    }

    pub fn can_create(&self, tracker: IssueTracker) -> bool {
        !matches!(tracker, IssueTracker::Plugin(_)) || self.plugin_can(tracker, "create")
    }

    pub fn can_comment(&self, tracker: IssueTracker) -> bool {
        !matches!(tracker, IssueTracker::Plugin(_)) || self.plugin_can(tracker, "comment")
    }

    /// The trackers on the Issues page that an issue can be filed on.
    pub fn filing(&self) -> Vec<IssueTracker> {
        let lists = |list: &Option<Vec<IssueTracker>>, t| list.as_ref().is_some_and(|l| l.contains(&t));
        // An older server has no `on`, and shows GitHub by itself.
        let github =
            self.on.is_none() && !lists(&self.off, IssueTracker::Github) || lists(&self.on, IssueTracker::Github);
        let built_in = [
            self.linear.as_ref().map(|_| IssueTracker::Linear),
            self.github.as_ref().filter(|_| github).map(|_| IssueTracker::Github),
            self.gitlab
                .as_ref()
                .filter(|_| lists(&self.on, IssueTracker::Gitlab))
                .map(|_| IssueTracker::Gitlab),
        ];
        let plugins = self.plugins.iter().filter(|p| p.account.is_some()).map(|p| p.id);
        built_in
            .into_iter()
            .flatten()
            .chain(plugins)
            .filter(|t| self.can_create(*t))
            .collect()
    }

    /// `issueErrorText`: what went wrong, and what mends it.
    pub fn error_text(&self, error: &Unavailable, tracker: IssueTracker) -> String {
        let name = self.name(tracker);
        if let IssueTracker::Plugin(_) = tracker {
            return match error {
                Unavailable::Unauthorized => {
                    format!("{name} no longer accepts the saved sign-in. Connect it again on the Issues page.")
                }
                Unavailable::NotConnected => format!("{name} isn't connected."),
                Unavailable::Offline(detail) | Unavailable::Other(detail) => detail.clone(),
            };
        }
        let cli = match tracker {
            IssueTracker::Github => Some("gh"),
            IssueTracker::Gitlab => Some("glab"),
            _ => None,
        };
        match (error, cli) {
            (Unavailable::Unauthorized, Some(cli)) => {
                format!("{name} refused that read. Sign in again with `{cli} auth login`.")
            }
            (Unavailable::Unauthorized, None) => {
                format!("{name} no longer accepts the saved key. Connect it again on the Issues page.")
            }
            (Unavailable::Offline(_), _) => format!("Could not reach {name}."),
            (Unavailable::NotConnected, Some(cli)) => format!("Not signed in to {name}. Run `{cli} auth login`."),
            (Unavailable::NotConnected, None) => "No issue tracker connected.".into(),
            (Unavailable::Other(detail), _) => detail.clone(),
        }
    }
}

/// `owner/repo#108` as `#108`, `jira:WEB-1` as `WEB-1`, and Linear's as it is.
pub fn short_identifier(identifier: &str) -> &str {
    if let IssueTracker::Plugin(id) = IssueTracker::of(identifier) {
        return identifier.get(id.len() + 1..).unwrap_or(identifier);
    }
    identifier.rfind('#').map_or(identifier, |at| &identifier[at..])
}

/// Whether two links name one issue, by address or by identifier.
pub fn same_issue(a: &IssueRef, b: &IssueRef) -> bool {
    (!a.url.is_empty() && a.url == b.url) || same_identifier(&a.identifier, &b.identifier)
}

/// A plugin's address and a Linear key read alike in any case. A repository's name doesn't.
fn same_identifier(a: &str, b: &str) -> bool {
    if let IssueTracker::Plugin(_) = IssueTracker::of(a) {
        return a.to_lowercase() == b.to_lowercase();
    }
    let named = |text: &str| parse_identifier(text).unwrap_or_else(|| text.into());
    named(a) == named(b)
}

/// What a write names. The identifier is the *link's*, the key its body is
/// cached under, and the id the *detail's*, the tracker's own: the two spellings
/// part after a team move.
#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub tracker: IssueTracker,
    pub id: String,
    pub identifier: String,
}

impl Name {
    pub fn of(link: &IssueRef, detail: &IssueDetail) -> Name {
        Name {
            tracker: detail.issue.tracker,
            id: detail.issue.id.clone(),
            identifier: link.identifier.clone(),
        }
    }

    pub fn key(&self) -> String {
        issue_key(self.tracker, &self.id)
    }
}

fn issue_key(tracker: IssueTracker, id: &str) -> String {
    format!("{}:{id}", id_of(tracker))
}

fn key_of(issue: &Issue) -> String {
    issue_key(issue.tracker, &issue.id)
}

/// One change to an issue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Patch {
    pub state: Option<IssueState>,
    pub priority: Option<IssuePriority>,
}

impl Patch {
    fn apply(&self, issue: &mut Issue) {
        if let Some(state) = &self.state {
            issue.state = state.clone();
        }
        if let Some(priority) = self.priority {
            issue.priority = priority;
        }
    }

    /// Whether `later` sets everything this does.
    fn replaced_by(&self, later: &Patch) -> bool {
        (self.state.is_none() || later.state.is_some()) && (self.priority.is_none() || later.priority.is_some())
    }
}

/// A change drawn over what the tracker last said, until it settles.
#[derive(Clone, Debug)]
struct Pick {
    serial: u64,
    key: String,
    patch: Patch,
    landed: bool,
    forgets: u64,
}

struct Held {
    identifier: String,
    detail: IssueDetail,
    /// When it was read. `None` is on its way to being read again.
    at: Option<i64>,
}

/// One panel's read of the issues it shows.
#[derive(Default)]
struct Read {
    /// Answers for an earlier one count for the cache alone.
    turn: u64,
    out: usize,
    any: bool,
    failed: Option<Unavailable>,
    /// What has landed, with when and under which generation. The panel draws
    /// it all at once, when the last is in.
    landed: Vec<(String, IssueDetail, u64, i64)>,
}

#[derive(Default)]
pub struct Issues {
    pub trackers: Trackers,
    /// The newest read of the trackers asked, and the newest drawn: of two out
    /// at once, the older landing last changes nothing.
    tracker_reads: (u64, u64),
    held: Vec<Held>,
    /// Moves on with every sign-in and every Refresh. An answer asked for under
    /// an older one is not kept.
    generation: u64,
    forgets: u64,
    picks: Vec<Pick>,
    serial: u64,
    /// One issue's writes go one at a time, in order.
    queues: HashMap<String, VecDeque<(Name, u64)>>,
    reads: HashMap<String, Read>,
    /// What is on screen, which Refresh reads again.
    pub shown: Vec<IssueRef>,
    /// A snapshot of a read still out, which no other may finish.
    stuck: bool,
}

/// The app's clock where it runs, and a snapshot's fixed one.
pub fn clock(app: &App) -> i64 {
    if app.handle().is_some() { now_millis() } else { app.now }
}

fn issues(app: &mut App) -> &mut Issues {
    app.part_mut()
}

/// Names a set of issues, by identifier.
pub fn set_key(links: &[IssueRef]) -> String {
    links
        .iter()
        .map(|l| l.identifier.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

impl Issues {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The body held under `identifier`, with what was picked over it.
    pub fn detail(&self, identifier: &str) -> Option<Cow<'_, IssueDetail>> {
        let detail = &self.held.iter().find(|h| h.identifier == identifier)?.detail;
        let key = key_of(&detail.issue);
        let mut out = Cow::Borrowed(detail);
        for pick in self.picks.iter().filter(|p| p.key == key) {
            pick.patch.apply(&mut out.to_mut().issue);
        }
        Some(out)
    }

    pub fn loading(&self, links: &[IssueRef]) -> bool {
        self.reads.get(&set_key(links)).is_some_and(|r| r.out > 0)
    }

    pub fn unavailable(&self, links: &[IssueRef]) -> Option<&Unavailable> {
        self.reads.get(&set_key(links))?.failed.as_ref()
    }

    /// Any issue's address on `tracker`, of those read lately.
    pub fn url_on(&self, tracker: IssueTracker) -> Option<&str> {
        let held = self.held.iter().map(|h| &h.detail.issue);
        held.filter(|i| i.tracker == tracker && !i.url.is_empty())
            .map(|i| i.url.as_str())
            .next()
    }

    fn at(&self, identifier: &str) -> Option<i64> {
        self.held.iter().find(|h| h.identifier == identifier)?.at
    }

    fn holds(&self, identifier: &str) -> bool {
        self.held.iter().any(|h| h.identifier == identifier)
    }

    fn fresh(&self, identifier: &str, now: i64) -> bool {
        self.at(identifier).is_some_and(|at| now - at < FRESH_MS)
    }

    fn remember(&mut self, identifier: &str, detail: IssueDetail, generation: u64, now: i64) {
        if generation != self.generation {
            return;
        }
        match self.held.iter_mut().find(|h| h.identifier == identifier) {
            Some(held) => (held.detail, held.at) = (detail, Some(now)),
            None => self.held.push(Held {
                identifier: identifier.into(),
                detail,
                at: Some(now),
            }),
        }
        if self.held.len() > MAX_DETAILS {
            self.held.remove(0);
        }
    }

    /// Drops every body: the sign-in behind them changed, or an issue was filed.
    pub fn forget(&mut self) {
        self.forgets += 1;
        self.held.clear();
        self.generation += 1;
    }

    /// Marks every body as due another read, and leaves it on screen.
    fn stale(&mut self) {
        self.held.iter_mut().for_each(|h| h.at = None);
        self.generation += 1;
    }

    /// Starts a panel's read: which issues to ask for, and its turn.
    fn begin(&mut self, links: &[IssueRef], now: i64) -> (u64, Vec<IssueRef>) {
        self.shown = links.to_vec();
        let wanted: Vec<_> = links
            .iter()
            .filter(|l| !self.fresh(&l.identifier, now))
            .cloned()
            .collect();
        let painted = links.iter().any(|l| self.holds(&l.identifier));
        let set = set_key(links);
        // Leaving a set lets go of its failure, and its read answers the cache alone.
        let left: Vec<_> = self.reads.extract_if(|key, _| *key != set).collect();
        left.into_iter().for_each(|(_, read)| self.keep(read.landed));
        let read = self.reads.entry(set).or_default();
        read.turn += 1;
        read.out = wanted.len();
        read.any = false;
        if painted {
            read.failed = None;
        }
        (read.turn, wanted)
    }

    /// Leaves a read out for good, for a snapshot of one.
    pub fn hold(&mut self, links: &[IssueRef]) {
        self.begin(links, 0);
        self.stuck = true;
    }

    fn keep(&mut self, landed: Vec<(String, IssueDetail, u64, i64)>) {
        for (identifier, detail, generation, at) in landed {
            self.remember(&identifier, detail, generation, at);
        }
    }

    fn land(
        &mut self,
        set: &str,
        turn: u64,
        identifier: &str,
        answer: Result<IssueDetail, Unavailable>,
        generation: u64,
        now: i64,
    ) {
        let Some(read) = self.reads.get_mut(set).filter(|r| r.turn == turn) else {
            if let Ok(detail) = answer {
                self.remember(identifier, detail, generation, now);
            }
            return;
        };
        read.out = read.out.saturating_sub(1);
        // One issue that can't be read costs its own body, not the others'.
        match answer {
            Ok(detail) => {
                read.any = true;
                read.landed.push((identifier.into(), detail, generation, now));
            }
            Err(e) => read.failed = Some(e),
        }
        if read.out > 0 {
            return;
        }
        if read.any {
            read.failed = None;
        }
        let landed = std::mem::take(&mut read.landed);
        self.keep(landed);
    }

    /// Ends the picks on `key`: what landed becomes what is held.
    fn settle(&mut self, key: &str) {
        for held in &mut self.held {
            if key_of(&held.detail.issue) != key {
                continue;
            }
            for pick in self.picks.iter().filter(|p| p.key == key && p.landed) {
                pick.patch.apply(&mut held.detail.issue);
            }
        }
        self.picks.retain(|p| p.key != key);
        self.stale();
    }

    /// Queues a change and draws it at once. Answers whether it is first in line.
    fn pick(&mut self, issue: &Name, patch: Patch) -> bool {
        let key = issue.key();
        self.serial += 1;
        self.picks.push(Pick {
            serial: self.serial,
            key: key.clone(),
            patch,
            landed: false,
            forgets: self.forgets,
        });
        let queue = self.queues.entry(key).or_default();
        queue.push_back((issue.clone(), self.serial));
        queue.len() == 1
    }

    /// Folds in one write's answer. Answers what to tell the reader, if it failed.
    fn wrote(
        &mut self,
        issue: &Name,
        serial: u64,
        sent: i64,
        answer: Result<Option<IssueDetail>, Unavailable>,
        now: i64,
    ) -> Option<Unavailable> {
        let key = issue.key();
        let last = self.queues.get(&key).is_none_or(|q| q.len() <= 1);
        let told = match answer {
            Ok(next) => {
                let forgets = self.picks.iter_mut().find(|p| p.serial == serial).map(|pick| {
                    pick.landed = true;
                    pick.forgets
                });
                if last {
                    // A body read since, a comment's say, is newer than this answer's.
                    let newest = match self.at(&issue.identifier) {
                        Some(read) => read <= sent,
                        None => !self.holds(&issue.identifier),
                    };
                    self.settle(&key);
                    if let Some(next) = next.filter(|_| newest && forgets == Some(self.forgets)) {
                        self.remember(&issue.identifier, next, self.generation, now);
                    }
                }
                None
            }
            Err(e) => {
                let at = self.picks.iter().position(|p| p.serial == serial);
                let pick = at.map(|at| self.picks.remove(at));
                let replaced = pick.zip(at).is_some_and(|(pick, at)| {
                    self.picks[at..]
                        .iter()
                        .any(|later| later.key == key && pick.patch.replaced_by(&later.patch))
                });
                // It may have landed and only failed to read back, so read again.
                if last {
                    self.settle(&key);
                }
                (!replaced).then_some(e)
            }
        };
        if let Some(queue) = self.queues.get_mut(&key) {
            queue.pop_front();
            if queue.is_empty() {
                self.queues.remove(&key);
            }
        }
        told
    }
}

fn detail_from(reply: Reply) -> Result<IssueDetail, Unavailable> {
    reply
        .map_err(|e| Unavailable::read(&e))
        .and_then(|v| serde_json::from_value(v).map_err(|e| Unavailable::Other(e.to_string())))
}

/// What a write that landed answers with. An answer this can't read is no
/// failure: told it failed, the reader sends it again and makes a second one.
fn written<T: DeserializeOwned>(cmd: &str, v: Value) -> Option<T> {
    serde_json::from_value(v)
        .inspect_err(|e| log::warn!("{cmd} landed, and its answer can't be read: {e}"))
        .ok()
}

/// `get_issue`'s arguments. The id goes along only where it is the tracker's
/// own: a blind link writes the identifier into both.
fn asked(identifier: &str, id: &str) -> Value {
    let id = Some(id).filter(|id| !id.is_empty() && *id != identifier);
    json!({ "identifier": identifier, "id": id })
}

/// Reads what is not fresh of the issues a panel has just put up.
pub fn read(app: &mut App, links: &[IssueRef]) {
    if links.is_empty() || issues(app).stuck {
        return;
    }
    let now = clock(app);
    let (turn, wanted) = issues(app).begin(links, now);
    let generation = issues(app).generation;
    let set = set_key(links);
    for link in wanted {
        let set = set.clone();
        app.call("get_issue", asked(&link.identifier, &link.id), move |app, reply, _| {
            let now = clock(app);
            let answer = detail_from(reply);
            issues(app).land(&set, turn, &link.identifier, answer, generation, now);
        });
    }
}

/// Refresh: what is on screen again, and the uploads that failed with it.
pub fn refresh(app: &mut App) {
    let data = issues(app);
    let shown = std::mem::take(&mut data.shown);
    data.held
        .retain(|h| !shown.iter().any(|l| l.identifier == h.identifier));
    data.shown = shown;
    data.generation += 1;
}

/// Moves an issue: drawn at once, sent in turn, put back if the tracker refuses.
pub fn update(app: &mut App, issue: &Name, patch: Patch) {
    if issues(app).pick(issue, patch) {
        send_next(app, issue.key());
    }
}

fn send_next(app: &mut App, key: String) {
    let data = issues(app);
    let Some((issue, serial)) = data.queues.get(&key).and_then(|q| q.front()).cloned() else {
        return;
    };
    let patch = data.picks.iter().find(|p| p.serial == serial).map(|p| p.patch.clone());
    let patch = patch.unwrap_or_default();
    let args = json!({
        "identifier": issue.identifier,
        "id": issue.id,
        "stateId": patch.state.map(|s| s.id),
        "priority": patch.priority,
    });
    let sent = clock(app);
    app.call("update_issue", args, move |app, reply, tx| {
        let now = clock(app);
        let answer = reply
            .map(|v| written("update_issue", v))
            .map_err(|e| Unavailable::read(&e));
        let failed = issues(app).wrote(&issue, serial, sent, answer, now);
        if let Some(e) = failed {
            let why = issues(app).trackers.error_text(&e, issue.tracker);
            app.act(
                Action::Notice(format!("Could not update {}. {why}", issue.identifier)),
                tx,
            );
        }
        send_next(app, key);
    });
}

type Done<T> = Box<dyn FnOnce(&mut App, Result<T, Unavailable>, &mut Tx) + Send>;

/// Posts a comment, then reads the issue back so it is on screen before the
/// box empties.
pub fn comment(app: &mut App, issue: Name, body: &str, done: Done<()>) {
    let args = json!({ "identifier": issue.identifier, "id": issue.id, "body": body });
    app.call("comment_issue", args, move |app, reply, tx| {
        if let Err(e) = reply {
            return done(app, Err(Unavailable::of_write(&e)), tx);
        }
        let stale = move |data: &mut Issues, issue: &Name| {
            let key = issue.key();
            let named = |h: &&mut Held| h.identifier == issue.identifier || key_of(&h.detail.issue) == key;
            data.held.iter_mut().filter(named).for_each(|h| h.at = None);
        };
        let data = issues(app);
        stale(data, &issue);
        let generation = data.generation;
        app.call(
            "get_issue",
            asked(&issue.identifier, &issue.id),
            move |app, reply, tx| {
                let now = clock(app);
                let data = issues(app);
                match detail_from(reply) {
                    Ok(detail) => data.remember(&issue.identifier, detail, generation, now),
                    // Again: a read from before the comment may have landed since.
                    Err(_) => stale(data, &issue),
                }
                data.generation += 1;
                done(app, Ok(()), tx);
            },
        );
    });
}

/// Files an issue. Every list may hold it now, so all that was read is dropped.
/// `None` is one filed whose answer can't be read.
pub fn create(app: &mut App, tracker: IssueTracker, issue: Value, done: Done<Option<Issue>>) {
    app.call(
        "create_issue",
        json!({ "tracker": tracker, "issue": issue }),
        move |app, reply, tx| {
            let made = reply.map_err(|e| Unavailable::of_write(&e)).map(|v| {
                issues(app).forget();
                written("create_issue", v)
            });
            done(app, made, tx);
        },
    );
}

/// glab's sign-ins take up to ten seconds to read where a host is out of reach.
const GITLAB_AGAIN: Duration = Duration::from_secs(5);

/// The trackers may have moved behind the app: everything read under the old
/// ones is let go of.
pub fn trackers_moved(app: &mut App) {
    issues(app).forget();
    read_trackers(app);
}

/// Reads which trackers are connected, and what each can do.
pub fn read_trackers(app: &mut App) {
    let reads = &mut issues(app).tracker_reads;
    reads.0 += 1;
    let mine = reads.0;
    app.call("get_integrations", json!({}), move |app, reply, _| {
        if mine < issues(app).tracker_reads.1 {
            return;
        }
        let read = reply
            .map_err(|e| error_text(&e))
            .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()));
        match read {
            Ok(trackers) => draw_trackers(app, mine, trackers),
            Err(e) => log::warn!("get_integrations: {e}"),
        }
    });
}

fn draw_trackers(app: &mut App, read: u64, trackers: Trackers) {
    let again = trackers.gitlab_reading;
    let data = issues(app);
    data.tracker_reads.1 = read;
    data.trackers = trackers;
    let Some(handle) = app.handle().filter(|_| again) else {
        return;
    };
    std::thread::spawn(move || {
        std::thread::sleep(GITLAB_AGAIN);
        handle.update(move |app, _| {
            // Another read has been drawn since, and asks again for itself.
            if issues(app).tracker_reads.1 == read {
                read_trackers(app);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use ui_base::Part;

    use super::*;

    const NOW: i64 = 1_000_000;

    fn detail(id: &str, state: &str) -> IssueDetail {
        serde_json::from_value(json!({
            "tracker": "linear", "id": id, "identifier": "DRA-1", "title": "Fix it", "url": "https://linear.app/i/1",
            "state": { "id": state, "name": state, "kind": "started", "color": "#f2c94c" },
            "priority": "high", "assignee": null, "labels": [], "team": null, "project": null,
            "updatedAt": "2026-01-01T09:00:00Z", "description": null, "comments": [], "states": [],
        }))
        .unwrap()
    }

    fn name() -> Name {
        Name {
            tracker: IssueTracker::Linear,
            id: "u1".into(),
            identifier: "DRA-1".into(),
        }
    }

    fn link() -> IssueRef {
        serde_json::from_value(
            json!({ "tracker": "linear", "id": "u1", "identifier": "DRA-1", "title": "Fix it", "url": "" }),
        )
        .unwrap()
    }

    fn to(state: &str) -> Patch {
        Patch {
            state: Some(detail("u1", state).issue.state),
            priority: None,
        }
    }

    fn offline() -> Unavailable {
        Unavailable::Offline("no route".into())
    }

    fn state(data: &Issues) -> String {
        data.detail("DRA-1").unwrap().issue.state.id.clone()
    }

    fn held(state: &str) -> Issues {
        let mut data = Issues::default();
        data.remember("DRA-1", detail("u1", state), 0, NOW);
        data
    }

    #[test]
    fn a_pick_shows_at_once_and_goes_back_when_it_fails() {
        let mut data = held("todo");
        assert!(data.pick(&name(), to("doing")));
        assert_eq!(state(&data), "doing");
        let told = data.wrote(&name(), 1, NOW, Err(offline()), NOW);
        assert_eq!((state(&data), told), ("todo".into(), Some(offline())));
        assert!(data.queues.is_empty());
    }

    #[test]
    fn a_write_whose_answer_nobody_can_read_still_landed() {
        let mut data = held("todo");
        data.pick(&name(), to("doing"));
        assert_eq!(data.wrote(&name(), 1, NOW, Ok(None), NOW), None);
        assert_eq!(state(&data), "doing");
        assert!(!data.fresh("DRA-1", NOW), "read again");
    }

    #[test]
    fn case_parts_two_repositories_and_not_two_keys() {
        let same = |a, b| same_identifier(a, b);
        assert!(same("dra-1", "DRA-1"));
        assert!(same("jira:web-1", "jira:WEB-1"));
        assert!(!same("acme/web#1", "Acme/Web#1"));
        assert!(same("Git.Corp/a/b#5", "git.corp/a/b#5"));
    }

    #[test]
    fn a_tracker_moving_lets_go_of_what_was_read_and_tells_the_next_part() {
        let mut app = App::with_parts(&[&crate::IssuePanel]);
        app.answers(&[("get_integrations", json!({ "github": { "name": "mona" } }))]);
        issues(&mut app).remember("DRA-1", detail("u1", "todo"), 0, NOW);
        let moved = Action::TrackersMoved { off: None };
        assert!(!crate::IssuePanel.act(&moved, &mut app, &mut Tx::default()));
        assert!(!issues(&mut app).holds("DRA-1"));
    }

    #[test]
    fn a_failure_a_later_pick_replaced_says_nothing() {
        let mut data = held("todo");
        assert!(data.pick(&name(), to("doing")));
        assert!(!data.pick(&name(), to("done")));
        assert_eq!(data.wrote(&name(), 1, NOW, Err(offline()), NOW), None);
        assert_eq!(state(&data), "done");
        assert_eq!(data.wrote(&name(), 2, NOW, Ok(Some(detail("u1", "done"))), NOW), None);
        assert_eq!(state(&data), "done");
        assert!(data.picks.is_empty());
    }

    #[test]
    fn a_landed_write_holds_until_the_queue_empties() {
        let mut data = held("todo");
        data.pick(&name(), to("doing"));
        let priority = Patch {
            state: None,
            priority: Some(IssuePriority::Low),
        };
        data.pick(&name(), priority);
        data.wrote(&name(), 1, NOW, Ok(Some(detail("u1", "doing"))), NOW);
        assert_eq!(state(&data), "doing");
        // The second is refused, and the first stays put.
        assert!(
            data.wrote(&name(), 2, NOW, Err(Unavailable::Unauthorized), NOW)
                .is_some()
        );
        assert_eq!(state(&data), "doing");
        assert_eq!(data.detail("DRA-1").unwrap().issue.priority, IssuePriority::High);
    }

    #[test]
    fn a_body_read_since_a_write_outlives_its_answer() {
        let mut data = held("todo");
        data.pick(&name(), to("doing"));
        let mut newer = detail("u1", "todo");
        newer.description = Some("Read later".into());
        data.remember("DRA-1", newer, 0, NOW + 5);
        data.wrote(&name(), 1, NOW, Ok(Some(detail("u1", "doing"))), NOW + 9);
        let shown = data.detail("DRA-1").unwrap();
        assert_eq!(shown.description.as_deref(), Some("Read later"));
        assert_eq!(shown.issue.state.id, "doing");
    }

    #[test]
    fn an_answer_from_before_a_refresh_is_not_kept() {
        let mut data = Issues {
            generation: 1,
            ..Issues::default()
        };
        data.remember("DRA-1", detail("u1", "todo"), 0, NOW);
        assert!(data.detail("DRA-1").is_none());
    }

    #[test]
    fn only_what_is_stale_is_asked_for() {
        let mut data = held("todo");
        assert!(data.begin(&[link()], NOW + 1).1.is_empty());
        let (turn, wanted) = data.begin(&[link()], NOW + FRESH_MS);
        assert_eq!(wanted.len(), 1);
        assert!(data.loading(&[link()]));
        // An answer to the read before this one doesn't end it.
        data.land("DRA-1", turn - 1, "DRA-1", Err(offline()), 0, NOW);
        assert!(data.loading(&[link()]));
        data.land("DRA-1", turn, "DRA-1", Err(offline()), 0, NOW);
        assert!(!data.loading(&[link()]));
        assert_eq!(data.unavailable(&[link()]), Some(&offline()));
    }

    fn two() -> [IssueRef; 2] {
        let mut other = link();
        (other.id, other.identifier) = ("u2".into(), "DRA-2".into());
        [link(), other]
    }

    #[test]
    fn issues_read_together_show_together() {
        let mut data = Issues::default();
        let links = two();
        let (turn, _) = data.begin(&links, NOW);
        data.land("DRA-1,DRA-2", turn, "DRA-1", Ok(detail("u1", "todo")), 0, NOW);
        assert!(data.detail("DRA-1").is_none());
        data.land("DRA-1,DRA-2", turn, "DRA-2", Err(offline()), 0, NOW);
        assert!(data.detail("DRA-1").is_some());
        assert_eq!(
            data.unavailable(&links),
            None,
            "one unread issue is not the panel's failure"
        );
    }

    #[test]
    fn a_failure_goes_with_the_issues_it_was_for() {
        let mut data = Issues::default();
        let [one, other] = two();
        let (turn, _) = data.begin(&[one.clone()], NOW);
        data.land("DRA-1", turn, "DRA-1", Err(offline()), 0, NOW);
        // What landed for a set since left is kept, though nothing waits on it.
        let (turn, _) = data.begin(&[other], NOW);
        data.begin(&[one.clone()], NOW);
        assert_eq!(data.unavailable(&[one]), None);
        data.land("DRA-2", turn, "DRA-2", Ok(detail("u2", "todo")), 0, NOW);
        assert!(data.detail("DRA-2").is_some());
    }

    #[test]
    fn a_number_is_said_without_its_repository() {
        assert_eq!(short_identifier("monorepo-labs/dray#108"), "#108");
        assert_eq!(short_identifier("git.corp/a/b/c#5"), "#5");
        assert_eq!(short_identifier("jira:WEB-12"), "WEB-12");
        assert_eq!(short_identifier("DRA-53"), "DRA-53");
    }

    #[test]
    fn a_server_too_old_for_a_write_says_so() {
        let e = Unavailable::of_write(&json!("unknown command `comment_issue`"));
        assert_eq!(e, Unavailable::Other(FINISHING_UPDATE.into()));
    }
}
