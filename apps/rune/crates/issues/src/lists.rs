//! The issues page's lists, its filters, and the answers kept behind them
//! (`hooks/useIssues.ts`).

use std::sync::Arc;

use dray_core::issues::{IssueLabel, IssueScope, IssueState, IssueTracker};
use serde_json::json;

use crate::Issues;
use crate::flow::Flow;
use crate::issue::is_settled;
use crate::model::{IssueFilters, IssueGroup, IssuePage, IssueQuery, IssueUnavailable, Row, Tail, read, tracker_id};
use crate::pages::ISSUE_PAGE;
use crate::plugins::{is_plugin, open_or_closed};
use crate::tracker::{self, OnIssues};
use crate::writes::{Pick, with_picks};

/// How long an answer counts as fresh: leaving the page to start work and
/// coming back paints with no round trip.
pub(crate) const FRESH_MS: i64 = 60_000;

/// Small: a reader works through two or three filter combinations, not twenty.
const MAX_LISTS: usize = 12;

/// Longer than the composer's 200ms: a search box gets a whole phrase typed
/// before the answer is wanted.
pub(crate) const SEARCH_DEBOUNCE_MS: u64 = 300;

/// One list as the tracker last answered it.
pub(crate) struct Held {
    pub query: IssueQuery,
    pub page: IssuePage,
    /// When it was read. `None` once something has made it stale.
    pub at: Option<i64>,
}

pub(crate) fn fresh(at: Option<i64>, now: i64) -> bool {
    at.is_some_and(|at| now - at < FRESH_MS)
}

/// A list with the picks laid over it. A row whose new status belongs to the
/// other half leaves, or Done would stand among the open groups until the re-read.
pub(crate) fn list_with_picks(rows: &[Row], picks: &[Pick], settled: bool) -> Vec<Row> {
    rows.iter()
        .filter_map(|row| match with_picks(row, picks) {
            None => Some(row.clone()),
            Some(moved) => (is_settled(moved.state.kind) == settled).then(|| Arc::new(moved)),
        })
        .collect()
}

impl Issues {
    pub(crate) fn held(&self, key: &IssueQuery) -> Option<&Held> {
        self.lists.iter().find(|h| h.query == *key)
    }

    /// Files a read that began under `reading`. One from before the connection
    /// changed is refused: its stamp would call the old account's answer current.
    pub(crate) fn remember(&mut self, key: &IssueQuery, page: IssuePage, reading: u64, now: i64) {
        if reading != self.generation {
            return;
        }
        let at = Some(now);
        match self.lists.iter_mut().find(|h| h.query == *key) {
            Some(held) => (held.page, held.at) = (page, at),
            None => self.lists.push(Held {
                query: key.clone(),
                page,
                at,
            }),
        }
        let over = self.lists.len().saturating_sub(MAX_LISTS);
        self.lists.drain(..over);
    }

    /// This cache's answer for `query`, and whether it is still fresh.
    pub(crate) fn cached(&self, query: &IssueQuery, now: i64) -> Option<(Vec<Row>, bool)> {
        let held = self.held(&query.key())?;
        let rows = list_with_picks(&held.page.issues, &self.picks, query.settled);
        Some((rows, fresh(held.at, now)))
    }

    /// The address of any issue held from `tracker`: the one way to know where
    /// a plugin's site is.
    pub fn held_url(&self, tracker: IssueTracker) -> Option<&str> {
        let mut of = self.lists.iter().filter(|h| h.query.tracker == tracker);
        of.find_map(|h| Some(h.page.issues.first()?.url.as_str()).filter(|u| !u.is_empty()))
    }

    fn list_mut(&mut self, half: Half) -> Option<&mut List> {
        let page = self.page.as_mut()?;
        Some(match half {
            Half::Open => &mut page.open,
            Half::Settled => &mut page.settled,
        })
    }

    /// The list, while the read `run` is still the one it waits on.
    fn waiting(&mut self, half: Half, run: u64) -> Option<&mut List> {
        self.list_mut(half).filter(|l| l.run == run)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Half {
    Open,
    Settled,
}

/// What a list was last read for. Any of it moving reads again.
#[derive(Clone, PartialEq)]
struct ListDeps {
    enabled: bool,
    query: u64,
    refresh: u64,
    connection: u64,
}

/// One list as the page shows it.
#[derive(Default)]
pub struct List {
    held: Vec<Row>,
    /// `held` with the picks laid over it.
    shown: Vec<Row>,
    tail: Tail,
    enabled: bool,
    loading: bool,
    answered: bool,
    unavailable: Option<IssueUnavailable>,
    loading_more: bool,
    more_failed: Option<IssueUnavailable>,
    /// How far down it has been read, kept past a forgotten cache: a status
    /// write reads every list again, and a reader four pages down keeps them.
    depth: (IssueQuery, usize),
    /// Moved by every read from the top, so a page asked for before one is dropped.
    reads: u64,
    /// The read it waits on. Any other is too late.
    run: u64,
    tracker: IssueTracker,
    seen: u64,
    deps: Option<ListDeps>,
}

impl List {
    pub fn issues(&self) -> &[Row] {
        &self.shown
    }

    /// A list switched off mid-read never hears it end.
    pub fn loading(&self) -> bool {
        self.enabled && self.loading
    }

    /// Whether it has ever answered, which no rows can't say.
    pub fn loaded(&self) -> bool {
        self.answered
    }

    /// Why the last read failed. The rows stay.
    pub fn unavailable(&self) -> Option<&IssueUnavailable> {
        self.unavailable.as_ref()
    }

    /// Whether there are rows past these.
    pub fn more(&self) -> bool {
        self.tail.next.is_some()
    }

    /// Why part of the list isn't here.
    pub fn missing(&self) -> &[String] {
        &self.tail.missing
    }

    pub fn loading_more(&self) -> bool {
        self.loading_more
    }

    /// Why the next page didn't come, said where it would have been.
    pub fn more_failed(&self) -> Option<&IssueUnavailable> {
        self.more_failed.as_ref()
    }

    fn open(data: &Issues, query: &IssueQuery) -> List {
        let key = query.key();
        let held = data.held(&key).map(|h| h.page.clone());
        let answered = held.is_some();
        let page = held.unwrap_or_default();
        List {
            depth: (key, page.issues.len()),
            held: page.issues,
            tail: page.tail,
            answered,
            tracker: query.tracker,
            seen: data.generation,
            ..List::default()
        }
    }

    fn show(&mut self, key: &IssueQuery, page: IssuePage) {
        self.depth = (key.clone(), page.issues.len());
        self.held = page.issues;
        self.tail = page.tail;
        self.unavailable = None;
    }

    /// A pick that landed, for rows kept up from before a filter changed: no
    /// cache holds them.
    pub(crate) fn landed(&mut self, picks: &[Pick], settled: bool) {
        self.held = list_with_picks(&self.held, picks, settled);
    }

    fn catch_up(&mut self, flow: &mut Flow, half: Half, query: &IssueQuery, deps: ListDeps) {
        let key = query.key();
        let connection = deps.connection;
        // A write that settles drops its pick as it moves the connection, so its
        // rows come from the cache in the same step.
        if self.seen != connection {
            self.seen = connection;
            if let Some(held) = flow.data.held(&key) {
                self.held = held.page.issues.clone();
            }
        }
        // Rows outlive a change of question, so typing doesn't blank the list.
        // A change of tracker is the one where they are another workspace's.
        if self.tracker != query.tracker {
            self.tracker = query.tracker;
            let held = flow.data.held(&key).map(|h| h.page.clone());
            self.answered = held.is_some();
            let page = held.unwrap_or_default();
            (self.held, self.tail) = (page.issues, page.tail);
            self.unavailable = None;
        }
        self.enabled = deps.enabled;
        if self.deps.as_ref() != Some(&deps) {
            self.deps = Some(deps);
            self.run = flow.data.tick();
            if self.enabled {
                self.read(flow, half, query, key);
            }
        }
    }

    fn read(&mut self, flow: &mut Flow, half: Half, query: &IssueQuery, key: IssueQuery) {
        let moved = self.depth.0 != key;
        // A page still out for the last list is not this one's, nor is its failure.
        if moved {
            self.reads = flow.data.tick();
            self.loading_more = false;
            self.more_failed = None;
        }
        match flow.data.held(&key).map(|h| (h.page.clone(), fresh(h.at, flow.now))) {
            Some((page, fresh)) => {
                self.show(&key, page);
                self.answered = true;
                if fresh {
                    // The one path that ends it with no read finished: a cancelled one never does.
                    self.loading = false;
                    return;
                }
            }
            // Another question's cursor goes on from nowhere in this one.
            None if moved => self.tail = Tail::default(),
            None => {}
        }

        self.loading = true;
        self.loading_more = false;
        self.more_failed = None;
        self.reads = flow.data.tick();
        let rows = if self.depth.0 == key { self.depth.1 } else { 0 };
        let depth = rows.max(ISSUE_PAGE);
        // Taken before the request goes out: that is the whole of the guard.
        let reading = flow.data.generation;
        let (run, query) = (self.run, query.clone());
        // Typing is a run of keys, so it is spaced out. A chip or a refresh is one act.
        if query.typed() {
            flow.wait(SEARCH_DEBOUNCE_MS, move |flow| {
                if flow.data.waiting(half, run).is_some() {
                    ask(flow, half, run, query, depth, reading);
                }
            });
        } else {
            ask(flow, half, run, query, depth, reading);
        }
    }
}

fn ask(flow: &mut Flow, half: Half, run: u64, query: IssueQuery, depth: usize, reading: u64) {
    let (key, tracker) = (query.key(), query.tracker);
    let land = move |flow: &mut Flow, page: Result<IssuePage, IssueUnavailable>| {
        if flow.data.waiting(half, run).is_none() {
            return;
        }
        match &page {
            Ok(page) => {
                flow.data.remember(&key, page.clone(), reading, flow.now);
                flow.data.set_refused(tracker, false);
            }
            Err(IssueUnavailable::Unauthorized) => flow.data.set_refused(tracker, true),
            Err(_) => {}
        }
        let Some(list) = flow.data.waiting(half, run) else {
            return;
        };
        match page {
            Ok(page) => list.show(&key, page),
            // The rows stay: a failed refresh leaves what the reader was reading.
            Err(e) => list.unavailable = Some(e),
        }
        list.loading = false;
        list.answered = true;
    };
    flow.read_issues(query, depth, Box::new(land));
}

/// The issues page: its lists, its filters, and the state of the read.
pub struct Page {
    /// Tells this page from the one opened after it.
    id: u64,
    /// On screen. A hidden page does not read.
    pub(crate) active: bool,
    tracker: IssueTracker,
    query: IssueQuery,
    /// Moves whenever the query is set, to the same thing or not.
    asked: u64,
    filters: Option<IssueFilters>,
    /// Which repository `filters` describes: labels belong to one.
    filters_repo: Option<String>,
    filters_deps: Option<FilterDeps>,
    filters_run: u64,
    refresh: u64,
    /// Somebody has opened a finished group. Sticky while the page lives.
    want_settled: bool,
    pub(crate) open: List,
    pub(crate) settled: List,
}

#[derive(Clone, PartialEq)]
struct FilterDeps {
    active: bool,
    held: bool,
    stale: bool,
    repo: Option<String>,
    refresh: u64,
    connection: u64,
    tracker: IssueTracker,
}

/// What the page's menus offer. Labels and types stay empty while another
/// repository's are still held: a pick made from those would narrow by a name
/// the new list has never heard of.
#[derive(Clone, Copy)]
pub struct Offered<'a> {
    pub teams: &'a [IssueGroup],
    pub projects: &'a [IssueGroup],
    pub labels: &'a [IssueLabel],
    pub issue_types: &'a [IssueLabel],
    all: &'a IssueFilters,
}

impl<'a> Offered<'a> {
    /// The statuses `team` works by, for a row's status menu.
    pub fn states(&self, team: Option<&str>) -> &'a [IssueState] {
        team.and_then(|t| self.all.team_states.get(t))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

impl Page {
    pub fn query(&self) -> &IssueQuery {
        &self.query
    }

    pub fn tracker(&self) -> IssueTracker {
        self.tracker
    }

    /// The list on screen: open work, or whichever half GitHub's switch picks.
    pub fn list(&self) -> &List {
        &self.open
    }

    /// Finished work, read once [`crate::want_settled`] asks for it.
    pub fn settled(&self) -> &List {
        &self.settled
    }

    /// Either list being read, which is what the refresh button spins on.
    pub fn loading(&self) -> bool {
        self.open.loading() || self.settled.loading()
    }

    /// `None` until the first read lands.
    pub fn filters(&self) -> Option<Offered<'_>> {
        let all = self.filters.as_ref()?;
        let own = !self.stale_filters();
        let labels = |l: &'_ Vec<IssueLabel>| if own { l.len() } else { 0 };
        Some(Offered {
            teams: &all.teams,
            projects: &all.projects,
            labels: &all.labels[..labels(&all.labels)],
            issue_types: &all.issue_types[..labels(&all.issue_types)],
            all,
        })
    }

    fn wanted_repo(&self) -> Option<&String> {
        if open_or_closed(self.tracker) {
            self.query.team_id.as_ref()
        } else if is_plugin(self.tracker) {
            // A plugin's labels and statuses can be one project's own.
            self.query.project_id.as_ref()
        } else {
            None
        }
    }

    fn stale_filters(&self) -> bool {
        self.filters.is_some() && self.filters_repo.as_ref() != self.wanted_repo()
    }

    fn settled_query(&self) -> IssueQuery {
        IssueQuery {
            settled: true,
            ..self.query.clone()
        }
    }

    fn open(flow: &mut Flow, tracker: IssueTracker) -> Page {
        let kept = flow.data.kept_query.clone().filter(|q| q.tracker == tracker);
        let query = kept.unwrap_or_else(|| flow.default_query(tracker));
        let settled = IssueQuery {
            settled: true,
            ..query.clone()
        };
        Page {
            id: flow.data.tick(),
            active: false,
            tracker,
            asked: 0,
            filters: None,
            filters_repo: query.team_id.clone(),
            filters_deps: None,
            filters_run: 0,
            refresh: 0,
            want_settled: false,
            open: List::open(flow.data, &query),
            settled: List::open(flow.data, &settled),
            query,
        }
    }
}

impl Flow<'_> {
    /// The resting question for a tracker: what this person is meant to be
    /// working on, or whatever involves them where no repository is picked (#2048).
    fn default_query(&self, tracker: IssueTracker) -> IssueQuery {
        let github = tracker == IssueTracker::Github;
        let repo = tracker::issue_repo(self.prefs).filter(|_| github);
        IssueQuery {
            tracker,
            scope: match tracker {
                IssueTracker::Plugin(_) => self.data.plugins.first_scope(tracker),
                IssueTracker::Github if repo.is_none() => IssueScope::Involved,
                _ => IssueScope::Assigned,
            },
            team_id: repo.map(str::to_string),
            ..IssueQuery::default()
        }
    }

    /// The page's tracker, and its row where one is on Issues.
    pub fn page_tracker(&self) -> (IssueTracker, Option<OnIssues>) {
        let pick = tracker::issue_tracker(self.prefs, &self.data.plugins);
        let rows = tracker::trackers_on_issues(self.data.trackers.view());
        let here = tracker::tracker_on_page(pick, &rows).cloned();
        (here.as_ref().map_or(pick, |h| h.id), here)
    }

    pub fn show_page(&mut self, active: bool) {
        if self.data.page.is_none() {
            let (tracker, _) = self.page_tracker();
            self.data.page = Some(Page::open(self, tracker));
        }
        if let Some(page) = &mut self.data.page {
            page.active = active;
        }
    }

    /// `teamId` under GitHub *is* the repository, and the page is opened far
    /// more often than it is filtered, so that pick is stored.
    pub fn set_query(&mut self, query: IssueQuery) {
        if query.tracker == IssueTracker::Github {
            tracker::set_issue_repo(self.prefs, query.team_id.as_deref());
        }
        self.data.kept_query = Some(query.clone());
        if let Some(page) = &mut self.data.page {
            page.query = query;
            page.asked += 1;
        }
    }

    pub fn want_settled(&mut self) {
        if let Some(page) = &mut self.data.page {
            page.want_settled = true;
        }
    }

    pub fn refresh_page(&mut self) {
        // Kept while a write is out: it settles into the rows held here.
        if self.data.writing() {
            self.data.stale();
        } else {
            self.data.forget();
        }
        if let Some(page) = &mut self.data.page {
            page.filters = None;
            page.refresh += 1;
        }
    }

    pub(crate) fn catch_up_page(&mut self) {
        let Some(mut page) = self.data.page.take() else { return };
        let (tracker, here) = self.page_tracker();
        let signed_out = here.as_ref().is_some_and(|h| h.account.is_none() && !h.reading);
        let active = page.active && here.is_some() && !signed_out;

        // Another tracker is another workspace, so the narrowing and the
        // options it was built from stop meaning anything.
        page.tracker = tracker;
        if page.query.tracker != tracker {
            page.query = self.default_query(tracker);
            page.asked += 1;
            page.filters = None;
        }

        let deps = |enabled| ListDeps {
            enabled,
            query: page.asked,
            refresh: page.refresh,
            connection: self.data.generation,
        };
        let open = deps(active);
        // Never GitHub's or GitLab's, whose finished work is the switch's other half.
        let settled = deps(active && page.want_settled && !open_or_closed(tracker));
        page.open.catch_up(self, Half::Open, &page.query, open);
        let query = page.settled_query();
        page.settled.catch_up(self, Half::Settled, &query, settled);
        self.catch_up_filters(&mut page, active);

        page.open.shown = list_with_picks(&page.open.held, &self.data.picks, page.query.settled);
        page.settled.shown = list_with_picks(&page.settled.held, &self.data.picks, true);
        self.data.page = Some(page);
    }

    fn catch_up_filters(&mut self, page: &mut Page, active: bool) {
        let deps = FilterDeps {
            active,
            held: page.filters.is_some(),
            stale: page.stale_filters(),
            repo: page.wanted_repo().cloned(),
            refresh: page.refresh,
            connection: self.data.generation,
            tracker: page.tracker,
        };
        if page.filters_deps.as_ref() == Some(&deps) {
            return;
        }
        let wanted = active && (!deps.held || deps.stale);
        let (repo, tracker) = (deps.repo.clone(), tracker_id(deps.tracker));
        page.filters_deps = Some(deps);
        page.filters_run = self.data.tick();
        if !wanted {
            return;
        }
        let run = page.filters_run;
        let args = json!({ "tracker": tracker, "repo": repo });
        self.call("list_issue_filters", args, move |flow, reply| {
            let page = flow.data.page.as_mut().filter(|p| p.filters_run == run);
            let Some(page) = page else { return };
            // Silent on a failure: the row offers less, and the list above has
            // already said what went wrong.
            if let Some(filters) = reply.ok().and_then(|v| read(v).ok()) {
                page.filters = Some(filters);
                page.filters_repo = repo;
            }
        });
    }

    /// Reads the next page onto the end. A failure leaves the list and its
    /// cursor alone, so asking again asks for the same page.
    pub fn load_more(&mut self, settled: bool) {
        let half = if settled { Half::Settled } else { Half::Open };
        let Some(page) = &self.data.page else { return };
        let mine = page.id;
        let query = if settled {
            page.settled_query()
        } else {
            page.query.clone()
        };
        let reading = self.data.generation;
        let Some(list) = self.data.list_mut(half) else { return };
        if list.loading || list.loading_more || list.tail.next.is_none() {
            return;
        }
        list.loading_more = true;
        list.more_failed = None;
        let held = IssuePage {
            issues: list.held.clone(),
            tail: list.tail.clone(),
        };
        let (reads, key) = (list.reads, query.key());
        let land = move |flow: &mut Flow, next: Result<IssuePage, IssueUnavailable>| {
            let now = flow.now;
            let current = |l: &&mut List| l.reads == reads && l.depth.0 == key;
            let here = flow.data.page.as_ref().is_some_and(|p| p.id == mine);
            if here && flow.data.list_mut(half).filter(current).is_none() {
                return;
            }
            // Kept though the page is gone: coming back finds both pages.
            if let Ok(next) = &next {
                flow.data.remember(&key, next.clone(), reading, now);
            }
            let Some(list) = flow.data.list_mut(half).filter(|_| here) else {
                return;
            };
            match next {
                Ok(next) => list.show(&key, next),
                Err(e) => list.more_failed = Some(e),
            }
            list.loading_more = false;
        };
        self.read_more(query, held, Box::new(land));
    }
}
