//! For `ui-issues` (`useIssueSearch.ts`, `useIssues.ts`'s cache): the issues a
//! `#` finds.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use dray_core::issues::Issue;
use serde::Deserialize;
use ui_base::{App, json};

use crate::{Composer, Held, later, round};

const LIMIT: usize = 25;
/// Issues a page asks for, which the issues page shares a cache with.
const PAGE: usize = 100;
const DEBOUNCE: Duration = Duration::from_millis(200);
const FRESH: Duration = Duration::from_secs(60);

/// What is being looked for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Query {
    pub text: String,
    pub tracker: String,
    pub scope: String,
    /// GitHub's repository. `None` elsewhere, and where GitHub has none.
    pub repo: Option<String>,
}

/// One composer's search.
#[derive(Default)]
pub struct Search {
    pub rows: Vec<Issue>,
    pub loading: bool,
    showing: bool,
    asked: Option<Asked>,
    round: u64,
}

/// `Err` while the repository is still being asked for.
type Asked = Result<Query, String>;

#[derive(Default)]
pub struct Cache(HashMap<Query, (Vec<Issue>, Instant)>);

#[derive(Deserialize)]
struct Page {
    issues: Vec<Issue>,
}

/// Points `at`'s search at `query`: `None` stops it, `Err` waits on a
/// repository. Asking for what is already asked does nothing.
pub fn search(app: &mut App, at: &Composer, query: Option<Asked>) {
    let held = app.part_mut::<Held>();
    let search = &mut held.typed(at).issues;
    if search.asked == query {
        return;
    }
    let source = |q: &Option<Asked>| match q {
        Some(Ok(q)) => Some((q.tracker.clone(), q.repo.clone())),
        _ => None,
    };
    if source(&search.asked) != source(&query) {
        search.rows.clear();
        search.showing = false;
    }
    search.asked = query.clone();
    let round = round();
    search.round = round;
    let query = match query {
        Some(Ok(query)) if query.tracker != "github" || query.repo.is_some() => query,
        other => {
            search.loading = matches!(other, Some(Err(_)));
            return;
        }
    };

    let exact = held.issues.0.get(&query);
    let fresh = exact.is_some_and(|(_, at)| at.elapsed() < FRESH);
    let bare = Query {
        text: String::new(),
        ..query.clone()
    };
    let narrowed = || Some(filter(&held.issues.0.get(&bare)?.0, &query.text));
    let painted = exact.map(|(rows, _)| rows.clone()).or_else(narrowed);
    let search = &mut held.typed(at).issues;
    if let Some(mut rows) = painted {
        rows.truncate(LIMIT);
        search.rows = rows;
        search.showing = true;
    }
    search.loading = !fresh;
    if fresh {
        return;
    }
    let (wait, at) = (search.showing, at.clone());
    if wait {
        later(app, DEBOUNCE, move |app, _| ask(app, at, query, round));
    } else {
        ask(app, at, query, round);
    }
}

fn ask(app: &mut App, at: Composer, query: Query, round: u64) {
    if app.part_mut::<Held>().typed(&at).issues.round != round {
        return;
    }
    let asked = json!({
        "tracker": query.tracker, "text": Some(&query.text).filter(|t| !t.is_empty()), "scope": query.scope,
        "teamId": query.repo, "projectId": null, "label": null, "issueType": null, "settled": false,
    });
    let args = json!({ "query": asked, "after": null, "limit": PAGE });
    app.call("list_issues_page", args, move |app, reply, _| {
        let held = app.part_mut::<Held>();
        let page = reply.map(serde_json::from_value::<Page>);
        if let Ok(Ok(page)) = &page {
            held.issues.0.insert(query, (page.issues.clone(), Instant::now()));
        }
        let search = &mut held.typed(&at).issues;
        if search.round != round {
            return;
        }
        search.loading = false;
        match page {
            Ok(Ok(page)) => {
                search.rows = page.issues;
                search.rows.truncate(LIMIT);
                search.showing = true;
            }
            Ok(Err(e)) => log::warn!("the issues found: {e}"),
            Err(e) => log::warn!("could not search issues: {}", ui_base::error_text(&e)),
        }
    });
}

fn filter(issues: &[Issue], query: &str) -> Vec<Issue> {
    let needle = query.trim().to_lowercase();
    let holds = |text: &str| text.to_lowercase().contains(&needle);
    let found = issues.iter().filter(|i| holds(&i.identifier) || holds(&i.title));
    found.cloned().collect()
}

/// What an empty list says.
pub fn empty_note(query: &Query) -> &'static str {
    let github = query.tracker == "github";
    if github && query.repo.is_none() {
        "No GitHub repository here."
    } else if !query.text.trim().is_empty() {
        "No issue matches that."
    } else if github {
        "No open issues in this repository."
    } else if query.scope == "assigned" {
        "Nothing assigned to you."
    } else {
        "No open issues."
    }
}

impl Search {
    /// What it says in place of rows, once it has an answer.
    pub fn note(&self) -> Option<&'static str> {
        match &self.asked {
            Some(Ok(query)) if !self.loading && self.rows.is_empty() => Some(empty_note(query)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_on_the_identifier_and_the_title_in_any_case() {
        let issue = |id: &str, title: &str| -> Issue {
            let state = json!({ "id": "s", "name": "Todo", "kind": "unstarted", "color": "" });
            let issue = json!({
                "tracker": "linear", "id": id, "identifier": id, "title": title, "url": "", "priority": "none",
                "state": state, "assignee": null, "labels": [], "team": null, "project": null, "updatedAt": "",
            });
            serde_json::from_value(issue).unwrap()
        };
        let rows = [
            issue("DRA-53", "Add issue tracker integration"),
            issue("DRA-9", "Worktree cleanup"),
        ];
        let found = |q| -> Vec<_> { filter(&rows, q).into_iter().map(|i| i.identifier).collect() };
        assert_eq!(found("dra-5"), ["DRA-53"]);
        assert_eq!(found("cleanup"), ["DRA-9"]);
        assert_eq!(found("  "), ["DRA-53", "DRA-9"]);
        assert!(found("zzz").is_empty());
    }
}
