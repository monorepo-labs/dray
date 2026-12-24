//! The composer's `#` issue search (`hooks/useIssueSearch.ts`).

use dray_core::issues::{IssueScope, IssueTracker};
use serde_json::json;

use crate::Issues;
use crate::flow::Flow;
use crate::issue::filter_issues;
use crate::model::{IssueQuery, IssueUnavailable, Row};
use crate::pages::ISSUE_PAGE;

/// How deep the menu goes. A display depth alone: the read asks for a whole
/// page, since a shorter one would be filed under the key the page paints from.
const LIMIT: usize = 25;

/// Every key that reaches the network is one the reader waits on.
const DEBOUNCE_MS: u64 = 200;

/// Which GitHub repository the menu reads. A number is only addressable in one.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RepoOf {
    /// This folder's own.
    Folder(String),
    /// A bot's pick, its folder having no remote. `None` while it is being read.
    Picked(Option<Option<String>>),
    #[default]
    Nowhere,
}

/// What the menu is asked. `text` is `None` while the caret is in no tag.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchFor {
    pub text: Option<String>,
    pub tracker: IssueTracker,
    pub repo: RepoOf,
}

/// `Some(None)` where there is no repository, `None` while that is being asked.
type Repo = Option<Option<String>>;

#[derive(Default)]
pub struct Search {
    asked: SearchFor,
    issues: Vec<Row>,
    loading: bool,
    /// Something is on screen to protect. A first read has nothing to wait for.
    showing: bool,
    mine: bool,
    /// Which tracker and repository the rows came from.
    source: (IssueTracker, Option<String>),
    repo: Repo,
    run: u64,
    deps: Option<(Option<String>, IssueTracker, Repo)>,
}

impl Search {
    /// The matches, best first.
    pub fn issues(&self) -> &[Row] {
        &self.issues
    }

    /// Placeholder rows stand while this is so and nothing is held to paint.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// What an empty menu says, in terms of why. An empty answer is a sentence,
    /// never a closed menu, or a tracker with nothing to list reads as `#` broken.
    pub fn empty_note(&self) -> Option<&'static str> {
        let text = self.asked.text.as_deref()?;
        if self.loading || !self.issues.is_empty() {
            return None;
        }
        let github = self.asked.tracker == IssueTracker::Github;
        Some(if github && self.repo == Some(None) {
            "No GitHub repository here."
        } else if !text.trim().is_empty() {
            "No issue matches that."
        } else if github {
            "No open issues in this repository."
        } else if self.mine {
            "Nothing assigned to you."
        } else {
            "No open issues."
        })
    }

    fn clear(&mut self) {
        self.issues.clear();
        self.showing = false;
    }
}

impl Issues {
    /// `owner/repo` of a folder: `Some(None)` where it has no GitHub remote,
    /// `None` until [`crate::ask_github_repo`]'s answer lands. A remote doesn't
    /// move while the app runs, so each is asked once.
    pub fn github_repo(&self, folder: &str) -> Option<Option<&str>> {
        self.repos.get(folder).map(Option::as_deref)
    }
}

impl Flow<'_> {
    pub fn ask_github_repo(&mut self, folder: &str) {
        if self.data.repos.contains_key(folder) || !self.data.repos_out.insert(folder.into()) {
            return;
        }
        let folder = folder.to_string();
        self.call("github_repo", json!({ "cwd": folder }), move |flow, reply| {
            let repo = reply.ok().and_then(|v| v.as_str().map(str::to_string));
            flow.data.repos_out.remove(&folder);
            flow.data.repos.insert(folder, repo);
        });
    }

    pub fn search(&mut self, asked: SearchFor) {
        self.data.search.asked = asked;
    }

    /// The menu's question: the assigned and unfinished list, which is the
    /// page's own resting one, so the two share answers. GitHub's is one
    /// repository already, where few people assign themselves anything.
    fn search_query(&self, tracker: IssueTracker, text: &str, repo: Option<String>) -> IssueQuery {
        IssueQuery {
            tracker,
            text: Some(text.to_string()).filter(|t| !t.is_empty()),
            scope: match tracker {
                IssueTracker::Github => IssueScope::All,
                IssueTracker::Plugin(_) => self.data.plugins.first_scope(tracker),
                _ => IssueScope::Assigned,
            },
            team_id: repo.filter(|_| tracker == IssueTracker::Github),
            ..IssueQuery::default()
        }
    }

    pub(crate) fn catch_up_search(&mut self) {
        let mut search = std::mem::take(&mut self.data.search);
        let asked = search.asked.clone();
        let github = asked.tracker == IssueTracker::Github;
        let repo: Repo = match &asked.repo {
            _ if !github => Some(None),
            RepoOf::Nowhere => Some(None),
            RepoOf::Picked(repo) => repo.clone(),
            RepoOf::Folder(folder) => {
                self.ask_github_repo(folder);
                self.data.repos.get(folder).cloned()
            }
        };
        let slug = repo.clone().flatten().filter(|r| !r.is_empty());

        // Rows outlive a key, so the list doesn't blank mid-word. They must not
        // outlive a change of tracker or repository.
        let source = (asked.tracker, slug.clone());
        if search.source != source {
            search.source = source;
            search.clear();
        }
        search.mine = self.search_query(asked.tracker, "", None).scope == IssueScope::Assigned;
        search.repo = repo.clone();

        let deps = (asked.text.clone(), asked.tracker, repo);
        if search.deps.as_ref() != Some(&deps) {
            search.run = self.data.tick();
            self.read_search(&mut search, &asked, deps.2.is_none(), slug);
            search.deps = Some(deps);
        }
        self.data.search = search;
    }

    fn read_search(&mut self, search: &mut Search, asked: &SearchFor, asking: bool, slug: Option<String>) {
        let Some(text) = &asked.text else {
            search.clear();
            search.loading = false;
            return;
        };
        // A missing repository would have the read list everybody's.
        if asked.tracker == IssueTracker::Github && slug.is_none() {
            search.clear();
            search.loading = asking;
            return;
        }
        let query = self.search_query(asked.tracker, text, slug.clone());
        let reading = self.data.generation;
        // What can be painted with no network: this question asked before, else
        // the whole list narrowed here.
        let exact = self.data.cached(&query, self.now);
        let base = || {
            let whole = self.search_query(asked.tracker, "", slug);
            self.data.cached(&whole, self.now).filter(|_| !text.is_empty())
        };
        let painted = match &exact {
            Some((rows, _)) => Some(rows.clone()),
            None => base().map(|(rows, _)| filter_issues(&rows, text)),
        };
        if let Some(mut rows) = painted {
            rows.truncate(LIMIT);
            search.issues = rows;
            search.showing = true;
        }
        let (rows, fresh) = exact.map_or((0, false), |(rows, fresh)| (rows.len(), fresh));
        // The one path that ends a cancelled read's placeholder rows.
        search.loading = !fresh;
        if fresh {
            return;
        }
        // As deep as the page has read it, or its list is cut back to one page.
        let (run, depth) = (search.run, rows.max(ISSUE_PAGE));
        if search.showing {
            self.wait(DEBOUNCE_MS, move |flow| {
                if flow.data.search.run == run {
                    ask(flow, run, query, depth, reading);
                }
            });
        } else {
            ask(self, run, query, depth, reading);
        }
    }
}

fn ask(flow: &mut Flow, run: u64, query: IssueQuery, depth: usize, reading: u64) {
    let key = query.key();
    let land = move |flow: &mut Flow, page: Result<crate::model::IssuePage, IssueUnavailable>| {
        // Kept whether or not a menu still waits: it is as true for the next `#`.
        if let Ok(page) = &page {
            flow.data.remember(&key, page.clone(), reading, flow.now);
        }
        let search = &mut flow.data.search;
        if search.run != run {
            return;
        }
        match page {
            Ok(mut page) => {
                page.issues.truncate(LIMIT);
                search.issues = page.issues;
                search.showing = true;
            }
            // The list stays: a menu is not where "Linear is down" belongs.
            Err(e) => log::warn!("issue search: {e:?}"),
        }
        search.loading = false;
    };
    flow.read_issues(query, depth, Box::new(land));
}
