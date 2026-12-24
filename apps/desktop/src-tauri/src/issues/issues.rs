//! The issue a session is working on, whoever tracks it.
//!
//! Several trackers, and none is a word a reader sees: everything on screen
//! is an *issue*, and everything below this file's vocabulary lives in
//! `linear.rs`, `github.rs`, `gitlab.rs` and `plugin.rs`. That was the promise this file's header made
//! while there was one — a second tracker is a module and a variant, not a
//! rename of every surface — and it is why [`IssueRef`] has always carried its
//! own [`IssueTracker`].
//!
//! **Which tracker an identifier belongs to is read off its shape**, by
//! [`IssueTracker::of`]: `owner/repo#123` is GitHub's own cross-repo spelling
//! and a `#` cannot appear in a Linear one, so no caller has to be told. A bare
//! `#123` is deliberately refused — a number alone means nothing without a
//! repository beside it, and a prompt is full of them. GitLab's reference,
//! `group/subgroup/project#123`, is told from GitHub's by its depth: see
//! [`gitlab`]. A plugin's is `<plugin id>:<key>`, a `:` neither holds: see
//! [`plugin`].
//!
//! Two halves, and they answer different questions. The **connection** is the
//! account: Linear's is a personal API key in `credentials.json`, GitHub's is
//! `gh`'s own token and nothing of ours. Both are workspace-wide — no project
//! is bound to a team — though the GitHub half reads one *repository* at a
//! time, since a number is only addressable within one. The **link** is per
//! session, recorded on its index entry, and it is what draws the panel's tab
//! and what a tag resolves to.

#[path = "card.rs"]
pub mod card;
#[path = "cli.rs"]
pub mod cli;
#[path = "github.rs"]
pub mod github;
#[path = "gitlab.rs"]
pub mod gitlab;
#[path = "linear.rs"]
pub mod linear;
#[path = "markup.rs"]
mod markup;
#[path = "plugin.rs"]
pub mod plugin;

use std::{collections::HashMap, path::PathBuf};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use ts_rs::TS;

use crate::{
    orchestration::{IssuesChangedEvent, ISSUES_CHANGED},
    settings,
    sink::Sink,
    store,
};

/// Who tracks the issue. On the wire and on disk, which is what kept a session
/// linked to a Linear issue readable when the second variant landed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, TS)]
#[ts(export, export_to = "events.ts", type = "\"linear\" | \"github\" | \"gitlab\" | (string & {})")]
pub enum IssueTracker {
    /// The default, and it has to stay so: an [`IssueQuery`] written before the
    /// field existed carries no tracker, and every one of those meant Linear.
    #[default]
    Linear,
    Github,
    /// Read, filed and commented on through `glab` (#2007); no status is
    /// written there.
    Gitlab,
    /// One the reader plugged in, by its plugin's id, which is also how it is
    /// spelled on the wire.
    Plugin(&'static str),
}

impl Serialize for IssueTracker {
    fn serialize<S: serde::Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for IssueTracker {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let said = String::deserialize(from)?;
        Ok(match said.as_str() {
            "linear" => Self::Linear,
            "github" => Self::Github,
            "gitlab" => Self::Gitlab,
            id if crate::byo_boat::plugin::valid_id(id) => Self::Plugin(crate::byo_boat::plugin::intern(id)),
            _ => return Err(serde::de::Error::custom(format!("{said:?} is not an issue tracker"))),
        })
    }
}

impl IssueTracker {
    fn name(&self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Github => "github",
            Self::Gitlab => "gitlab",
            Self::Plugin(id) => id,
        }
    }

    fn spelled(&self) -> String {
        self.name().to_string()
    }

    /// Which tracker an identifier belongs to, read off its shape alone.
    ///
    /// `owner/repo#123` is GitHub's own cross-repo spelling and a Linear
    /// identifier is a team key and a number, so the `#` tells them apart with
    /// nothing to look up and nothing for a caller to pass. Stated twice — the
    /// frontend's `trackerOf` decides what a *tag* opens, this decides what is
    /// *read* — and pinned on both sides, since neither can call the other.
    ///
    /// Anything that is neither reads as Linear: `parse_identifier` has already
    /// refused what is not an identifier at all, and a spelling this build does
    /// not know is better tried against the tracker it might belong to than
    /// refused outright.
    pub fn of(identifier: &str) -> Self {
        if let Some((id, _)) = plugin::split_address(identifier) {
            return Self::Plugin(crate::byo_boat::plugin::intern(id));
        }
        match identifier.rsplit_once('#') {
            Some((repo, _)) if gitlab::is_gitlab_repo(repo) => Self::Gitlab,
            Some(_) => Self::Github,
            None => Self::Linear,
        }
    }
}

/// What a session records about an issue it is working on.
///
/// Deliberately a *copy*, not a pointer: the title and the URL are what the
/// sidebar and the prompt block need, and re-reading the tracker to draw a row
/// would put a network call behind a session opening. It goes stale — a
/// retitled issue keeps the old words here until the panel reads it back — and
/// that is the right way round, since the alternative is a row that cannot be
/// drawn while the workspace is unreachable.
///
/// **A GitLab ref is written with `"tracker":"github"`**, and read back by its
/// identifier's shape. It lands in `index.json` and every log's prompts, and a
/// build from before GitLab fails a variant it cannot spell — the session, or
/// the whole index, with it. Written as GitHub, an older build draws the tag
/// and fails only on opening it. A plugin's is written as Linear, whose shape
/// it is closest to, for the same reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase", from = "StoredIssueRef")]
pub struct IssueRef {
    #[serde(serialize_with = "tracker_older_builds_read")]
    pub tracker: IssueTracker,
    /// The tracker's own stable id, which survives a move between teams where
    /// `identifier` does not.
    pub id: String,
    /// What a person calls it: `DRA-53`.
    pub identifier: String,
    pub title: String,
    pub url: String,
}

fn tracker_older_builds_read<S: serde::Serializer>(tracker: &IssueTracker, out: S) -> Result<S::Ok, S::Error> {
    match tracker {
        IssueTracker::Gitlab => IssueTracker::Github.serialize(out),
        IssueTracker::Plugin(_) => IssueTracker::Linear.serialize(out),
        other => other.serialize(out),
    }
}

/// [`IssueRef`] as written, its tracker put right on the way in.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredIssueRef {
    tracker: IssueTracker,
    id: String,
    identifier: String,
    title: String,
    url: String,
}

impl From<StoredIssueRef> for IssueRef {
    fn from(r: StoredIssueRef) -> Self {
        let tracker = match (r.tracker, IssueTracker::of(&r.identifier)) {
            (IssueTracker::Github, IssueTracker::Gitlab) => IssueTracker::Gitlab,
            (IssueTracker::Linear, plugin @ IssueTracker::Plugin(_)) => plugin,
            (other, _) => other,
        };
        IssueRef { tracker, id: r.id, identifier: r.identifier, title: r.title, url: r.url }
    }
}

/// Where an issue has got to, folded from the tracker's own vocabulary.
///
/// Linear reports a workflow state's `type`, which is this set exactly — the
/// state's *name* is per-team prose ("In Review", "Shipping") and belongs on
/// screen, not in a match arm.
///
/// Declaration order is the sort order: the workflow's, so a status menu reads
/// the way work moves. Linear orders states by type first and by `position`
/// only *within* one, so position alone puts "Done" above "Todo".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum IssueStateKind {
    Triage,
    Backlog,
    Unstarted,
    Started,
    Completed,
    Canceled,
    /// A state type we don't model. Drawn from `name` like any other, so a
    /// vocabulary Linear adds later costs a glyph rather than the whole read.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssueState {
    /// The tracker's own id. What a status write names — a state is addressed
    /// by id and never by name, since two teams can both call one "In Review".
    pub id: String,
    pub name: String,
    pub kind: IssueStateKind,
    /// The tracker's own colour, so a status reads the same here as it does in
    /// the app the reader also has open.
    pub color: String,
}

/// Linear's five levels, by name rather than by its `0..4` integer — where `0`
/// is *no* priority and therefore sorts nothing like a number.
///
/// Declaration order is the sort order, urgent first and unprioritized last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum IssuePriority {
    Urgent,
    High,
    Medium,
    Low,
    None,
}

impl IssuePriority {
    /// Wire integer to level. Anything outside the documented range reads as
    /// `None`, which sorts last rather than first.
    pub fn from_wire(value: i64) -> Self {
        match value {
            1 => Self::Urgent,
            2 => Self::High,
            3 => Self::Medium,
            4 => Self::Low,
            _ => Self::None,
        }
    }

    /// Level back to wire integer. The inverse of [`from_wire`], and the only
    /// place a priority write spells a number.
    ///
    /// [`from_wire`]: Self::from_wire
    pub fn to_wire(self) -> i64 {
        match self {
            Self::Urgent => 1,
            Self::High => 2,
            Self::Medium => 3,
            Self::Low => 4,
            Self::None => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssuePerson {
    pub name: String,
    /// `None` for an account with no picture, which the panel draws as an
    /// initial rather than as a gap — same bargain the PR panel makes.
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssueLabel {
    pub name: String,
    pub color: String,
}

/// One row in a list, and everything a row draws.
///
/// Distinct from [`IssueDetail`] rather than one type with empty fields: a list
/// read does not ask for descriptions or comments, and a struct that carries
/// them anyway hands the panel an issue whose body is silently missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub tracker: IssueTracker,
    pub id: String,
    pub identifier: String,
    pub title: String,
    pub url: String,
    pub state: IssueState,
    pub priority: IssuePriority,
    pub assignee: Option<IssuePerson>,
    /// Who filed it. A different question from who is *doing* it, and the one
    /// that more often has an answer: an issue is always opened by somebody and
    /// is frequently assigned to nobody — which on GitHub is the ordinary case
    /// rather than a gap.
    #[serde(default)]
    pub author: Option<IssuePerson>,
    pub labels: Vec<IssueLabel>,
    /// Team key (`DRA`) — what the identifier is built from, so a row filtered
    /// across teams still says which one it belongs to.
    pub team: Option<String>,
    pub project: Option<String>,
    pub updated_at: String,
    /// When it was filed. Beside `updated_at` rather than replacing it: the
    /// list row says when the work appeared, the opened issue's own header says
    /// when it last moved, and those are two questions.
    #[serde(default)]
    pub created_at: String,
    /// Pull requests linked to it, by number.
    ///
    /// The one fact both trackers hold about work already under way, told two
    /// ways: GitHub's own `closedByPullRequestsReferences` and the GitHub
    /// attachments Linear's integration writes onto an issue. Numbers alone,
    /// since that is what the chip says — a row that has to be opened to learn
    /// whether anybody has started is the row asking to be clicked through.
    #[serde(default)]
    pub pull_requests: Vec<u32>,
    /// GitHub's issue type (Bug, Feature, Task…). A name and a colour, so it
    /// reuses [`IssueLabel`]. Always `None` on Linear, which has no such field.
    #[serde(default)]
    pub issue_type: Option<IssueLabel>,
}

impl Issue {
    /// The subset a session records. Built here rather than in the frontend so
    /// there is one answer to "what does a link hold".
    pub fn to_ref(&self) -> IssueRef {
        IssueRef {
            tracker: self.tracker,
            id: self.id.clone(),
            identifier: self.identifier.clone(),
            title: self.title.clone(),
            url: self.url.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssueComment {
    pub author: IssuePerson,
    pub body: String,
    pub created_at: String,
    pub url: Option<String>,
}

/// One issue, opened. The panel's read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssueDetail {
    #[serde(flatten)]
    #[ts(flatten)]
    pub issue: Issue,
    /// Markdown, as the tracker holds it. `None` for an issue nobody wrote one
    /// for, which the panel says plainly rather than drawing an empty box.
    pub description: Option<String>,
    pub comments: Vec<IssueComment>,
    /// Every status this issue's own team offers, in workflow order — what the
    /// header's status menu draws.
    ///
    /// On the detail rather than read by a command of its own, because it rides
    /// the read the panel already makes: a menu that has to fetch before it can
    /// open is a menu that opens empty. Per *team*, so an issue moved between
    /// teams offers the states of wherever it now lives.
    pub states: Vec<IssueState>,
}

/// Whose issues to list.
///
/// The tracker's own two answers to "my issues", and a third for looking past
/// them. Deliberately not a pair of booleans: assigned *and* created is a
/// question nobody asks, and two flags can express it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum IssueScope {
    #[default]
    Assigned,
    Created,
    All,
    /// Assigned, filed, mentioned or commented on: GitHub's `involves:@me`, the
    /// question the pull requests page asks. GitHub alone; Linear reads it as
    /// [`Assigned`](Self::Assigned).
    Involved,
}

/// What the issues page can narrow to, and what the picker asks with.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase", default)]
pub struct IssueQuery {
    /// Which tracker is being asked. `#[serde(default)]` on the struct makes an
    /// absent one Linear, which is what every caller meant before there were
    /// two.
    pub tracker: IssueTracker,
    /// Free text. Linear matches it against title, description and a whole
    /// identifier, and GitHub reads it as its own search syntax; an empty query
    /// is the resting state and lists rather than searches.
    pub text: Option<String>,
    pub scope: IssueScope,
    /// Linear team id — and under GitHub the **repository slug**, since a
    /// repository is what an issue there belongs to and what the page reads one
    /// at a time. One field rather than two, because it is one question: which
    /// bucket of the tracker to read.
    pub team_id: Option<String>,
    pub project_id: Option<String>,
    /// One label's name, or `None` for no label filter. The name rather than an
    /// id, since that is what `gh issue list --label` takes and what a label is
    /// addressed by on GitHub.
    pub label: Option<String>,
    /// One issue type's name, or `None` for any. GitHub alone.
    pub issue_type: Option<String>,
    /// Which half of the workspace to read: the unfinished issues, or the done
    /// and cancelled ones.
    ///
    /// Two reads rather than one flag that widens a single read, because the
    /// settled half is most of a workspace and is nearly always dead weight —
    /// so the page draws its groups collapsed and asks for them only when one
    /// is opened. Splitting it here rather than filtering client-side is what
    /// makes that possible: a read that never happens costs nothing, and the
    /// two answers cache under separate keys.
    pub settled: bool,
}

/// One page of a list, and where the next one starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssuePage {
    pub issues: Vec<Issue>,
    /// The tracker's own cursor, handed back as it came with the same query.
    /// `None` at the end.
    pub next: Option<String>,
    /// Why part of the list isn't here, a sentence each: one GitLab of several
    /// that could not be reached.
    pub missing: Vec<String>,
}

/// What a new issue is made of. Only the title is always needed, and each
/// tracker refuses what it has no field for rather than dropping it.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase", default)]
pub struct NewIssue {
    pub title: String,
    pub body: Option<String>,
    /// Which bucket it goes in, as [`IssueQuery::team_id`] names one: a Linear
    /// team, a GitHub repository, a GitLab project.
    pub team: Option<String>,
    /// A Linear or a plugin's project, by id, key or name. Under Linear it
    /// brings its own team, and under GitHub and GitLab it reads as `team`.
    pub project: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub priority: Option<String>,
    pub labels: Vec<String>,
}

fn given(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

impl NewIssue {
    fn body(&self) -> Option<&str> {
        self.body.as_deref().filter(|b| !b.trim().is_empty())
    }

    fn team(&self) -> Option<&str> {
        given(&self.team)
    }

    fn project(&self) -> Option<&str> {
        given(&self.project)
    }

    fn kind(&self) -> Option<&str> {
        given(&self.kind)
    }

    /// The priority asked for. None at all where it is "none", which is what
    /// an issue filed without one already has.
    fn level(&self) -> Result<Option<IssuePriority>, IssueUnavailable> {
        let Some(said) = given(&self.priority) else { return Ok(None) };
        priority_named(said).map(|p| Some(p).filter(|p| *p != IssuePriority::None)).map_err(IssueUnavailable::Other)
    }
}

/// A priority by its name.
fn priority_named(said: &str) -> Result<IssuePriority, String> {
    let said = said.trim().to_ascii_lowercase();
    serde_json::from_value(said.as_str().into()).map_err(|_| format!("{said:?} isn't urgent, high, medium, low or none"))
}

/// What a write that went through and couldn't be read back says: asking
/// again would make a second one.
fn made_unread(who: &str) -> IssueUnavailable {
    IssueUnavailable::Other(format!("The issue was sent, but {who} answered nothing Dray can read back. Look in {who} before trying again."))
}

/// Newest filed first. RFC 3339 in one zone sorts as text; in several it does
/// not.
fn newest_first(rows: &mut [Issue]) {
    rows.sort_by_key(|i| std::cmp::Reverse(chrono::DateTime::parse_from_rfc3339(&i.created_at).map(|t| t.timestamp_millis()).unwrap_or(i64::MIN)));
}

/// The filter row's options, read once per connection rather than per keystroke.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssueFilters {
    pub teams: Vec<IssueGroup>,
    pub projects: Vec<IssueGroup>,
    /// The labels the filter row offers, with the colours they are drawn in.
    ///
    /// **Per repository, not per workspace**, which is why `list_issue_filters`
    /// takes the repository it is being asked about: a label is one repo's own
    /// vocabulary, and a list gathered across several would offer rows that
    /// match nothing in the one on screen. Empty for Linear, where the section
    /// is simply not drawn.
    #[serde(default)]
    pub labels: Vec<IssueLabel>,
    /// The issue types the repository's org defines, read beside the labels
    /// and for the same reason. Empty for Linear, a personal repository, or an
    /// org with none, and the menu is not drawn then.
    #[serde(default)]
    pub issue_types: Vec<IssueLabel>,
    /// Every team's workflow states, keyed by team **key** (`DRA`) — what a
    /// row carries, where `teams` above is keyed by UUID.
    ///
    /// Here rather than on each issue because a workflow belongs to a team: one
    /// answer serves every row that team owns, so the issues page's status menus
    /// cost one read per connection instead of a copy per row.
    pub team_states: HashMap<String, Vec<IssueState>>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssueGroup {
    pub id: String,
    pub name: String,
}

/// The connected account, as the settings row draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct TrackerAccount {
    pub tracker: IssueTracker,
    pub user_id: String,
    pub user_name: String,
    pub org_name: String,
}

/// An answer about an account, kept until that account may have changed. A read
/// started before then isn't kept: it lands after the forget, and would put
/// the last account's answer back for as long as one is held.
struct Kept<T>(std::sync::Mutex<(u64, Option<T>)>);

impl<T: Clone> Kept<T> {
    const fn new() -> Self {
        Kept(std::sync::Mutex::new((0, None)))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (u64, Option<T>)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The answer held, and what [`keep`](Self::keep) wants back from a read
    /// started now.
    fn get(&self) -> (u64, Option<T>) {
        self.lock().clone()
    }

    fn keep(&self, read: u64, answer: T) {
        let mut held = self.lock();
        if held.0 == read {
            held.1 = Some(answer);
        }
    }

    fn forget(&self) {
        let mut held = self.lock();
        *held = (held.0 + 1, None);
    }
}

/// Why there is nothing to show.
///
/// Typed for [`PrUnavailable`](crate::github::PrUnavailable)'s reason: the
/// frontend acts differently on each. `NotConnected` is the resting state of an
/// app nobody has connected — an empty state pointing at settings, never an
/// error — where `Unauthorized` means a key that has been revoked or rotated
/// and is the one the reader has to do something about.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
pub enum IssueUnavailable {
    NotConnected,
    Unauthorized,
    /// The workspace could not be reached — offline, or the API is down. From
    /// a write that makes something, only that it was sent and nothing came
    /// back, so it may be there: one never sent is [`unsent`](Self::unsent).
    Offline(String),
    Other(String),
}

impl IssueUnavailable {
    pub fn other(e: impl std::fmt::Display) -> Self {
        Self::Other(e.to_string())
    }

    /// A failure from before a write went out, which no reader need look into.
    fn unsent(self, who: &str) -> Self {
        match self {
            Self::Offline(_) => Self::Other(format!("Could not reach {who}.")),
            other => other,
        }
    }
}

/// Written for whoever reads it as a sentence — a CLI user, or an agent
/// reading tool output. The frontend draws its own words instead, because a
/// panel can point at the settings row and a terminal cannot.
impl std::fmt::Display for IssueUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConnected => write!(
                f,
                "Dray is not connected to an issue tracker. Connect Linear in Dray's settings, \
                 or sign in to GitHub with `gh auth login`."
            ),
            Self::Unauthorized => write!(
                f,
                "Linear rejected the stored key. Reconnect it in Dray's settings."
            ),
            Self::Offline(detail) => write!(f, "Could not reach Linear: {detail}"),
            Self::Other(detail) => write!(f, "{detail}"),
        }
    }
}

impl std::error::Error for IssueUnavailable {}

// ── the connection ───────────────────────────────────────────────────────────

/// Where the key lives: `~/.dray/credentials.json`, `0600`.
///
/// **Not the OS keychain, and that was a considered retreat.** macOS ties a
/// keychain grant to the exact binary that asked for it, so every rebuild is a
/// new application as far as the ACL is concerned and the grant never sticks —
/// which on a development machine is an authorisation dialog several times an
/// hour, forever. Signing with a stable Developer ID settles it for a shipped
/// build and does nothing for anyone working on the app.
///
/// What the retreat costs is worth stating plainly: this key is readable by
/// anything running as the user, where a keychain entry is not. What makes it
/// tolerable is the company it keeps — `~/.dray` is `0700` and already holds
/// every transcript, which is to say every file the agent has read or written
/// on this machine. A read-only issue-tracker key is not the most sensitive
/// thing in that directory by a wide margin. `gh`, `npm` and `aws` all make the
/// same trade.
///
/// Its own file rather than a field on `settings.json`, for two reasons that
/// both bite: settings are rewritten whole and read on the launch path where a
/// parse failure falls back to defaults — which would silently forget the key
/// — and a struct the frontend may be handed is no place for a credential.
const CREDENTIALS_FILE: &str = "credentials.json";

/// Serializes writers, like every other whole-file rewrite here.
static CREDENTIALS_LOCK: Mutex<()> = Mutex::const_new(());

/// What Linear's key is filed under, on disk. GitHub's credential is `gh`'s own
/// and Dray stores none, so this is the only entry.
const LINEAR_CREDENTIAL: &str = "linear";

async fn credentials_path() -> Result<PathBuf, String> {
    crate::store::config_dir()
        .await
        .map(|dir| dir.join(CREDENTIALS_FILE))
        .map_err(|e| format!("could not open the Dray directory: {e}"))
}

async fn read_credentials() -> HashMap<String, String> {
    let Ok(path) = credentials_path().await else {
        return HashMap::new();
    };

    // A file that exists and cannot be read or parsed reads as no key, which
    // presents as "not connected" and is curable by connecting again. Absent
    // is the ordinary case, and `read_json` says nothing about it.
    crate::store::read_json(&path).await.unwrap_or_else(|e| {
        eprintln!("[credentials read err] {e:#}");
        HashMap::new()
    })
}

/// Linear's key, or `None` where nothing is stored.
///
/// Unreadable reads as *not connected* rather than as an error — the cure is
/// the same either way, which is to connect again.
pub async fn read_key() -> Option<String> {
    read_credentials()
        .await
        .get(LINEAR_CREDENTIAL)
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
}

/// [`read_key`] for a read that cannot go on without one.
async fn linear_key() -> Result<String, IssueUnavailable> {
    read_key().await.ok_or(IssueUnavailable::NotConnected)
}

/// Writes the file whole at `0600`, the mode riding the temp file's create —
/// see [`store::write_private_atomic`] for why no other order will do.
async fn write_credentials(next: &HashMap<String, String>) -> Result<(), String> {
    write_credentials_at(&credentials_path().await?, next)
}

/// Takes the path so a test can round-trip against a tempdir and read the mode
/// back, rather than writing into the real `~/.dray`.
fn write_credentials_at(
    path: &std::path::Path,
    next: &HashMap<String, String>,
) -> Result<(), String> {
    let body = serde_json::to_string_pretty(next).map_err(|e| e.to_string())?;

    store::write_private_atomic(path, body.as_bytes())
        .map_err(|e| format!("could not write the credentials file: {e}"))
}

async fn write_key(key: &str) -> Result<(), String> {
    set_credential(LINEAR_CREDENTIAL, Some(key)).await
}

async fn delete_key() -> Result<(), String> {
    set_credential(LINEAR_CREDENTIAL, None).await
}

/// A credential stored under `name`, or `None` where nothing is. The Linear
/// key and each remote server's token (`servers.rs`) share this one file.
pub(crate) async fn credential(name: &str) -> Option<String> {
    read_credentials().await.remove(name).filter(|v| !v.trim().is_empty())
}

/// Every credential holding a value, by name and value, for a caller that
/// keeps several of one kind (sandbox accounts).
pub(crate) async fn credentials_named(keep: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> =
        read_credentials().await.into_iter().filter(|(name, value)| keep(name) && !value.trim().is_empty()).collect();
    found.sort();
    found
}

/// The file as a rewrite starts from it. Malformed reads as empty, as
/// everywhere here; unreadable may be a good file, and writing over it would
/// take every other credential with it.
async fn credentials_to_edit(path: &std::path::Path) -> Result<HashMap<String, String>, String> {
    match store::read_json(path).await {
        Ok(held) => Ok(held),
        Err(e) if e.is::<serde_json::Error>() => Ok(HashMap::new()),
        Err(e) => Err(format!("{e:#}")),
    }
}

/// Stores `value` under `name`, or removes the entry for `None`.
pub(crate) async fn set_credential(name: &str, value: Option<&str>) -> Result<(), String> {
    let _guard = CREDENTIALS_LOCK.lock().await;
    let _across = crate::store::lock_across_processes("credentials.json").await;

    let mut next = credentials_to_edit(&credentials_path().await?).await?;
    let changed = match value {
        Some(value) => next.insert(name.to_string(), value.to_string()).as_deref() != Some(value),
        None => next.remove(name).is_some(),
    };
    // Already so is what the caller asked for, and rewriting the file to say
    // the same thing is work with no reader.
    if !changed {
        return Ok(());
    }

    write_credentials(&next).await
}

// ── wire helpers both trackers read with ─────────────────────────────────────

/// A string field, with an empty one read as absent.
fn optional(value: &serde_json::Value, field: &str) -> Option<String> {
    value
        .get(field)
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn text(value: &serde_json::Value, field: &str) -> String {
    optional(value, field).unwrap_or_default()
}

/// Linked PR numbers, sorted and deduplicated so a row reads the same twice
/// running whatever order the tracker listed them in.
fn pr_numbers(numbers: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut numbers: Vec<u32> = numbers.collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
}

// ── what a tag puts in front of the model ────────────────────────────────────

/// A tag as it is written into a prompt: the identifier, then the title.
///
/// Identifier and title, and deliberately nothing else. The agent has the
/// tracker's own MCP server to read descriptions, comments and links with, and
/// it fetches what it needs in the shape it wants — where a description pasted
/// in here is a wall of text at the top of every prompt, stale the moment
/// somebody edits the issue, and paid for again on every follow-up. The
/// identifier is the address; the title is what makes the prompt readable
/// before anything has been fetched.
///
/// The same string the composer's picker writes, so a tag typed by hand, picked
/// from the menu, or named with `--issue` all read identically in the
/// transcript and to the model. That is what retired the separate block this
/// used to append: with the title in the tag, the block had nothing left to
/// say, and a transcript that had to strip its own prompt back apart is a
/// pattern match waiting to eat somebody's sentence.
pub fn tag_text(issue: &IssueRef) -> String {
    // A link made without a title — `dray issue link` writes down what it is
    // given — leaves the identifier standing alone rather than a trailing
    // space nobody typed. Matches `issueTag` in issue.ts, which has to agree
    // with this or a tag reads one way in the composer and another once sent.
    if issue.title.trim().is_empty() {
        return format!("#{}", issue.identifier);
    }

    format!("#{} {}", issue.identifier, issue.title)
}

/// Every `#ABC-123` in a prompt, in the order they appear and without repeats.
///
/// The rule is the token's, the same one `@` mentions follow on the other side
/// of the bridge: a `#` has to *open* a word, so a colour like `#fff` mid
/// sentence stays prose — and what follows has to be a team key and a number,
/// which is what keeps a markdown heading out.
pub fn issue_tags(prompt: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();

    for token in prompt.split_whitespace() {
        // Leading punctuation is stripped so `(#DRA-1)` tags; trailing is left
        // to `parse_identifier`, which stops at the first non-digit anyway.
        let token = token.trim_start_matches(['(', '[', '"', '\'']);
        let Some(rest) = token.strip_prefix('#') else {
            continue;
        };

        if let Some(id) = parse_identifier(rest) {
            if !found.iter().any(|seen| seen == &id) {
                found.push(id);
            }
        }
    }

    found
}

/// `DRA-53` out of `DRA-53),`, or `owner/repo#12` out of `owner/repo#12).` —
/// and `None` when what follows the `#` is not an identifier at all.
///
/// **The GitHub shape is tried first**, because it is the narrower one: it
/// needs a slash and a `#`, neither of which a Linear identifier holds, so
/// there is nothing for the two rules to argue over. The other order would
/// reach the same answer today and would stop doing so the day either rule
/// widens.
///
/// A plugin's address opens with an installed tracker's id and a `:`. Any other
/// `:` is the sentence's, as in `#DRA-53: fix it`.
///
/// A bare `#123` is refused, deliberately. A number alone is meaningful only
/// relative to a repository and a prompt is full of them — `#1` in prose would
/// file a session under whichever repo happened to be nearest.
pub fn parse_identifier(text: &str) -> Option<String> {
    if let Some(id) = parse_github_identifier(text) {
        return Some(id);
    }
    if let Some(address) = plugin::parse_address(text) {
        return Some(address);
    }

    let (key, number) = text.split_once('-')?;

    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    // A team key always starts with a letter, which is what keeps `#1-2` out.
    if !key.chars().next()?.is_ascii_alphabetic() {
        return None;
    }

    let digits: String = number.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }

    Some(format!("{}-{}", key.to_uppercase(), digits))
}

/// Characters GitHub allows in an owner or a repository name. Deliberately
/// narrow: what this must not do is match a *path* somebody wrote, which is why
/// two segments and a `#` are all required.
fn is_slug_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')
}

/// `owner/repo#12` out of `owner/repo#12).`, or `None` for anything else.
///
/// **Case is kept as written.** GitHub is case-insensitive on a slug, so
/// uppercasing one would reach the same issue and make the tag in the reader's
/// own sentence disagree with the repository they typed.
fn parse_github_identifier(text: &str) -> Option<String> {
    let (repo, number) = text.split_once('#')?;
    let (owner, name) = repo.split_once('/')?;

    // The owner has to open with something nameable, which is what keeps a
    // leading `/` or a lone `-` out.
    if !owner.chars().next()?.is_ascii_alphanumeric() {
        return None;
    }
    // GitLab's nested groups put more slashes in `name`, each segment named
    // like an owner — `group/sub/project#12` — and a GitLab host in front may
    // carry its port, `localhost:8929/group/project#12`, as the composer's
    // `parseIdentifier` allows.
    let segment = |s: &str| !s.is_empty() && s.chars().all(is_slug_char);
    let (owner_name, port) = owner.split_once(':').unwrap_or((owner, ""));
    let port_fits = !owner.contains(':') || (!port.is_empty() && port.chars().all(|c| c.is_ascii_digit()));
    if !owner_name.chars().all(is_slug_char) || !port_fits || !name.split('/').all(segment) {
        return None;
    }

    let digits: String = number.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }

    Some(format!("{}#{digits}", gitlab::lower_host(repo)))
}

/// What a prompt's tags came to.
///
/// Two lists because a tag answers two different questions. `mentioned` is what
/// this prompt names — it rides the `user_message` event, so the tag in the
/// bubble draws as a button opening the tracker. `linked` is what the *session*
/// is about, and only a caller naming an issue outright puts one there: a
/// `#DRA-53` in prose is a mention, and "unrelated to #DRA-53" must not file the
/// session under it forever.
pub struct ExpandedTags {
    pub prompt: String,
    pub mentioned: Vec<IssueRef>,
    pub linked: Vec<IssueRef>,
}

/// A link with the identifier and nothing else — what is written down when the
/// tracker could not be asked, and what `dray issue link` writes when its caller
/// passes no `--title`. `tag_text` drops the trailing space for one of these and
/// `openIssue` reads the empty address as none, so a ⌘-click on its tag opens
/// no page rather than one that is not there.
fn bare_ref(identifier: String) -> IssueRef {
    IssueRef {
        // By shape, like everything else that has to name a tracker without
        // being told one: a bare link is written down exactly when the tracker
        // could not be asked, so the spelling is all there is to go on.
        tracker: IssueTracker::of(&identifier),
        id: identifier.clone(),
        identifier,
        title: String::new(),
        url: String::new(),
    }
}

/// The prompt as the model will see it, and every issue it is against.
///
/// Two sources, one answer: the `#ABC-123` tags already in the text, and
/// identifiers named outright — `dray new --issue`, the only caller that does.
/// A named issue that is not already tagged in the text
/// is **appended as a tag**, in the same `#DRA-53 Title` form the composer's
/// picker writes, so there is one shape a tag takes and one thing the
/// transcript has to draw. Nothing is appended for an issue the text already
/// names: the reader wrote it, and repeating it under their own sentence is the
/// same fact twice.
///
/// **Best effort, always.** A send must never fail because Linear is
/// unreachable, a key has been revoked, or a tag names an issue that does not
/// exist: the tag stays in the text, the link is not recorded, and nothing is
/// said. The reverse — refusing the prompt — would make an issue tracker a
/// dependency of typing.
///
/// **Best effort does not extend to losing a named issue.** A tag the reader
/// wrote is *in the prompt already*, so an unresolved one costs its title and
/// nothing else. One arriving through `--issue` is not: dropping it left the
/// model a prompt with no mention of the work at all, and answered identically
/// to success — the caller asked for a session about `DRA-53` and got one about
/// nothing. So a named issue that could not be resolved is appended bare and
/// linked bare, exactly as `dray issue link` writes one. Absent metadata is an
/// ordinary state here, not an error.
///
/// Looked up together: the send waits on this, and each lookup is a request.
pub async fn expand_tags(prompt: &str, named: &[String]) -> ExpandedTags {
    let wanted = wanted_tags(prompt, named);

    if wanted.is_empty() {
        return ExpandedTags {
            prompt: prompt.to_string(),
            mentioned: Vec::new(),
            linked: Vec::new(),
        };
    }

    // `None` is ordinary: nobody has connected Linear. The named issues below
    // still have to reach the prompt, so this is not a return — and a GitHub
    // tag in the same prompt does not need it at all.
    let key = read_key().await;
    crate::byo_boat::plugin::ensure_loaded().await;

    let resolved = resolve_tags(&wanted, |tag| look_up_tag(key.as_deref(), tag)).await;

    apply_tags(prompt, &wanted, resolved)
}

/// The plugin tracker holding a bare `WEB-12`'s project, with its key.
async fn claimed(tag: &str) -> Option<(&'static str, &str)> {
    if IssueTracker::of(tag) != IssueTracker::Linear {
        return None;
    }
    let (project, _) = tag.rsplit_once('-')?;
    Some((plugin::claiming(project).await?, tag))
}

/// What a person typed, as Dray names the issue: a tracker's own spelling
/// kept, and a bare `WEB-12` a plugin's address where Linear isn't connected
/// and that plugin holds project `WEB`.
pub async fn address(text: &str) -> Option<String> {
    crate::byo_boat::plugin::ensure_loaded().await;
    let identifier = parse_identifier(text.trim().trim_start_matches('#'))?;
    if read_key().await.is_none() {
        if let Some((id, key)) = claimed(&identifier).await {
            return Some(format!("{id}:{key}"));
        }
    }
    Some(identifier)
}

/// Looks every tag up at once, answering in the order they were written.
async fn resolve_tags<'a, F>(
    wanted: &'a [WantedTag],
    look_up: impl Fn(&'a str) -> F,
) -> Vec<Option<IssueRef>>
where
    F: std::future::Future<Output = Option<IssueRef>>,
{
    futures_util::future::join_all(wanted.iter().map(|tag| look_up(&tag.id))).await
}

/// One tag's issue, or `None` where its tracker cannot say.
async fn look_up_tag(key: Option<&str>, tag: &str) -> Option<IssueRef> {
    // Per tag, by shape: one prompt can name issues on both trackers, and
    // nothing above here has been told which.
    let found = match IssueTracker::of(tag) {
        // No id to try: a tag is a spelling, and the whole point of this
        // call is to find out what it names.
        IssueTracker::Linear => match key {
            Some(key) => linear::get_issue(key, tag, None).await.map(|d| d.issue.to_ref()),
            None => Err(IssueUnavailable::NotConnected),
        },
        IssueTracker::Github => github::get_issue(tag).await.map(|d| d.issue.to_ref()),
        IssueTracker::Gitlab => gitlab::get_issue(tag).await.map(|d| d.issue.to_ref()),
        IssueTracker::Plugin(id) => match plugin::split_address(tag) {
            Some((_, key)) => plugin::resolve(id, key).await.map_err(Into::into),
            None => Err(IssueUnavailable::NotConnected),
        },
    };
    // Linear first, since `WEB-12` is its spelling; a plugin only where
    // Linear has no such issue and the plugin holds that project.
    let found = match found {
        Err(IssueUnavailable::NotConnected | IssueUnavailable::Other(_)) => match claimed(tag).await {
            Some((id, key)) => plugin::resolve(id, key).await.map_err(Into::into),
            None => found,
        },
        found => found,
    };

    match found {
        Ok(found) => Some(found),
        // Best effort, always: a send must never fail because a tracker is
        // unreachable, so the tag stays as text and nothing is said.
        Err(IssueUnavailable::NotConnected) => None,
        Err(e) => {
            eprintln!("[issue tag {tag}] {e:?}");
            None
        }
    }
}

/// One issue this prompt is about, and how it came to be here.
///
/// Two flags rather than one, because they answer different questions and an
/// issue can be both: `in_text` decides whether a tag has to be *appended*, and
/// `named` decides whether the session gets *linked*. Folded into one, an
/// `--issue DRA-53` on a prompt that also writes `#DRA-53` deduplicated onto the
/// in-text entry and lost the link the caller asked for outright.
#[derive(Debug, PartialEq)]
struct WantedTag {
    id: String,
    in_text: bool,
    named: bool,
}

/// Every issue this prompt is about. Text first, in the order it was written;
/// anything `--issue` named and the text did not, after.
fn wanted_tags(prompt: &str, named: &[String]) -> Vec<WantedTag> {
    let mut wanted: Vec<WantedTag> = issue_tags(prompt)
        .into_iter()
        .map(|id| WantedTag {
            id,
            in_text: true,
            named: false,
        })
        .collect();

    for identifier in named {
        // Through the same parse the text goes through: a caller may write
        // `#DRA-53` or `dra-53`, and both have to reach the issue the picker
        // would have.
        if let Some(id) = parse_identifier(identifier.trim_start_matches('#')) {
            match wanted.iter_mut().find(|seen| seen.id == id) {
                // The text names it too. One entry still, so nothing is
                // appended twice — but naming it outright is what links it, and
                // that intent must survive the merge.
                Some(seen) => seen.named = true,
                None => wanted.push(WantedTag {
                    id,
                    in_text: false,
                    named: true,
                }),
            }
        }
    }

    wanted
}

/// Builds the prompt the model is given and the links recorded beside it, from
/// whatever the tracker managed to answer.
///
/// Split from the read above so the rule is testable without a key and without
/// a network: what happens when nothing resolves is exactly the case worth
/// pinning, and it is the one a test process cannot reach by asking Linear.
fn apply_tags(
    prompt: &str,
    wanted: &[WantedTag],
    resolved: Vec<Option<IssueRef>>,
) -> ExpandedTags {
    let mut mentioned = Vec::new();
    let mut linked = Vec::new();
    let mut appended = Vec::new();

    for (tag, found) in wanted.iter().zip(resolved) {
        let reference = match found {
            Some(reference) => reference,
            // A tag the reader typed is already in the text and already says
            // what it says, so an unresolved one is left alone. A named one is
            // a link that was asked for, so it goes in bare rather than being
            // lost — in the text already or not.
            None if !tag.named => continue,
            None => bare_ref(tag.id.clone()),
        };

        // Only what the text does not already say: repeating a tag under the
        // reader's own sentence is the same fact twice.
        if !tag.in_text {
            appended.push(tag_text(&reference));
        }
        // Naming an issue outright is what links it. A `#DRA-53` in prose is a
        // mention, whether or not `--issue` also named it.
        if tag.named {
            linked.push(reference.clone());
        }
        mentioned.push(reference);
    }

    let text = if appended.is_empty() {
        prompt.to_string()
    } else {
        format!("{prompt}\n\n{}", appended.join("\n"))
    };

    ExpandedTags {
        prompt: text,
        mentioned,
        linked,
    }
}

// ── commands ─────────────────────────────────────────────────────────────────

/// What the settings dialog draws. `None` is a tracker nobody has connected.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IntegrationsView {
    pub linear: Option<TrackerAccount>,
    pub github: Option<TrackerAccount>,
    /// `glab`'s sign-ins, their hosts in `org_name`.
    pub gitlab: Option<TrackerAccount>,
    /// `gitlab` is still being read, so its absence says nothing yet.
    pub gitlab_reading: bool,
    /// Trackers the reader took off Issues. Their account stays above, since
    /// pull requests, tags and the rest of Dray go on using it.
    pub off: Vec<IssueTracker>,
    /// GitHub and GitLab where the reader put them on Issues. One in neither
    /// list is signed in and never picked.
    pub on: Vec<IssueTracker>,
    /// Every tracker plugin installed here, connected or not.
    pub plugins: Vec<plugin::TrackerPlugin>,
}

/// The connected accounts.
///
/// **Two connections that mean different things.** Linear's is read from two
/// files at once: `credentials.json` says whether there is a key and
/// `settings.json` remembers whose it is, so a cached account with no key
/// behind it reads as disconnected — the key *is* the connection, and the cache
/// only saves a round trip to draw a name. GitHub's is `gh`'s own token, which
/// Dray neither holds nor can invalidate, so the only honest question is
/// whether the CLI still answers.
///
/// Asked only where `gh` resolves, so a machine that has never had the CLI
/// spawns nothing to find out it has not.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn get_integrations() -> IntegrationsView {
    let mut settings = settings::read().await;
    let connected = read_key().await.is_some();
    let github = async {
        match crate::binpath::gh().await {
            Some(_) => github::account().await.ok(),
            None => None,
        }
    };
    let (github, gitlab) = tokio::join!(github, crate::gitlab::account());
    let gitlab_reading = gitlab.is_err();
    if settings.issues_on.is_none() {
        settings = adopt_used(settings, connected, github.is_some()).await;
    }

    IntegrationsView {
        linear: connected.then_some(settings.linear_account).flatten(),
        github,
        gitlab: gitlab.ok().flatten().map(|(user, hosts)| TrackerAccount {
            tracker: IssueTracker::Gitlab,
            user_id: user.clone(),
            user_name: user,
            org_name: hosts,
        }),
        gitlab_reading,
        off: offable_in(&settings.issues_off),
        on: offable_in(settings.issues_on.as_deref().unwrap_or_default()),
        plugins: plugin::installed().await,
    }
}

/// The trackers with a switch of their own: their sign-in is a CLI's and
/// serves pull requests too. Linear and a plugin are disconnected instead.
const OFFABLE: [IssueTracker; 2] = [IssueTracker::Github, IssueTracker::Gitlab];

fn offable_in(names: &[String]) -> Vec<IssueTracker> {
    OFFABLE.into_iter().filter(|t| names.contains(&t.spelled())).collect()
}

/// Which of GitHub and GitLab were in use before Issues asked: one a session
/// is linked to, and a signed-in GitHub beside Linear, whose page offered it.
fn used_before<'a>(beside_linear: bool, linked: impl Iterator<Item = &'a str>) -> Vec<String> {
    let linked: Vec<IssueTracker> = linked.map(IssueTracker::of).collect();
    OFFABLE
        .into_iter()
        .filter(|t| linked.contains(t) || (beside_linear && *t == IssueTracker::Github))
        .map(|t| t.spelled())
        .collect()
}

/// Puts [`used_before`] on Issues, once: a link made after this is no pick.
async fn adopt_used(settings: settings::AppSettings, linear: bool, github: bool) -> settings::AppSettings {
    // Unreadable is not unused, so it is asked again next time.
    let Ok(index) = crate::store::read_index().await else { return settings };
    let used = used_before(linear && github, index.iter().flat_map(|s| &s.issues).map(|i| i.identifier.as_str()));
    // Offline looks like signed out, so it isn't settled by one launch.
    if linear && !github {
        return settings::AppSettings { issues_on: Some(used), ..settings };
    }
    let kept = settings::update(|next| {
        next.issues_on.get_or_insert(used);
    })
    .await;
    kept.unwrap_or(settings)
}

/// Puts a tracker on Issues or takes it off, its sign-in untouched.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_issue_tracker(tracker: IssueTracker, on: bool) -> Result<IntegrationsView, String> {
    if !OFFABLE.contains(&tracker) {
        return Err("Only GitHub and GitLab are turned off here. Disconnect any other tracker.".into());
    }
    settings::update(|next| {
        let name = tracker.spelled();
        let picked = next.issues_on.get_or_insert_default();
        picked.retain(|t| *t != name);
        next.issues_off.retain(|t| *t != name);
        if on { picked } else { &mut next.issues_off }.push(name);
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(get_integrations().await)
}

/// `owner/repo` for the session's own checkout, or `None`.
///
/// What the composer's `#` picker asks before it reads: under GitHub the useful
/// list is *this repository's* issues, and nothing else in the frontend knows
/// which repository a session sits in. No network — a remote is read out of the
/// repository's own config — so the frontend caches it per directory.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn github_repo(cwd: String) -> Option<String> {
    crate::git::github_slug(&cwd).await
}

/// Validates a personal API key, then saves it.
///
/// Validated first, always: a key stored without being tried is one the reader
/// finds out about the next time they open the picker, by which point they have
/// left settings and the failure looks like the feature being broken. The
/// identity comes back from the same call, which is what the row draws.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn connect_linear(key: String) -> Result<IntegrationsView, String> {
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err("Paste a Linear API key first.".into());
    }

    let account = linear::verify(&key).await.map_err(|e| match e {
        IssueUnavailable::Unauthorized => {
            "Linear rejected that key. Check it was copied whole and has not been revoked."
                .to_string()
        }
        IssueUnavailable::Offline(detail) => format!("Could not reach Linear: {detail}"),
        IssueUnavailable::Other(detail) => detail,
        IssueUnavailable::NotConnected => "No key.".to_string(),
    })?;

    write_key(&key).await?;

    settings::update(|next| next.linear_account = Some(account))
        .await
        .map_err(|e| e.to_string())?;

    // After the key and the account are both down, so this reports a connection
    // that exists rather than an attempt. The account itself is never sent —
    // only that a tracker is now connected.
    crate::analytics::feature_used("linear_connected");

    Ok(get_integrations().await)
}

/// Forgets the key and the account. Sessions keep their linked issues: a link
/// records what the work was about, and it stays readable — identifier and
/// title are already on it — whether or not anyone can still reach the tracker.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn disconnect_linear() -> Result<IntegrationsView, String> {
    delete_key().await?;

    settings::update(|next| next.linear_account = None)
        .await
        .map_err(|e| e.to_string())?;

    Ok(get_integrations().await)
}

/// Issues matching `query`, best first.
///
/// One command behind both the page and the composer's `#` picker, because they
/// ask the same question with different filters — two commands would be two
/// orderings of one list, which reads as the picker disagreeing with the page
/// about which issue is most urgent.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_issues(query: IssueQuery, limit: usize) -> Result<Vec<Issue>, IssueUnavailable> {
    match query.tracker {
        IssueTracker::Linear => {
            let key = linear_key().await?;

            linear::list_issues(&key, &query, None, limit).await.map(|page| page.issues)
        }
        // No repository is every repository: one search, the way the pull
        // requests page reads, so a machine with no project attached still
        // lists the reader's issues (#2048).
        IssueTracker::Github => match query.team_id.as_deref().filter(|id| !id.is_empty()) {
            Some(repo) => github::list_issues(repo, &query, limit).await,
            None => github::search_issues(&query, None, limit).await.map(|page| page.issues),
        },
        IssueTracker::Gitlab => gitlab::list_issues(&query, None, limit).await.map(|page| page.issues),
        IssueTracker::Plugin(id) => {
            let mut rows = plugin::list(id, &query, None, limit).await?.issues;
            rows.truncate(limit);
            Ok(rows)
        }
    }
}

/// One page of `query`'s issues, from `after` or the start.
///
/// Beside [`list_issues`] rather than in place of it: the phones and older
/// apps still ask that one.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_issues_page(query: IssueQuery, after: Option<String>, limit: usize) -> Result<IssuePage, IssueUnavailable> {
    let after = after.as_deref().filter(|a| !a.is_empty());
    match query.tracker {
        IssueTracker::Linear => linear::list_issues(&linear_key().await?, &query, after, limit).await,
        IssueTracker::Github => github::search_issues(&query, after, limit).await,
        IssueTracker::Gitlab => gitlab::list_issues(&query, after, limit).await,
        IssueTracker::Plugin(id) => Ok(plugin::list(id, &query, after, limit).await?),
    }
}

/// Files an issue on `tracker` and answers with it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn create_issue(tracker: IssueTracker, issue: NewIssue) -> Result<Issue, IssueUnavailable> {
    if issue.title.trim().is_empty() {
        return Err(IssueUnavailable::Other("Give the issue a title.".into()));
    }
    match tracker {
        IssueTracker::Linear => linear::create_issue(&linear_key().await?, &issue).await,
        IssueTracker::Github => github::create_issue(&issue).await,
        IssueTracker::Gitlab => gitlab::create_issue(&issue).await,
        IssueTracker::Plugin(id) => Ok(plugin::create(id, issue).await?),
    }
}

/// Comments on an issue, `id` its tracker's own where the caller holds one.
///
/// Answers nothing: a re-read here that failed would report a comment that
/// went through as one that didn't, and invite a second.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn comment_issue(identifier: String, id: Option<String>, body: String) -> Result<(), IssueUnavailable> {
    if body.trim().is_empty() {
        return Err(IssueUnavailable::Other("The comment is empty.".into()));
    }
    match IssueTracker::of(&identifier) {
        IssueTracker::Linear => linear::comment_issue(&linear_key().await?, &identifier, id.as_deref(), &body).await,
        IssueTracker::Github => github::comment_issue(&identifier, &body).await,
        IssueTracker::Gitlab => gitlab::comment_issue(&identifier, &body).await,
        IssueTracker::Plugin(tracker) => Ok(plugin::comment(tracker, plugin_key(&identifier)?, id.as_deref(), &body).await?),
    }
}

/// One issue, opened — description and comments included.
///
/// `id` is optional because the caller does not always have one: the panel is
/// drawing a link that already carries the tracker's own id, while the page is
/// opening a row it just read. Passing it is what keeps an issue readable after
/// it moves team and its identifier renumbers.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn get_issue(
    identifier: String,
    id: Option<String>,
) -> Result<IssueDetail, IssueUnavailable> {
    match IssueTracker::of(&identifier) {
        IssueTracker::Linear => {
            let key = linear_key().await?;

            linear::get_issue(&key, &identifier, id.as_deref()).await
        }
        // `id` goes unread: GitHub redirects a transferred issue on its own
        // side, so the identifier keeps working where a Linear one renumbers.
        IssueTracker::Github => match plugin_card_row(&identifier).await {
            Some(name) => Err(IssueUnavailable::Other(format!("Update Dray on this device to open {name} issues."))),
            None => github::get_issue(&identifier).await,
        },
        IssueTracker::Gitlab => gitlab::get_issue(&identifier).await,
        IssueTracker::Plugin(tracker) => {
            let key = plugin_key(&identifier)?;
            Ok(plugin::get(tracker, key, id.as_deref()).await?)
        }
    }
}

/// The plugin whose card an app from before plugins opened a row of: it reads
/// every card as a repository's, so it asks for `jira#1`, the row's place.
async fn plugin_card_row(identifier: &str) -> Option<String> {
    let (repo, _) = identifier.rsplit_once('#')?;
    if repo.contains('/') {
        return None;
    }
    crate::byo_boat::plugin::ensure_loaded().await;
    crate::byo_boat::plugin::find_tracker(repo).map(|t| t.manifest.name.clone())
}

/// The tracker's own key in a plugin's address.
fn plugin_key(identifier: &str) -> Result<&str, IssueUnavailable> {
    plugin::split_address(identifier).map(|(_, key)| key).ok_or_else(|| IssueUnavailable::Other(format!("{identifier} is not an issue")))
}

/// Moves an issue's status or priority, and answers with the issue as it now
/// stands.
///
/// The one change made to an issue that is already there, beside
/// [`comment_issue`]. Assignee and labels stay out: the agent has the
/// tracker's own MCP server or CLI for those.
///
/// Both fields are optional and `None` means *leave it*, which is why priority
/// arrives as an `Option<IssuePriority>` rather than as a number: "no priority"
/// is a level a reader can choose ([`IssuePriority::None`], wire `0`), so a
/// bare integer could not tell clearing one from not touching it.
///
/// Re-read afterwards rather than trusting the mutation's own echo: the panel
/// draws a whole [`IssueDetail`], and one read is what keeps description,
/// comments and the new status arriving as one answer.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn update_issue(
    identifier: String,
    id: String,
    state_id: Option<String>,
    priority: Option<IssuePriority>,
) -> Result<IssueDetail, IssueUnavailable> {
    // The pane draws no status menu for one, as `states` is empty.
    if let IssueTracker::Gitlab = IssueTracker::of(&identifier) {
        return Err(IssueUnavailable::Other("Dray does not change GitLab issues".into()));
    }
    if let IssueTracker::Github = IssueTracker::of(&identifier) {
        // **GitHub has no priority field at all**, so this is a refusal rather
        // than a write that quietly does nothing. The menu is not drawn for a
        // GitHub row either — this is the second statement of that, for a
        // caller the frontend does not own.
        if priority.is_some() {
            return Err(IssueUnavailable::Other(
                "GitHub issues have no priority".into(),
            ));
        }

        if let Some(state_id) = state_id.as_deref() {
            github::update_issue(&identifier, state_id).await?;
        }

        return github::get_issue(&identifier).await;
    }

    if let IssueTracker::Plugin(tracker) = IssueTracker::of(&identifier) {
        let key = plugin_key(&identifier)?;
        if state_id.is_some() || priority.is_some() {
            plugin::update(tracker, key, &id, state_id.as_deref(), priority).await?;
        }
        return Ok(plugin::get(tracker, key, Some(&id)).await?);
    }

    let key = linear_key().await?;

    linear::update_issue(&key, &id, state_id.as_deref(), priority).await?;

    linear::get_issue(&key, &identifier, Some(&id)).await
}

/// A file uploaded to an issue, fetched with the stored key.
///
/// **The whole reason this command exists.** Linear's uploads live behind the
/// same auth the API does, so the `<img src>` in a description resolves to a
/// 401 and the webview draws its broken-image box — which reads as "Dray cannot
/// show this" rather than "this needs a key". Fetching here and handing back a
/// `data:` URL is what makes an image in an issue an image on screen.
///
/// Bytes rather than a signed URL because Linear issues none, and `data:`
/// rather than a local file because these are read once and thrown away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct IssueAsset {
    /// `image/png`, `text/plain`… as the server reported it.
    pub mime: String,
    /// `data:<mime>;base64,…`, ready to put in a `src` or an `href`.
    pub data_url: String,
    pub bytes: u64,
}

/// Anything larger is refused rather than read into memory and turned into a
/// string a third bigger again. Well past a screenshot, which is what these
/// nearly always are.
const MAX_ASSET: u64 = 10 * 1024 * 1024;

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn fetch_issue_asset(url: String) -> Result<IssueAsset, IssueUnavailable> {
    let key = linear_key().await?;

    linear::fetch_asset(&key, &url, MAX_ASSET).await
}

/// The teams and projects the filter row offers — or, under GitHub, the
/// repositories, which is the same question about a different bucket.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_issue_filters(
    tracker: IssueTracker,
    repo: Option<String>,
) -> Result<IssueFilters, IssueUnavailable> {
    match tracker {
        IssueTracker::Linear => {
            let key = linear_key().await?;

            linear::list_filters(&key).await
        }
        // The repository decides the labels, so this read moves with the pick
        // rather than being made once per connection the way Linear's is.
        IssueTracker::Github => github::list_filters(repo.as_deref()).await,
        IssueTracker::Gitlab => gitlab::list_filters(repo.as_deref()).await,
        // A project's id here, for the trackers whose labels and statuses are
        // a project's own.
        IssueTracker::Plugin(id) => Ok(plugin::filters(id, repo.as_deref()).await?),
    }
}

/// Signs a tracker plugin in with what its fields ask for, checked with the
/// tracker before any of it is kept.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn connect_tracker(id: String, fields: plugin::Auth) -> Result<IntegrationsView, String> {
    crate::byo_boat::plugin::ensure_loaded().await;
    plugin::connect(&id, fields).await?;
    Ok(get_integrations().await)
}

/// Forgets a tracker plugin's sign-in. Sessions keep their links, as Linear's do.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn disconnect_tracker(id: String) -> Result<IntegrationsView, String> {
    plugin::disconnect(&id).await?;
    Ok(get_integrations().await)
}

/// Untags a session. The issue itself is untouched: a link is a fact about the
/// session, never a write to its tracker.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn unlink_issue(
    session_id: String,
    key: String,
    sink: Sink,
) -> Result<Vec<IssueRef>, IssueUnavailable> {
    let issues = store::unlink_session_issue(&session_id, &key)
        .await
        .map_err(IssueUnavailable::other)?;
    let event = IssuesChangedEvent { session_id, issues: issues.clone() };
    sink.emit(ISSUES_CHANGED, &event).ok();
    Ok(issues)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue_ref(identifier: &str, title: &str) -> IssueRef {
        IssueRef {
            tracker: IssueTracker::Linear,
            id: format!("uuid-{identifier}"),
            identifier: identifier.into(),
            title: title.into(),
            url: format!("https://linear.app/x/issue/{identifier}"),
        }
    }

    /// Saving one key rewrites the whole file, so one that is there and cannot
    /// be read refuses the save rather than starting over without the rest.
    #[tokio::test]
    async fn a_key_is_never_saved_over_credentials_that_could_not_be_read() {
        let dir = std::env::temp_dir().join(format!("dray-credentials-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("unreadable.json")).unwrap();
        std::fs::write(dir.join("malformed.json"), "{").unwrap();
        std::fs::write(dir.join("good.json"), r#"{"linear":"k"}"#).unwrap();

        assert!(credentials_to_edit(&dir.join("unreadable.json")).await.is_err());
        assert!(credentials_to_edit(&dir.join("malformed.json")).await.unwrap().is_empty());
        assert!(credentials_to_edit(&dir.join("missing.json")).await.unwrap().is_empty());
        assert_eq!(credentials_to_edit(&dir.join("good.json")).await.unwrap()["linear"], "k");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_named_issue_reaches_the_prompt_even_when_nothing_resolves() {
        let wanted = wanted_tags("do the thing", &["DRA-53".into()]);
        // No tracker connected, a revoked key, an unreachable Linear — every
        // one of them arrives here as `None`, and this is the case that used to
        // drop the issue and answer identically to success.
        let out = apply_tags("do the thing", &wanted, vec![None]);

        assert!(
            out.prompt.contains("#DRA-53"),
            "the tag is missing from {:?}",
            out.prompt
        );
        assert_eq!(out.linked.len(), 1);
        assert_eq!(out.linked[0].identifier, "DRA-53");
        // Bare — an identifier and no more, exactly as `dray issue link` writes
        // one with no `--title`.
        assert!(out.linked[0].title.is_empty());
        assert!(out.linked[0].url.is_empty());
    }

    #[test]
    fn a_tag_the_reader_typed_is_left_where_it_is() {
        let prompt = "look at #DRA-53 please";
        let wanted = wanted_tags(prompt, &[]);
        let out = apply_tags(prompt, &wanted, vec![None]);

        // Already in the text, so nothing is appended and nothing is doubled.
        assert_eq!(out.prompt, prompt);
        // And nothing is recorded: the tag says what it says without a link
        // behind it, where a named issue would have been lost entirely.
        assert!(out.mentioned.is_empty());
        assert!(out.linked.is_empty());
    }

    /// The whole of what a tag in prose is: a mention. "unrelated to #DRA-53"
    /// files the session under DRA-53 forever if this ever links again, and the
    /// reader has no way to see it happen. Resolved so the bubble can draw a
    /// button, and only that.
    #[test]
    fn a_tag_the_reader_typed_is_mentioned_but_never_linked() {
        let prompt = "this is unrelated to #DRA-53";
        let wanted = wanted_tags(prompt, &[]);
        let out = apply_tags(prompt, &wanted, vec![Some(issue_ref("DRA-53", "Tracker"))]);

        assert_eq!(out.prompt, prompt);
        assert_eq!(out.mentioned.len(), 1);
        assert!(out.linked.is_empty());
    }

    /// `--issue Git.Corp:8443/g/p#5` beside `#git.corp:8443/g/p#5` in the text
    /// is one issue: a GitLab host is lowercased on both.
    #[test]
    fn a_gitlab_host_named_in_two_cases_is_one_tag() {
        let wanted = wanted_tags("see #git.corp:8443/g/p#5", &["Git.Corp:8443/g/p#5".into()]);
        assert_eq!(wanted, vec![WantedTag { id: "git.corp:8443/g/p#5".to_string(), in_text: true, named: true }]);
    }

    #[test]
    fn a_named_issue_the_text_already_names_is_not_appended_twice() {
        let prompt = "look at #DRA-53 please";
        let wanted = wanted_tags(prompt, &["dra-53".into()]);

        // One entry, not two: `--issue` naming what the text already names is
        // the same issue, however it was spelled.
        assert_eq!(
            wanted,
            vec![WantedTag {
                id: "DRA-53".to_string(),
                in_text: true,
                named: true,
            }]
        );

        let out = apply_tags(prompt, &wanted, vec![None]);
        assert_eq!(out.prompt, prompt);
        // And the link survives the merge. Deduplicating onto the in-text entry
        // dropped it, so `--issue DRA-53` on a prompt that also wrote `#DRA-53`
        // silently started a session against nothing.
        assert_eq!(out.linked.len(), 1);
        assert_eq!(out.linked[0].identifier, "DRA-53");
    }

    /// The whole of what this file buys over the keychain it replaced: nobody
    /// but the owner can read it. Worth a test because the failure is silent —
    /// a key written at the process umask sits there world-readable and behaves
    /// identically in every other respect.
    #[cfg(unix)]
    #[test]
    fn the_credentials_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "dray-credentials-{}-{}",
            std::process::id(),
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("credentials.json");

        let mut creds = HashMap::new();
        creds.insert("linear".to_string(), "lin_api_secret".to_string());
        write_credentials_at(&path, &creds).unwrap();

        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "credentials must be owner-only");

        // And the temp file it landed through is gone, not left beside it
        // holding the same key.
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert_eq!(left.len(), 1, "only the credentials file should remain");
    }

    /// An older build fails a tracker it cannot spell, and the whole index with
    /// it, so a plugin's ref is written as Linear and read back by its shape.
    #[test]
    fn a_plugins_ref_is_written_so_older_builds_read_it() {
        let r = bare_ref("plane:WEB-12".into());
        assert_eq!(r.tracker, IssueTracker::Plugin("plane"));
        let written = serde_json::to_value(&r).unwrap();
        assert_eq!(written["tracker"], "linear");
        assert_eq!(serde_json::from_value::<IssueRef>(written).unwrap(), r);
        assert_eq!(serde_json::to_value(IssueTracker::Plugin("plane")).unwrap(), "plane");
        assert_eq!(serde_json::from_str::<IssueTracker>("\"plane\"").unwrap(), IssueTracker::Plugin("plane"));
        assert!(serde_json::from_str::<IssueTracker>("\"No Such\"").is_err());
        // A GitLab host's port is no plugin.
        assert_eq!(IssueTracker::of("localhost:8929/group/project#12"), IssueTracker::Gitlab);
    }

    #[test]
    fn a_tag_has_to_open_a_word() {
        assert_eq!(issue_tags("fix #DRA-53 please"), vec!["DRA-53"]);
        assert_eq!(issue_tags("#DRA-53"), vec!["DRA-53"]);
        // A colour, and a markdown heading: both are prose, and neither is an
        // identifier. This is the whole reason the shape is checked at all.
        assert!(issue_tags("use #fff for the border").is_empty());
        assert!(issue_tags("# Heading").is_empty());
        // Mid-word, so not a tag — the same rule `@` mentions follow.
        assert!(issue_tags("channel#DRA-1").is_empty());
    }

    #[test]
    fn punctuation_around_a_tag_is_not_part_of_it() {
        assert_eq!(issue_tags("see (#DRA-53), then stop"), vec!["DRA-53"]);
        assert_eq!(issue_tags("[#dra-7]"), vec!["DRA-7"]);
    }

    #[test]
    fn tags_keep_their_order_and_appear_once() {
        assert_eq!(
            issue_tags("#DRA-2 then #dra-1 and #DRA-2 again"),
            vec!["DRA-2", "DRA-1"]
        );
    }

    /// Each lookup here waits for all three to have started, so asked one at a
    /// time this never ends. The last written answers first.
    #[tokio::test]
    async fn tags_are_looked_up_together_and_keep_their_order() {
        let wanted = wanted_tags("#DRA-1 #DRA-2 #DRA-3", &[]);
        let started = tokio::sync::Barrier::new(3);
        let look_up = |tag: &str| {
            let (tag, started) = (tag.to_string(), &started);
            async move {
                started.wait().await;
                let early: u64 = tag[4..].parse().unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(20 * (3 - early))).await;
                (tag != "DRA-2").then(|| bare_ref(tag))
            }
        };
        let found = tokio::time::timeout(std::time::Duration::from_secs(5), resolve_tags(&wanted, look_up))
            .await
            .expect("looked up one at a time");
        let ids: Vec<_> = found.iter().map(|f| f.as_ref().map(|r| r.identifier.as_str())).collect();
        assert_eq!(ids, [Some("DRA-1"), None, Some("DRA-3")]);
    }

    #[test]
    fn a_number_alone_is_not_an_identifier() {
        assert!(issue_tags("#53").is_empty());
        assert!(issue_tags("#1-2").is_empty());
        assert!(issue_tags("#DRA-").is_empty());
    }

    /// GitHub's own cross-repo spelling, and the whole of what makes a tag an
    /// address there. Case is kept: GitHub is case-insensitive on a slug, so
    /// uppercasing one would reach the same issue and leave the reader's own
    /// sentence disagreeing with the repository they typed.
    #[test]
    fn a_github_tag_is_a_repository_and_a_number() {
        assert_eq!(
            issue_tags("see #monorepo-labs/dray#121 please"),
            vec!["monorepo-labs/dray#121"]
        );
        assert_eq!(issue_tags("#Owner/Repo.js#7"), vec!["Owner/Repo.js#7"]);
        // The same punctuation rules the Linear shape takes.
        assert_eq!(issue_tags("(#a/b#1),"), vec!["a/b#1"]);
        // One prompt, both trackers: nothing above `expand_tags` is told which
        // one a tag belongs to, so this is the case that has to work.
        assert_eq!(issue_tags("#DRA-53 and #a/b#2"), vec!["DRA-53", "a/b#2"]);
    }

    /// **A bare `#123` is refused on purpose.** A number alone is meaningful
    /// only relative to a repository, and prose is full of them — a tag that
    /// linked one would file a session under whichever repo happened to be
    /// nearest, which is a wrong link that reads exactly like a right one.
    #[test]
    fn a_github_tag_without_a_repository_is_prose() {
        assert!(issue_tags("closes #123").is_empty());
        assert!(issue_tags("#/repo#1").is_empty());
        assert!(issue_tags("#owner/#1").is_empty());
        assert!(issue_tags("#owner/repo#").is_empty());
        // A path is not an identifier, whatever it holds.
        assert!(issue_tags("#src/lib/issue.ts").is_empty());
    }

    /// The shape is what says which tracker to ask, and it is read in two
    /// places that cannot call each other — here and the frontend's
    /// `trackerOf`. Pinned on both sides.
    #[test]
    fn the_tracker_is_read_off_the_spelling() {
        assert_eq!(IssueTracker::of("owner/repo#12"), IssueTracker::Github);
        assert_eq!(IssueTracker::of("DRA-53"), IssueTracker::Linear);
        assert_eq!(IssueTracker::of("group/sub/project#12"), IssueTracker::Gitlab);
        assert_eq!(IssueTracker::of("gitlab.example.com/group/project#12"), IssueTracker::Gitlab);
        assert_eq!(parse_identifier("DRA-53:").as_deref(), Some("DRA-53"));
        assert_eq!(parse_identifier("dra-53:fix").as_deref(), Some("DRA-53"));
        assert_eq!(parse_identifier("note:DRA-53"), None);
        assert_eq!(parse_identifier("group/sub/project#12).").as_deref(), Some("group/sub/project#12"));
        assert_eq!(parse_identifier("group//project#12"), None);
        assert_eq!(parse_identifier("localhost:8929/group/project#12,").as_deref(), Some("localhost:8929/group/project#12"));
        assert_eq!(IssueTracker::of("localhost:8929/group/project#12"), IssueTracker::Gitlab);
        assert_eq!(parse_identifier("localhost:/group/project#12"), None);
        assert_eq!(parse_identifier("localhost:89a/group/project#12"), None);
        // A GitLab host is lowercased as the issue names it, the frontend's
        // `parseIdentifier` alike; a path and a GitHub slug keep their case.
        assert_eq!(parse_identifier("Git.Corp:8443/g/p#5").as_deref(), Some("git.corp:8443/g/p#5"));
        assert_eq!(parse_identifier("My.Group/Sub/App#1").as_deref(), Some("my.group/Sub/App#1"));
        assert_eq!(parse_identifier("My.Org/Repo#1").as_deref(), Some("My.Org/Repo#1"));
        // A bare link records the identifier in both fields, so this is the
        // path that decides which tracker an unresolved tag is filed under.
        assert_eq!(bare_ref("a/b#1".into()).tracker, IssueTracker::Github);
        assert_eq!(bare_ref("DRA-53".into()).tracker, IssueTracker::Linear);
    }

    /// A build from before GitLab fails a tracker it cannot spell, and these
    /// refs sit in `index.json`, so a GitLab one is written as GitHub and read
    /// back by its shape.
    #[test]
    fn a_gitlab_ref_is_written_so_older_builds_read_it() {
        let gitlab = bare_ref("group/sub/project#12".into());
        assert_eq!(gitlab.tracker, IssueTracker::Gitlab);
        let written = serde_json::to_value(&gitlab).unwrap();
        assert_eq!(written["tracker"], "github");
        let back: IssueRef = serde_json::from_value(written).unwrap();
        assert_eq!(back, gitlab);
        for other in ["owner/repo#3", "DRA-53"] {
            let r = bare_ref(other.into());
            let back: IssueRef = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
            assert_eq!(back, r, "{other}");
        }
        // One a build of this branch already wrote as `gitlab` still reads.
        let raw = r#"{"tracker":"gitlab","id":"","identifier":"a/b/c#1","title":"t","url":""}"#;
        assert_eq!(serde_json::from_str::<IssueRef>(raw).unwrap().tracker, IssueTracker::Gitlab);
    }

    /// A tag is an address and a title, and that is the whole of what the model
    /// is handed. Pinned so nobody "improves" it into a context dump — the agent
    /// has the tracker's own MCP server for the rest.
    ///
    /// The frontend writes this exact string when a row is picked
    /// ([applyIssue](../../../src/lib/issue.ts)), so the two are pinned on both
    /// sides: a tag picked from the menu and one appended by `--issue` have to
    /// be the same thing, or the transcript draws two shapes for one idea.
    #[test]
    fn a_tag_is_an_identifier_and_a_title() {
        let text = tag_text(&issue_ref("DRA-53", "Issue tracker integration"));

        assert_eq!(text, "#DRA-53 Issue tracker integration");
        assert!(
            !text.contains("http"),
            "no urls: the identifier is the address"
        );
    }

    /// Linear's `0` is "no priority", so ordering by the wire integer puts the
    /// least urgent issues at the top of the page.
    #[test]
    fn priority_ranks_urgent_first_and_unset_last() {
        let mut levels = vec![
            IssuePriority::from_wire(0),
            IssuePriority::from_wire(4),
            IssuePriority::from_wire(1),
            IssuePriority::from_wire(9),
        ];
        levels.sort();

        assert_eq!(
            levels,
            vec![
                IssuePriority::Urgent,
                IssuePriority::Low,
                IssuePriority::None,
                IssuePriority::None
            ]
        );
    }

    /// Someone already reading GitHub issues must not meet the first screen,
    /// and a sign-in nobody used for issues must.
    #[test]
    fn a_tracker_in_use_before_the_choice_is_on_issues() {
        assert_eq!(used_before(false, [].into_iter()), Vec::<String>::new());
        assert_eq!(used_before(true, [].into_iter()), ["github"]);
        assert_eq!(used_before(false, ["o/r#4", "jira:WEB-1"].into_iter()), ["github"]);
        assert_eq!(used_before(false, ["g/s/p#4", "DRA-5"].into_iter()), ["gitlab"]);
    }
}
