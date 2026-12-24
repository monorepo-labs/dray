//! Which tracker the issue surfaces read, and which repository under GitHub
//! (`lib/issueTracker.ts`). One pick for the whole app, never a merged list.

use dray_core::issues::{IssueTracker, TrackerAccount};
use serde_json::Value;
use ui_base::Prefs;

use crate::model::{IntegrationsView, tracker_id, tracker_of_id};
use crate::plugins::Plugins;

const TRACKER_KEY: &str = "ade.issueTracker";
/// Its own key, since it survives a trip through Linear and back.
const REPO_KEY: &str = "ade.issueRepo";
const CARRIED_KEY: &str = "ade.issueTrackerCarried";
const KIND_KEY: &str = "ade.mentionKind";
/// The repository each bot's `#` menu reads, by the bot's folder.
const BOT_REPO_KEY: &str = "ade.botMentionRepo";

/// Which trackers have something behind them to read: what the composer's `#`
/// menu offers. The Issues page asks [`trackers_on_issues`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connected(pub Vec<(IssueTracker, bool)>);

impl Connected {
    pub fn has(&self, tracker: IssueTracker) -> bool {
        self.0.iter().any(|&(t, on)| on && t == tracker)
    }

    /// Those connected, in the order the menu's chips stand.
    pub fn on(&self) -> impl Iterator<Item = IssueTracker> + '_ {
        self.0.iter().filter(|(_, on)| *on).map(|(t, _)| *t)
    }

    /// Whether the `#` menu has a second tracker to switch to.
    pub fn can_switch(&self) -> bool {
        self.on().count() > 1
    }

    /// Which tracker the `#` menu reads: the pick while it is connected, else
    /// the first that is, since a menu inside a sentence can't connect one.
    pub fn effective(&self, pick: IssueTracker) -> IssueTracker {
        if self.has(pick) {
            return pick;
        }
        self.on().next().unwrap_or(pick)
    }
}

/// What [`Connected`] says of a server's answer. One not read yet is nothing connected.
pub fn connected_trackers(view: Option<&IntegrationsView>) -> Connected {
    let none = IntegrationsView::default();
    let v = view.unwrap_or(&none);
    let listed = |list: &Option<Vec<IssueTracker>>, t| list.as_ref().is_some_and(|l| l.contains(&t));
    let mut rows = vec![
        (IssueTracker::Linear, v.linear.is_some()),
        // `gh` alone is enough for a tag, picked for the Issues page or not.
        (
            IssueTracker::Github,
            v.github.is_some() && !listed(&v.off, IssueTracker::Github),
        ),
        (
            IssueTracker::Gitlab,
            gitlab(v).is_some() && listed(&v.on, IssueTracker::Gitlab),
        ),
    ];
    rows.extend(v.plugins.iter().map(|p| (tracker_of_id(&p.id), p.account.is_some())));
    Connected(rows)
}

pub(crate) fn gitlab(v: &IntegrationsView) -> Option<&TrackerAccount> {
    v.gitlab.as_ref()?.as_ref()
}

/// A tracker on the Issues page.
#[derive(Clone, Debug, PartialEq)]
pub struct OnIssues {
    pub id: IssueTracker,
    /// `None` where its CLI is signed out, which `reading` says is not known yet.
    pub account: Option<TrackerAccount>,
    pub reading: bool,
}

/// What the page's dropdown lists: everything connected, bar a GitHub or GitLab
/// sign-in nobody put there. One signed out since stays, to be mended.
pub fn trackers_on_issues(view: Option<&IntegrationsView>) -> Vec<OnIssues> {
    let Some(v) = view else { return Vec::new() };
    let row = |id, account: Option<&TrackerAccount>, reading| OnIssues {
        id,
        account: account.cloned(),
        reading,
    };
    let mut rows = Vec::new();
    if v.linear.is_some() {
        rows.push(row(IssueTracker::Linear, v.linear.as_ref(), false));
    }
    let github = match &v.on {
        Some(on) => on.contains(&IssueTracker::Github),
        // An older server keeps no such list and shows GitHub by itself.
        None => v.github.is_some() && !v.off.as_ref().is_some_and(|o| o.contains(&IssueTracker::Github)),
    };
    if github {
        rows.push(row(IssueTracker::Github, v.github.as_ref(), false));
    }
    if v.on.as_ref().is_some_and(|on| on.contains(&IssueTracker::Gitlab)) {
        rows.push(row(IssueTracker::Gitlab, gitlab(v), v.gitlab_reading));
    }
    let plugins = v.plugins.iter().filter(|p| p.account.is_some());
    rows.extend(plugins.map(|p| row(tracker_of_id(&p.id), p.account.as_ref(), false)));
    rows
}

/// The page's tracker: the pick while it is on Issues, else the first that is.
pub fn tracker_on_page(pick: IssueTracker, rows: &[OnIssues]) -> Option<&OnIssues> {
    rows.iter().find(|r| r.id == pick).or(rows.first())
}

/// Whose sign-in it is, as one line. GitHub and GitLab are a login on a host.
pub fn account_line(account: &TrackerAccount) -> String {
    let TrackerAccount {
        tracker,
        user_id,
        user_name,
        org_name,
    } = account;
    if crate::plugins::open_or_closed(*tracker) {
        user_id.clone()
    } else if !org_name.is_empty() && !user_name.is_empty() {
        format!("{org_name}, as {user_name}")
    } else {
        format!("{org_name}{user_name}")
    }
}

/// Whether this app read GitHub issues before the page asked which trackers go
/// on it, so the update leaves them there. Asked once: what is stored after it
/// is a pick made on the new page.
pub(crate) fn carry_github(prefs: &mut Prefs, view: &IntegrationsView) -> bool {
    let Some(on) = &view.on else { return false };
    if prefs.bool(CARRIED_KEY).unwrap_or(false) {
        return false;
    }
    let used = prefs.str(TRACKER_KEY) == Some("github") || issue_repo(prefs).is_some();
    let off = view.off.as_deref().unwrap_or_default();
    let undecided = !on.contains(&IssueTracker::Github) && !off.contains(&IssueTracker::Github);
    // Signed out for now: asked again once it is known whether that was all.
    if used && undecided && view.github.is_none() {
        return false;
    }
    prefs.set(CARRIED_KEY, true);
    used && undecided
}

/// The stored pick, or Linear where nothing has been stored.
///
/// A plugin's is kept until the installed ones have been read, or a launch
/// would flip to Linear and back.
pub fn issue_tracker(prefs: &Prefs, plugins: &Plugins) -> IssueTracker {
    let Some(stored) = prefs.str(TRACKER_KEY) else {
        return IssueTracker::Linear;
    };
    let spelled = stored.len() >= 2
        && stored.starts_with(|c: char| c.is_ascii_lowercase())
        && stored.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    match stored {
        "linear" | "github" | "gitlab" => tracker_of_id(stored),
        _ if plugins.read() && !plugins.all().iter().any(|p| p.id == stored) => IssueTracker::Linear,
        _ if spelled => tracker_of_id(stored),
        _ => IssueTracker::Linear,
    }
}

pub(crate) fn set_issue_tracker(prefs: &mut Prefs, tracker: IssueTracker) {
    prefs.set(TRACKER_KEY, tracker_id(tracker));
}

/// The repository the GitHub half reads, or `None` for all of them (#2048).
pub fn issue_repo(prefs: &Prefs) -> Option<&str> {
    prefs.str(REPO_KEY).filter(|r| !r.is_empty())
}

pub(crate) fn set_issue_repo(prefs: &mut Prefs, repo: Option<&str>) {
    prefs.set(REPO_KEY, repo.map_or(Value::Null, Value::from));
}

/// What the composer's `#` menu lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MentionKind {
    #[default]
    Issues,
    Prs,
}

/// The `#` menu's Issues / PRs pick, kept across launches like the tracker's.
pub fn mention_kind(prefs: &Prefs) -> MentionKind {
    match prefs.str(KIND_KEY) {
        Some("prs") => MentionKind::Prs,
        _ => MentionKind::Issues,
    }
}

pub fn set_mention_kind(prefs: &mut Prefs, kind: MentionKind) {
    prefs.set(
        KIND_KEY,
        match kind {
            MentionKind::Issues => "issues",
            MentionKind::Prs => "prs",
        },
    );
}

/// A bot's folder holds its notes and has no remote, so the reader picks one.
pub fn bot_repo<'a>(prefs: &'a Prefs, folder: &str) -> Option<&'a str> {
    prefs.get(BOT_REPO_KEY)?.get(folder)?.as_str()
}

pub fn set_bot_repo(prefs: &mut Prefs, folder: &str, repo: &str) {
    let held = prefs.get(BOT_REPO_KEY).and_then(Value::as_object);
    let mut all = held.cloned().unwrap_or_default();
    all.insert(folder.into(), repo.into());
    prefs.set(BOT_REPO_KEY, all);
}
