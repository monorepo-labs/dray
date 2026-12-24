//! The assistants on screen, and the changes on their way (`useAssistants.ts`).
//! Pure: [`crate::section`] sends what this asks for and hands the replies back.

use std::collections::VecDeque;

use ui_base::{Value, json};

use crate::model::{Assistants, Reach};

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Reach(String, Reach),
    SignOut(String),
}

impl Change {
    fn id(&self) -> &str {
        match self {
            Change::Reach(id, _) | Change::SignOut(id) => id,
        }
    }

    fn apply(&self, all: &mut Assistants) {
        match self {
            Change::Reach(id, servers) => all
                .assistants
                .iter_mut()
                .filter(|a| a.id == *id)
                .for_each(|a| a.servers = servers.clone()),
            Change::SignOut(id) => all.assistants.retain(|a| a.id != *id),
        }
    }

    /// The command that makes it, and its arguments.
    pub fn call(&self) -> (&'static str, Value) {
        match self {
            Change::Reach(id, servers) => ("mcp_set_servers", json!({ "id": id, "servers": servers })),
            Change::SignOut(id) => ("mcp_sign_out", json!({ "id": id })),
        }
    }
}

/// What a read has to still be true of the roster to land.
#[derive(Clone, Debug, PartialEq)]
pub struct Ticket {
    account: String,
    changes: u64,
}

#[derive(Default)]
pub struct Roster {
    account: Option<String>,
    /// `None` until the site answers, signed out, and while it runs no MCP service.
    pub found: Option<Assistants>,
    /// Which assistant the last failed change was to, and why.
    pub error: Option<(String, String)>,
    /// What the site last said, to go back to when a change fails: a tick that
    /// never landed must not look like access.
    saved: Option<Assistants>,
    /// Writes go out one at a time, the first here being out now: two quick
    /// ticks could land in either order.
    queue: VecDeque<Change>,
    /// Whose assistants the newest change was to.
    changed_by: Option<String>,
    /// Changes ever made, since a read sent before one can land after it saved.
    changes: u64,
}

impl Roster {
    /// Whether a change is out, or waiting on one that is.
    pub fn writing(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Starts again for `account`, or for none. A write already queued still goes.
    #[must_use]
    pub fn sign_in(&mut self, account: Option<String>) -> Option<Ticket> {
        self.account = account;
        self.saved = None;
        self.found = None;
        self.error = None;
        self.load()
    }

    pub fn account(&self) -> Option<&str> {
        self.account.as_deref()
    }

    /// Leave to read, or `None` signed out or while a write is out, which the
    /// read would undo on screen.
    #[must_use]
    pub fn load(&self) -> Option<Ticket> {
        let account = self.account.clone().filter(|_| self.queue.is_empty())?;
        Some(Ticket {
            account,
            changes: self.changes,
        })
    }

    /// [`Roster::load`] once the last change is answered. `None` where the
    /// account moved on meanwhile: React's read is still the old account's, so
    /// the new one's list waits for the window to come back. Kept as it is there.
    #[must_use]
    pub fn load_after_change(&self) -> Option<Ticket> {
        self.load().filter(|_| self.changed_by == self.account)
    }

    pub fn land(&mut self, ticket: &Ticket, reply: Result<Assistants, String>) {
        if self.account.as_ref() != Some(&ticket.account) {
            return;
        }
        match reply {
            Ok(now) if self.queue.is_empty() && self.changes == ticket.changes => {
                self.saved = Some(now.clone());
                self.found = Some(now);
            }
            Ok(_) => {}
            // Any other failure keeps what is on screen.
            Err(e) if e == "not_found" || e == "signed_out" => self.found = None,
            Err(_) => {}
        }
    }

    /// Paints `change` at once. Answers it where it should be sent now, rather
    /// than after the ones before it.
    #[must_use]
    pub fn change(&mut self, change: Change) -> Option<Change> {
        self.error = None;
        if let Some(found) = &mut self.found {
            change.apply(found);
        }
        self.changes += 1;
        self.changed_by = self.account.clone();
        self.queue.push_back(change);
        (self.queue.len() == 1).then(|| self.queue[0].clone())
    }

    /// The change that was out is answered. Answers the next to send.
    #[must_use]
    pub fn settled(&mut self, reply: Result<(), String>) -> Option<Change> {
        let done = self.queue.pop_front()?;
        match reply {
            Ok(()) => {
                if let Some(saved) = &mut self.saved {
                    done.apply(saved);
                }
            }
            Err(e) => {
                self.found = self.saved.clone();
                let said = match e.as_str() {
                    "not_found" => "It is no longer connected".into(),
                    _ => e,
                };
                self.error = Some((done.id().into(), said));
            }
        }
        self.queue.front().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holding(servers: &[&str]) -> Assistants {
        serde_json::from_value(json!({
            "url": "https://mcp.drayhq.com",
            "assistants": [{ "id": "a", "name": "Claude", "access": "full", "servers": servers, "usedAt": "" }],
            "servers": [],
        }))
        .expect("a roster")
    }

    fn reach(ids: &[&str]) -> Change {
        Change::Reach("a".into(), Reach::Only(ids.iter().map(|id| id.to_string()).collect()))
    }

    /// Signed in as "me" with `mac` ticked.
    fn roster() -> Roster {
        let mut r = Roster::default();
        let first = r.sign_in(Some("me".into())).expect("a read");
        r.land(&first, Ok(holding(&["mac"])));
        r
    }

    #[test]
    fn keeps_a_saved_tick_when_a_read_sent_before_it_lands_after() {
        let mut r = roster();
        let focus = r.load().expect("a read");
        assert!(r.change(reach(&["mac", "box"])).is_some());
        assert_eq!(r.settled(Ok(())), None);
        let after = r.load().expect("a read");
        r.land(&after, Ok(holding(&["mac", "box"])));
        r.land(&focus, Ok(holding(&["mac"])));
        assert_eq!(r.found, Some(holding(&["mac", "box"])));
    }

    #[test]
    fn writes_go_one_at_a_time_and_nothing_is_read_meanwhile() {
        let mut r = roster();
        assert_eq!(r.change(reach(&[])), Some(reach(&[])));
        assert_eq!(r.change(reach(&["box"])), None);
        assert_eq!(r.found, Some(holding(&["box"])));
        assert_eq!(r.load(), None);
        assert_eq!(r.settled(Ok(())), Some(reach(&["box"])));
        assert_eq!(r.settled(Ok(())), None);
        assert!(r.load().is_some());
    }

    #[test]
    fn a_failed_change_goes_back_to_what_was_saved_and_says_why() {
        let mut r = roster();
        let _ = r.change(reach(&["mac", "box"]));
        assert_eq!(r.settled(Err("offline".into())), None);
        assert_eq!(r.found, Some(holding(&["mac"])));
        assert_eq!(r.error, Some(("a".into(), "offline".into())));
        let _ = r.change(Change::SignOut("a".into()));
        assert_eq!(r.error, None);
        let _ = r.settled(Err("not_found".into()));
        assert_eq!(r.error, Some(("a".into(), "It is no longer connected".into())));
    }

    #[test]
    fn only_a_site_without_them_blanks_the_list() {
        let mut r = roster();
        let ticket = r.load().expect("a read");
        r.land(&ticket, Err("offline".into()));
        assert!(r.found.is_some());
        r.land(&ticket, Err("not_found".into()));
        assert_eq!(r.found, None);
    }

    #[test]
    fn a_read_for_the_last_account_is_dropped() {
        let mut r = roster();
        let old = r.load().expect("a read");
        let _ = r.sign_in(Some("you".into()));
        r.land(&old, Ok(holding(&["mac"])));
        assert_eq!(r.found, None);
        assert_eq!(r.sign_in(None), None);
    }

    #[test]
    fn a_change_answered_after_the_account_moved_on_reads_nothing() {
        let mut r = roster();
        let _ = r.change(reach(&[]));
        assert_eq!(r.sign_in(Some("you".into())), None);
        assert_eq!(r.settled(Ok(())), None);
        assert_eq!(r.load_after_change(), None);
        // The window comes back.
        assert!(r.load().is_some());
        let _ = r.change(reach(&[]));
        assert_eq!(r.settled(Ok(())), None);
        assert!(r.load_after_change().is_some());
    }
}
