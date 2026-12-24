//! The writes: a status or priority, a comment, a new issue
//! (the rest of `hooks/useIssues.ts`).
//!
//! A pick is painted at once and laid over the answers while they are drawn,
//! never written into them: they hold only what the tracker said, so a read
//! landing mid-write can't take a pick off the screen, and one that fails has
//! the tracker's own answer to go back to.

use std::sync::Arc;

use dray_core::issues::{Issue, IssueDetail, IssueTracker};
use serde_json::json;
use ui_base::Action;

use crate::Issues;
use crate::flow::{Flow, Then};
use crate::lists::list_with_picks;
use crate::model::{IssueName, IssuePatch, IssueUnavailable, NewIssue, as_unavailable, issue_key, read, tracker_id};
use crate::plugins::{Plugins, is_plugin};

/// What a menu picked and the tracker has not yet confirmed on every read.
#[derive(Clone, Debug)]
pub(crate) struct Pick {
    id: u64,
    key: String,
    patch: IssuePatch,
    landed: bool,
    /// [`Issues::forget`]s before it: the account may be another by the time it lands.
    forgets: u64,
}

/// A write waiting its turn. The first of its issue's is the one that is out.
pub(crate) struct Waiting {
    key: String,
    pick: u64,
    issue: IssueName,
    patch: IssuePatch,
}

fn patch(issue: &mut Issue, patch: &IssuePatch) {
    if let Some(state) = &patch.state {
        issue.state = state.clone();
    }
    if let Some(priority) = patch.priority {
        issue.priority = priority;
    }
}

/// `issue` with every pick made on it, or `None` where there is none. Matched
/// on the stable id: a team move can leave one issue held under two names.
pub(crate) fn with_picks(issue: &Issue, picks: &[Pick]) -> Option<Issue> {
    if picks.is_empty() {
        return None;
    }
    let key = issue_key(issue.tracker, &issue.id);
    let mut moved = None;
    for pick in picks.iter().filter(|p| p.key == key) {
        patch(moved.get_or_insert_with(|| issue.clone()), &pick.patch);
    }
    moved
}

pub(crate) fn with_picks_detail(detail: &IssueDetail, picks: &[Pick]) -> Option<IssueDetail> {
    let issue = with_picks(&detail.issue, picks)?;
    Some(IssueDetail {
        issue,
        ..detail.clone()
    })
}

impl Issues {
    /// Whether any write is out.
    pub(crate) fn writing(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Every answer dropped, lists and bodies alike: the connection changed,
    /// so nothing read before it says anything.
    pub(crate) fn forget(&mut self) {
        self.forgets += 1;
        self.lists.clear();
        self.details.clear();
        // What makes it stick: a read already out holds the generation it began
        // under, so its answer is refused.
        self.new_generation();
    }

    /// Every answer kept to paint from and read again. The new generation
    /// refuses any read already out, which may be from before the write.
    pub(crate) fn stale(&mut self) {
        self.lists.iter_mut().for_each(|h| h.at = None);
        self.details.iter_mut().for_each(|h| h.at = None);
        self.new_generation();
    }

    /// Takes an issue's picks off the screen once its last write has answered.
    /// What landed goes into the caches, so the old status doesn't show until the re-read.
    fn settle_picks(&mut self, key: &str) {
        let mine = self.picks.iter().filter(|p| p.key == key && p.landed);
        let landed: Vec<Pick> = mine.cloned().collect();
        for held in &mut self.details {
            if let Some(d) = with_picks_detail(&held.detail, &landed) {
                held.detail = Arc::new(d);
            }
        }
        for held in &mut self.lists {
            held.page.issues = list_with_picks(&held.page.issues, &landed, held.query.settled);
        }
        if let Some(page) = &mut self.page {
            let settled = page.query().settled;
            page.open.landed(&landed, settled);
            page.settled.landed(&landed, true);
        }
        self.picks.retain(|p| p.key != key);
        self.stale();
    }
}

impl Flow<'_> {
    /// Moves an issue's status or priority: painted first, sent second.
    ///
    /// One at a time for each issue, in the order they were picked. Sent
    /// together, the tracker decides which lands last, and it need not be the
    /// one picked last.
    pub fn update_issue(&mut self, issue: IssueName, patch: IssuePatch) {
        let key = issue.key();
        let id = self.data.tick();
        self.data.picks.push(Pick {
            id,
            key: key.clone(),
            patch: patch.clone(),
            landed: false,
            forgets: self.data.forgets,
        });
        let first = !self.data.queue.iter().any(|w| w.key == key);
        self.data.queue.push(Waiting {
            key: key.clone(),
            pick: id,
            issue,
            patch,
        });
        if first {
            self.send_next(key);
        }
    }

    fn send_next(&mut self, key: String) {
        let Some(next) = self.data.queue.iter().find(|w| w.key == key) else {
            return;
        };
        let (pick, issue) = (next.pick, next.issue.clone());
        let args = json!({
            "identifier": issue.identifier,
            "id": issue.id,
            "stateId": next.patch.state.as_ref().map(|s| &s.id),
            // `null` leaves it, where `"none"` is a level of its own.
            "priority": next.patch.priority,
        });
        let sent = self.now;
        self.call("update_issue", args, move |flow, reply| {
            match reply {
                // One that lands and can't be read back has still landed.
                Ok(next) => flow.pick_landed(pick, &key, &issue, sent, read(next).ok()),
                Err(e) => flow.pick_failed(pick, &key, &issue, as_unavailable(&e)),
            }
            flow.data.queue.retain(|w| w.pick != pick);
            flow.send_next(key);
        });
    }

    /// Whether the write that answered is its issue's last, and so the one that
    /// reads the lists again.
    fn settles(&self, key: &str) -> bool {
        self.data.queue.iter().filter(|w| w.key == key).count() == 1
    }

    fn pick_landed(&mut self, pick: u64, key: &str, issue: &IssueName, sent: i64, next: Option<IssueDetail>) {
        let mut forgets = None;
        for held in self.data.picks.iter_mut().filter(|p| p.id == pick) {
            held.landed = true;
            forgets = Some(held.forgets);
        }
        if !self.settles(key) {
            return;
        }
        // A body read since, a comment's say, is newer than the one this answer
        // carries, which would take that comment off the screen. One held with
        // no stamp is on its way to being read again.
        let newest = match self.data.detail(&issue.identifier) {
            None => true,
            Some(held) => held.at.is_some_and(|at| at <= sent),
        };
        self.data.settle_picks(key);
        if let Some(next) = next.filter(|_| newest && forgets == Some(self.data.forgets)) {
            // Under the name it was asked for by: the answer's own differs after a team move.
            let reading = self.data.generation;
            self.data
                .remember_detail(&issue.identifier, Arc::new(next), reading, self.now);
        }
    }

    fn pick_failed(&mut self, pick: u64, key: &str, issue: &IssueName, error: IssueUnavailable) {
        let at = self.data.picks.iter().position(|p| p.id == pick);
        let mine = at.map(|at| self.data.picks.remove(at));
        let replaced = mine.is_some_and(|mine| {
            self.data.picks[at.unwrap_or_default()..].iter().any(|later| {
                later.key == key
                    && (mine.patch.state.is_none() || later.patch.state.is_some())
                    && (mine.patch.priority.is_none() || later.patch.priority.is_some())
            })
        });
        // Read again even so: the server writes and then reads back, so a write
        // that landed can still answer with an error.
        if self.settles(key) {
            self.data.settle_picks(key);
        }
        // One naming a choice the reader has since replaced is noise.
        if replaced {
            return;
        }
        let why = self.data.plugins.error_text(&error, issue.tracker);
        let identifier = issue.identifier.clone();
        self.tell(move |app, tx| app.act(Action::IssueFailed { identifier, why }, tx));
    }

    /// Files an issue. Every list is read again: which of them it belongs to is
    /// the tracker's to say. Any answer means it was filed, one unreadable here too.
    pub fn create_issue(
        &mut self,
        tracker: IssueTracker,
        issue: &NewIssue,
        done: Then<Result<Option<Issue>, IssueUnavailable>>,
    ) {
        let args = json!({ "tracker": tracker_id(tracker), "issue": issue });
        self.call_issues("create_issue", args, move |flow, reply| {
            let made = match reply {
                Ok(made) => made,
                Err(e) => return done(flow, Err(as_unavailable(&e))),
            };
            flow.data.forget();
            let made = read(made).inspect_err(|e| log::warn!("a filed issue: {e:?}"));
            done(flow, Ok(made.ok()));
        });
    }

    /// Comments on an issue, then reads it again before answering, so the
    /// comment is on screen when its box clears. A failed re-read is not a failed comment.
    pub fn comment_issue(&mut self, issue: IssueName, body: &str, done: Then<Result<(), IssueUnavailable>>) {
        let args = json!({ "identifier": issue.identifier, "id": issue.id, "body": body });
        self.call_issues("comment_issue", args, move |flow, reply| {
            if let Err(e) = reply {
                return done(flow, Err(as_unavailable(&e)));
            }
            flow.data.stale_detail(&issue);
            let (identifier, id) = (issue.identifier.clone(), issue.id.clone());
            let again = move |flow: &mut Flow, detail: crate::details::DetailRead| {
                // A read from before the comment may have landed since.
                if detail.is_err() {
                    flow.data.stale_detail(&issue);
                }
                flow.data.new_generation();
                done(flow, Ok(()));
            };
            flow.read_detail(identifier, &id, Box::new(again));
        });
    }
}

impl Issues {
    fn stale_detail(&mut self, issue: &IssueName) {
        let key = issue.key();
        for held in &mut self.details {
            let own = &held.detail.issue;
            if held.identifier == issue.identifier || issue_key(own.tracker, &own.id) == key {
                held.at = None;
            }
        }
    }
}

impl Plugins {
    /// A failure in one line, in terms of what the reader would do about it.
    /// GitHub's sign-in is `gh`'s own, so only Linear's and a plugin's send
    /// them back to connect it here.
    pub fn error_text(&self, error: &IssueUnavailable, tracker: IssueTracker) -> String {
        let name = self.name(tracker);
        if is_plugin(tracker) {
            return match error {
                IssueUnavailable::Unauthorized => {
                    format!("{name} no longer accepts the saved sign-in. Connect it again on the Issues page.")
                }
                IssueUnavailable::NotConnected => format!("{name} isn't connected."),
                // `Offline` carries its own sentence, naming the tracker.
                IssueUnavailable::Offline(said) | IssueUnavailable::Other(said) => one_line(said),
            };
        }
        let cli = match tracker {
            IssueTracker::Github => Some("gh"),
            IssueTracker::Gitlab => Some("glab"),
            _ => None,
        };
        match (error, cli) {
            (IssueUnavailable::Unauthorized, Some(cli)) => {
                format!("{name} refused that read. Sign in again with `{cli} auth login`.")
            }
            (IssueUnavailable::Unauthorized, None) => {
                format!("{} Connect it again on the Issues page.", self.refused_text(tracker))
            }
            (IssueUnavailable::Offline(_), _) => format!("Could not reach {name}."),
            (IssueUnavailable::NotConnected, Some(cli)) => {
                format!("Not signed in to {name}. Run `{cli} auth login`.")
            }
            (IssueUnavailable::NotConnected, None) => "No issue tracker connected.".into(),
            (IssueUnavailable::Other(said), _) => one_line(said),
        }
    }

    /// A saved sign-in the tracker turned down, where a button beside it mends it.
    pub fn refused_text(&self, tracker: IssueTracker) -> String {
        let what = if tracker == IssueTracker::Linear {
            "key"
        } else {
            "sign-in"
        };
        format!("{} no longer accepts the saved {what}.", self.name(tracker))
    }
}

/// `said` as HTML lays it out: its line breaks and runs of spaces are one space.
fn one_line(said: &str) -> String {
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}
