//! Reading an issue list a page at a time (`lib/issuePages.ts`).

use std::cmp::Reverse;
use std::collections::HashSet;

use dray_core::issues::IssueTracker;
use serde_json::json;
use ui_base::store::time::millis;

use crate::flow::{Flow, Then};
use crate::model::{IssuePage, IssueQuery, IssueUnavailable, Row, Tail, as_unavailable, plain_list, read};
use crate::server::lacks;

/// How many rows one page asks for: the most every tracker takes.
pub const ISSUE_PAGE: usize = 100;

pub(crate) type PageRead = Result<IssuePage, IssueUnavailable>;

/// `more` joined onto `held`, one row per issue, in the order one long read
/// would have answered.
///
/// Linear orders each page by priority, and one GitLab page can hold several
/// hosts, so both are put back in order over the whole list.
pub(crate) fn join_pages(held: &[Row], more: Vec<Row>, query: &IssueQuery) -> Vec<Row> {
    let seen: HashSet<&str> = held.iter().map(|i| i.identifier.as_str()).collect();
    // An issue filed between two reads moves the rest down a row.
    let fresh = more.into_iter().filter(|i| !seen.contains(i.identifier.as_str()));
    let mut rows: Vec<Row> = held.iter().cloned().chain(fresh).collect();
    match query.tracker {
        IssueTracker::Linear if !query.settled => rows.sort_by_key(|i| i.priority),
        IssueTracker::Gitlab => rows.sort_by_key(|i| Reverse(millis(&i.created_at))),
        _ => {}
    }
    rows
}

impl Flow<'_> {
    /// One page from `after`, or the first.
    fn read_page(&mut self, query: IssueQuery, after: Option<String>, done: Then<PageRead>) {
        let args = json!({ "query": query, "after": after, "limit": ISSUE_PAGE });
        self.call("list_issues_page", args, move |flow, reply| match reply {
            // The server is an older build until it goes idle and restarts itself.
            Err(e) if after.is_none() && lacks(&e) => {
                let args = json!({ "query": query, "limit": ISSUE_PAGE });
                flow.call("list_issues", args, move |flow, reply| {
                    done(flow, reply.map_err(|e| as_unavailable(&e)).and_then(plain_list));
                });
            }
            reply => done(flow, reply.map_err(|e| as_unavailable(&e)).and_then(read)),
        });
    }

    /// `query`'s list from its start, `depth` rows deep: one the reader has
    /// loaded further down is read back as long as it was.
    pub fn read_issues(&mut self, query: IssueQuery, depth: usize, done: Then<PageRead>) {
        self.read_page(
            query.clone(),
            None,
            Box::new(move |flow, page| flow.read_on(query, depth, page, done)),
        );
    }

    fn read_on(&mut self, query: IssueQuery, depth: usize, page: PageRead, done: Then<PageRead>) {
        match page {
            Ok(page) if page.tail.next.is_some() && page.issues.len() < depth => self.read_more(
                query.clone(),
                page,
                Box::new(move |flow, page| flow.read_on(query, depth, page, done)),
            ),
            page => done(self, page),
        }
    }

    /// `held` with its next page joined on.
    pub fn read_more(&mut self, query: IssueQuery, held: IssuePage, done: Then<PageRead>) {
        let (after, asked) = (held.tail.next.clone(), query.clone());
        let land = move |flow: &mut Flow, page: PageRead| {
            let joined = page.map(|page| {
                let mut missing = Vec::new();
                for name in held.tail.missing.into_iter().chain(page.tail.missing) {
                    if !missing.contains(&name) {
                        missing.push(name);
                    }
                }
                IssuePage {
                    issues: join_pages(&held.issues, page.issues, &query),
                    tail: Tail {
                        next: page.tail.next,
                        missing,
                    },
                }
            });
            done(flow, joined);
        };
        self.read_page(asked, after, Box::new(land));
    }
}
