//! Issue data: trackers, tags, search, states, colours. Five screens draw it.
//!
//! [`data`] is what a view reads. Every function here that takes `&mut App`
//! changes it from a handler, asks the server for what that needs, and lets the
//! views catch up on their own. [`IssueData`] is the part that hears the server.
//!
//! The React app's hooks each re-read when what they were given changes. Here a
//! view says what it shows once ([`show_page`], [`show_pane`], [`search`]) and
//! says it again when that moves; nothing is read while drawing.

mod chip;
mod color;
mod details;
mod flow;
mod integrations;
mod issue;
mod lists;
mod marks;
mod menus;
mod model;
mod pages;
mod plugins;
mod search;
mod server;
#[cfg(test)]
mod tests;
mod tracker;
mod writes;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use dray_core::issues::{Issue, IssueDetail, IssueRef, IssueTracker};
use rune::Tx;
use serde_json::Value;
use ui_base::{Action, App, Part};

pub use chip::{label_chip, label_dot};
pub use color::{ink, readable};
pub use details::{Pane, Spot};
pub use integrations::{Refused, Trackers};
pub use issue::{
    GROUPS, IssueGrouping, IssueSpan, OPENERS, apply_issue, cut_range, filter_issues, group_issues, insert_issue,
    is_settled, issue_span, issue_tag, short_identifier, tracker_of,
};
pub use lists::{List, Offered, Page};
pub use marks::{PRIORITY_LABEL, priority_icon, priority_label, state_icon, tracker_icon};
pub use menus::{PRIORITIES, float_priority, float_status, priority_glyph, priority_menu, status_glyph, status_menu};
pub use model::{
    IntegrationsView, IssueFilters, IssueGroup, IssueName, IssuePage, IssuePatch, IssueQuery, IssueUnavailable,
    NewIssue, Row, Tail, TrackerPlugin, as_unavailable, tracker_id, tracker_of_id,
};
pub use pages::ISSUE_PAGE;
pub use plugins::{Plugins, address_tracker, is_plugin, open_or_closed, scope_label};
pub use search::{RepoOf, Search, SearchFor};
pub use server::FINISHING_UPDATE;
pub use tracker::{
    Connected, MentionKind, OnIssues, account_line, bot_repo, connected_trackers, issue_repo, issue_tracker,
    mention_kind, set_bot_repo, set_mention_kind, tracker_on_page, trackers_on_issues,
};

use details::HeldDetail;
use flow::{Ask, Flow, Then, drive};
use lists::Held;
use writes::{Pick, Waiting};

/// Everything known about issues, whichever screen asked.
#[derive(Default)]
pub struct Issues {
    plugins: Plugins,
    trackers: Trackers,
    page: Option<Page>,
    panes: [Pane; 2],
    search: Search,
    lists: Vec<Held>,
    details: Vec<HeldDetail>,
    picks: Vec<Pick>,
    queue: Vec<Waiting>,
    refused: Vec<IssueTracker>,
    repos: HashMap<String, Option<String>>,
    repos_out: HashSet<String>,
    titles: HashMap<String, String>,
    /// The page's question as last set, kept while the page is gone: starting a
    /// task leaves the page, and coming back had reset every filter.
    kept_query: Option<IssueQuery>,
    /// Which connection every cached read belongs to. A read that began under
    /// an older one is refused rather than filed.
    generation: u64,
    forgets: u64,
    ticks: u64,
    version: u64,
    asks: Vec<Ask>,
}

impl Issues {
    /// The installed plugins, and what every tracker is called and can do.
    pub fn plugins(&self) -> &Plugins {
        &self.plugins
    }

    pub fn trackers(&self) -> &Trackers {
        &self.trackers
    }

    /// The issues page, once [`show_page`] has opened it.
    pub fn page(&self) -> Option<&Page> {
        self.page.as_ref()
    }

    pub fn pane(&self, spot: Spot) -> &Pane {
        &self.panes[spot as usize]
    }

    /// The issue open beside the page.
    pub fn picked(&self) -> Option<&IssueRef> {
        self.pane(Spot::Page).issues().first()
    }

    /// The `#` menu's search.
    pub fn search(&self) -> &Search {
        &self.search
    }

    /// Whether the tracker turned its saved sign-in down at the last read,
    /// which the page's dropdown marks.
    pub fn is_refused(&self, tracker: IssueTracker) -> bool {
        self.refused.contains(&tracker)
    }

    /// The title written after `#<identifier>`. Nothing in the text closes one,
    /// so the side that wrote it is the only one that knows where a tag ends.
    pub fn placed_title(&self, identifier: &str) -> Option<&str> {
        self.titles.get(identifier).map(String::as_str)
    }

    /// Every title [`Issues::placed_title`] knows, for a reader that outlives this.
    pub fn placed_titles(&self) -> HashMap<String, String> {
        self.titles.clone()
    }

    /// Moves when what was read before can't be trusted: a tracker connected or
    /// not, a write landed, Refresh pressed. Files fetched from an issue go by it too.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Moves with any change here: a `memo` version. What is kept in `Prefs`
    /// (the mention kind, a bot's repository) is not covered.
    pub fn version(&self) -> u64 {
        self.version
    }

    fn new_generation(&mut self) {
        self.generation += 1;
    }

    fn tick(&mut self) -> u64 {
        self.ticks += 1;
        self.ticks
    }

    fn set_refused(&mut self, tracker: IssueTracker, is: bool) {
        self.refused.retain(|t| *t != tracker);
        if is {
            self.refused.push(tracker);
        }
    }
}

impl Flow<'_> {
    /// Every view on screen catches up with what changed.
    fn settle(&mut self) {
        self.catch_up_page();
        self.data.panes[Spot::Page as usize].set_active(self.data.page.as_ref().is_some_and(|p| p.active));
        self.catch_up_pane(Spot::Page);
        self.catch_up_pane(Spot::Task);
        self.catch_up_search();
        self.data.version += 1;
    }

    fn pick(&mut self, issue: Option<IssueRef>) {
        self.show_pane(Spot::Page, issue.into_iter().collect(), true);
    }
}

/// The state, for drawing.
pub fn data(app: &App) -> &Issues {
    thread_local!(static NOTHING: &'static Issues = Box::leak(Box::default()));
    app.part::<Issues>().unwrap_or_else(|| NOTHING.with(|n| *n))
}

/// Hears the server for the whole crate: what is connected is read each time
/// the link comes up, since a plugin can have moved while it was down, and
/// again when one does. In the app's list of parts, though it draws nothing.
pub struct IssueData;

impl Part for IssueData {
    fn id(&self) -> &'static str {
        "issue-data"
    }

    fn connected(&self, app: &mut App) {
        read_trackers(app);
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        if name == "plugins_changed" {
            trackers_moved(app, |_, _| {});
        }
    }
}

// The issues page.

/// Opens the page's data, or says whether the page is still on screen: a hidden
/// one keeps its place and reads nothing.
pub fn show_page(app: &mut App, active: bool) {
    drive(app, |flow| flow.show_page(active));
}

/// Lets go of the page. Its question and what it read are kept.
pub fn close_page(app: &mut App) {
    drive(app, |flow| flow.data.page = None);
}

/// The page's row in the trackers on Issues, or `None` where none is.
pub fn page_tracker(app: &App) -> Option<OnIssues> {
    let data = data(app);
    let rows = data.trackers.on_issues();
    tracker_on_page(issue_tracker(&app.prefs, &data.plugins), &rows).cloned()
}

/// Asks the page's list something else. Every change of filter goes through here.
pub fn set_query(app: &mut App, query: IssueQuery) {
    drive(app, |flow| flow.set_query(query));
}

/// Reads finished work, the first time one of its groups is opened.
pub fn want_settled(app: &mut App) {
    drive(app, |flow| flow.want_settled());
}

/// Reads the open list's next page, or the finished one's.
pub fn load_more(app: &mut App, settled: bool) {
    drive(app, |flow| flow.load_more(settled));
}

/// Reads the page again past everything held.
pub fn refresh_page(app: &mut App) {
    drive(app, |flow| flow.refresh_page());
}

/// Opens an issue beside the page, or shuts the pane.
pub fn pick_issue(app: &mut App, issue: Option<IssueRef>) {
    drive(app, |flow| flow.pick(issue));
}

// Whole issues.

/// The issues a task's tab shows, and whether it is on screen.
pub fn show_task_issues(app: &mut App, issues: Vec<IssueRef>, active: bool) {
    drive(app, |flow| flow.show_pane(Spot::Task, issues, active));
}

/// Reads a pane's issues again past everything held.
pub fn refresh_pane(app: &mut App, spot: Spot) {
    drive(app, |flow| flow.refresh_pane(spot));
}

/// One issue whole, from what is held while that is fresh: what a task started
/// from a list row takes its body from.
pub fn read_issue_detail(
    app: &mut App,
    issue: IssueName,
    done: impl FnOnce(&mut App, Result<Arc<IssueDetail>, IssueUnavailable>, &mut Tx) + Send + 'static,
) {
    drive(app, |flow| {
        flow.read_detail(issue.identifier.clone(), &issue.id, told(done))
    });
}

// Writes.

/// Moves an issue's status or priority. It shows at once, and goes back with a
/// notice where the tracker refuses.
pub fn update_issue(app: &mut App, issue: IssueName, patch: IssuePatch) {
    drive(app, |flow| flow.update_issue(issue, patch));
}

/// Files an issue on `tracker`. `None` is one filed whose answer this build
/// can't read.
pub fn create_issue(
    app: &mut App,
    tracker: IssueTracker,
    issue: &NewIssue,
    done: impl FnOnce(&mut App, Result<Option<Issue>, IssueUnavailable>, &mut Tx) + Send + 'static,
) {
    drive(app, |flow| flow.create_issue(tracker, issue, told(done)));
}

/// Comments on an issue. `done` runs once the comment is there to draw.
pub fn comment_issue(
    app: &mut App,
    issue: IssueName,
    body: &str,
    done: impl FnOnce(&mut App, Result<(), IssueUnavailable>, &mut Tx) + Send + 'static,
) {
    drive(app, |flow| flow.comment_issue(issue, body, told(done)));
}

fn told<T: Send + 'static>(done: impl FnOnce(&mut App, T, &mut Tx) + Send + 'static) -> Then<T> {
    Box::new(|flow, answer| flow.tell(|app, tx| done(app, answer, tx)))
}

// The `#` menu.

/// What the menu is asked, on every key and when it shuts.
pub fn search(app: &mut App, asked: SearchFor) {
    drive(app, |flow| flow.search(asked));
}

/// Asks which GitHub repository a folder is a clone of, once.
pub fn ask_github_repo(app: &mut App, folder: &str) {
    drive(app, |flow| flow.ask_github_repo(folder));
}

/// Remembers a title written after `#<identifier>`, for [`Issues::placed_title`].
pub fn remember_title(app: &mut App, identifier: &str, title: &str) {
    if !title.is_empty() {
        let issues = app.part_mut::<Issues>();
        issues.titles.insert(identifier.into(), title.into());
        issues.version += 1;
    }
}

/// A click on an issue tag. It opens here; held with ⌘ (Ctrl elsewhere), or
/// with nothing to open it, on the tracker's own page.
pub fn open_issue(app: &mut App, issue: &IssueRef, out: bool, tx: &mut Tx) {
    if !out {
        app.act(Action::OpenIssue(issue.clone()), tx);
    } else if !issue.url.is_empty()
        && let Err(e) = tx.open_url(&issue.url)
    {
        log::warn!("could not open an issue: {e:?}");
    }
}

// Which trackers, and which repository.

/// Picks the tracker every issue surface reads.
pub fn set_issue_tracker(app: &mut App, tracker: IssueTracker) {
    drive(app, |flow| tracker::set_issue_tracker(flow.prefs, tracker));
}

/// Picks the repository the page opens on under GitHub, `None` for all of them.
pub fn set_issue_repo(app: &mut App, repo: Option<&str>) {
    drive(app, |flow| tracker::set_issue_repo(flow.prefs, repo));
}

/// Reads what is connected. What Retry does after a failure.
pub fn read_trackers(app: &mut App) {
    drive(app, |flow| flow.read_trackers());
}

/// The app has installed or removed a tracker plugin. `done` runs once what is
/// installed was read again, whether or not that worked.
pub fn trackers_moved(app: &mut App, done: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    drive(app, |flow| flow.trackers_moved(told(move |app, (), tx| done(app, tx))));
}

/// Signs in to Linear or a plugin with what its fields ask for.
pub fn connect(
    app: &mut App,
    tracker: IssueTracker,
    fields: BTreeMap<String, String>,
    done: impl FnOnce(&mut App, Refused, &mut Tx) + Send + 'static,
) {
    drive(app, |flow| flow.connect(tracker, fields, told(done)));
}

/// Takes a tracker off Issues. GitHub and GitLab stay signed in.
pub fn disconnect(
    app: &mut App,
    tracker: IssueTracker,
    done: impl FnOnce(&mut App, Refused, &mut Tx) + Send + 'static,
) {
    drive(app, |flow| flow.disconnect(tracker, told(done)));
}

/// Puts GitHub or GitLab on Issues or takes it off, signed in either way.
pub fn set_tracker_on(
    app: &mut App,
    tracker: IssueTracker,
    on: bool,
    done: impl FnOnce(&mut App, Refused, &mut Tx) + Send + 'static,
) {
    drive(app, |flow| flow.set_tracker_on(tracker, on, told(done)));
}

/// Asks again whether `gh` or `glab` is signed in, and puts it on Issues if so.
pub fn recheck(app: &mut App, tracker: IssueTracker, done: impl FnOnce(&mut App, Refused, &mut Tx) + Send + 'static) {
    drive(app, |flow| flow.recheck(tracker, told(done)));
}
