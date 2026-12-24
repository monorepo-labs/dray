//! What keeps the lists right while reads and events pass each other. A
//! server's replies and events leave on separate queues, so a list can land
//! after a newer event about a row in it.

use std::collections::{HashMap, HashSet};

use dray_core::store::{SessionIndexItem, SessionStatus};
use serde_json::{Value, json};

use crate::crew::{self, Heard, News};
use crate::path::{LOCAL, server_of};
use crate::{Effect, Store, project, read, space};

/// Another machine this app is connected to, as far as the lists care.
#[derive(Clone, Debug, Default)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub up: bool,
    /// Off takes its rows and bots off the lists; down keeps them.
    pub on: bool,
    /// A machine made for one task and deleted with it.
    pub cloud: bool,
    /// Its active list as last read, for while it is down.
    pub kept: Option<Vec<SessionIndexItem>>,
}

struct Title {
    title: String,
    locked: bool,
    at: u64,
}

#[derive(Default)]
pub(crate) struct Index {
    /// Moves with every write here, so a read knows what it was asked before.
    clock: u64,
    /// When each row last moved.
    moved: HashMap<String, u64>,
    titles: HashMap<String, Title>,
    /// A deleted session's child still says it died.
    pub deleted: HashSet<String>,
    /// Whose status the server has said since it last connected.
    pub heard: HashSet<String>,
    /// Marked unread by hand, which looking at it must not undo.
    kept_unread: Option<String>,
    /// Rows no list held has: an open transcript's, a settled one opened from a
    /// link, and one settled ahead of the settled list.
    pub strays: HashMap<String, SessionIndexItem>,
    /// Worktrees being removed, and for good once one is gone.
    pub removing: HashSet<String>,
    pub cloud: Retiring,
}

/// Cloud machines on their way out.
#[derive(Default)]
pub(crate) struct Retiring {
    pub out: HashSet<String>,
    /// Flag writes still waiting on each machine's reply.
    pub writes: HashMap<String, usize>,
    /// Checks put off for one.
    pub deferred: HashSet<String>,
}

impl Index {
    /// Puts back a title heard since `row` was asked for. A generated one never undoes a rename.
    fn retitle(&self, row: &mut SessionIndexItem, asked: u64) {
        let heard = self.titles.get(&row.session_id).filter(|t| t.at > asked);
        if let Some(heard) = heard.filter(|t| t.locked || !row.title_locked) {
            row.title = heard.title.clone();
            row.title_locked = heard.locked;
        }
    }
}

impl Store {
    /// The moment a list read is asked at, to hand back with its reply.
    pub fn asked(&self) -> u64 {
        self.index.clock
    }

    /// Whether the row of `id` moved here since `asked`.
    pub(crate) fn moved_since(&self, id: &str, asked: u64) -> bool {
        self.index.moved.get(id).is_some_and(|at| *at > asked)
    }

    /// `row` as read at `asked`, under any title heard since.
    pub(crate) fn retitled(&self, mut row: SessionIndexItem, asked: u64) -> SessionIndexItem {
        self.index.retitle(&mut row, asked);
        row
    }

    fn note_write(&mut self, id: &str) {
        self.index.clock += 1;
        self.index.moved.insert(id.into(), self.index.clock);
    }

    pub fn land_sessions(&mut self, reply: Value) {
        self.land_rows(LOCAL, false, reply, self.asked());
    }

    pub fn land_settled(&mut self, reply: Value) {
        self.land_rows(LOCAL, true, reply, self.asked());
    }

    /// One server's active or settled list, read at `asked`. Each row that
    /// moved here since stays as it is held: taken whole, a new task went
    /// missing and one settled or deleted came back.
    pub fn land_rows(&mut self, server: &str, settled: bool, reply: Value, asked: u64) {
        let what = if settled {
            "the settled list"
        } else {
            "the session list"
        };
        let Some(mut rows) = read::<Vec<SessionIndexItem>>(what, reply) else {
            return;
        };
        let index = &self.index;
        let moved = |i: &SessionIndexItem| index.moved.get(&i.session_id).is_some_and(|at| *at > asked);
        for row in &mut rows {
            index.retitle(row, asked);
            // Marked read here on an older row, which would outrank this one for the whole turn.
            if row.status == SessionStatus::InProgress && !index.heard.contains(&row.session_id) {
                let status = self.statuses.get_mut(&row.session_id);
                status
                    .filter(|s| **s == SessionStatus::Idle)
                    .into_iter()
                    .for_each(|s| *s = row.status);
            }
        }
        rows.retain(|i| !moved(i));
        let side = if settled {
            self.settled.get_or_insert_default()
        } else {
            &mut self.sessions
        };
        let held = std::mem::take(side);
        let strays = index.strays.values().filter(|i| i.archived == settled);
        let newer = held.iter().chain(strays);
        rows.extend(newer.filter(|i| server_of(&i.cwd) == server && moved(i)).cloned());
        *side = project::merge(&held, server, rows, |i| &i.cwd);
        for row in side.iter() {
            self.index.strays.remove(&row.session_id);
        }
        self.listed |= !settled;
        self.list_version += 1;
    }

    /// Everything on the active side.
    pub fn active(&self) -> Vec<&SessionIndexItem> {
        self.sessions.iter().collect()
    }

    /// Every row held, on either side.
    pub(crate) fn rows(&self) -> impl Iterator<Item = &SessionIndexItem> {
        self.sessions.iter().chain(self.settled.iter().flatten())
    }

    /// What the sidebar lists: no bot's ongoing chat, which has a row of its
    /// own, and no hidden session whose parent is here to show it.
    pub fn listed_sessions(&self) -> Vec<&SessionIndexItem> {
        crew::in_sidebar(&self.sessions, &self.bots, &self.active())
    }

    /// The settled list, by the same rules. `None` until it is read.
    pub fn listed_settled(&self) -> Option<Vec<&SessionIndexItem>> {
        let settled = self.settled.as_ref()?;
        Some(crew::in_sidebar(
            settled,
            &self.bots,
            &settled.iter().collect::<Vec<_>>(),
        ))
    }

    /// Hands `f` the live readings a crew's rows are judged by.
    pub fn heard<T>(&self, f: impl FnOnce(Heard) -> T) -> T {
        f(Heard {
            status: &|i| self.status(i),
            asking: &|id| self.asking(id),
            tasked: &|id| self.tasks.contains_key(id),
            serving: &|id| self.serving.get(id).cloned().unwrap_or_default(),
        })
    }

    /// Whether a session may be announced with `space` up. Its done and its
    /// ready pull request are the parent's to report where it is hidden.
    pub fn may_announce(&self, id: &str, news: Option<News>, space: Option<&str>) -> bool {
        let item = self.session(id);
        let path = item.map(|i| i.project_path.as_str());
        !crew::left_to_parent(item, news) && space::allows(&self.projects, space, path)
    }

    /// The machine a session runs on.
    pub fn server_of(&self, id: &str) -> &str {
        self.session(id).map_or(LOCAL, |i| server_of(&i.cwd))
    }

    pub(crate) fn server(&self, id: &str) -> Option<&Server> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// Whether `id` can be asked anything. This machine always counts: a call waits for it.
    pub(crate) fn up(&self, id: &str) -> bool {
        id == LOCAL || self.server(id).is_some_and(|s| s.up)
    }

    /// The server's word on a turn. False for a deleted session's last one.
    pub(crate) fn heard_status(&mut self, id: &str, status: SessionStatus) -> bool {
        if self.index.deleted.contains(id) {
            return false;
        }
        self.index.heard.insert(id.into());
        if status == SessionStatus::InProgress && self.status_of(id) == SessionStatus::Completed {
            self.unread_working.insert(id.into());
        }
        self.statuses.insert(id.into(), status);
        // Nobody opens a hidden session, so its finish would hold the badge up for good.
        if status == SessionStatus::Completed && self.session(id).is_some_and(|i| i.hidden) {
            let read = self.finished_in_view(id);
            self.out.extend(read);
        }
        true
    }

    pub(crate) fn heard_title(&mut self, id: &str, title: &str, locked: bool) {
        self.index.clock += 1;
        let at = self.index.clock;
        let title = title.to_string();
        // A generated title can land after the reader's own rename.
        self.patch(id, |i| {
            if locked || !i.title_locked {
                i.title = title.clone();
                i.title_locked = locked;
            }
        });
        self.index.titles.insert(id.into(), Title { title, locked, at });
    }

    /// Only the read mark's own move: a turn's status comes from `session_status`.
    pub(crate) fn follow_read_mark(&mut self, item: &SessionIndexItem) {
        use SessionStatus::{Completed, Idle};
        let now = self.status_of(&item.session_id);
        if matches!((now, item.status), (Idle, Completed) | (Completed, Idle)) {
            self.statuses.insert(item.session_id.clone(), item.status);
            self.unread_working.remove(&item.session_id);
        }
    }

    /// Files an entry as the server now has it, in whichever list it belongs
    /// to, and answers what its settling leaves to do.
    pub(crate) fn apply(&mut self, item: SessionIndexItem) -> Vec<Effect> {
        let machine = item.archived.then(|| server_of(&item.cwd).to_string());
        self.place(item);
        machine.map_or_else(Vec::new, |m| self.retire_if_done(&m))
    }

    pub(crate) fn place(&mut self, item: SessionIndexItem) {
        let id = item.session_id.clone();
        self.note_write(&id);
        self.list_version += 1;
        let (home, other) = if item.archived {
            (self.settled.as_mut(), Some(&mut self.sessions))
        } else {
            (Some(&mut self.sessions), self.settled.as_mut())
        };
        if let Some(other) = other {
            other.retain(|i| i.session_id != id);
        }
        self.index.strays.remove(&id);
        match home {
            Some(home) => match home.iter_mut().find(|i| i.session_id == id) {
                Some(held) => *held = item,
                None => home.push(item),
            },
            // For the settled list to take up once it is read: a read out now may
            // have been answered before this.
            None => drop(self.index.strays.insert(id, item)),
        }
    }

    /// Holds the row of an open transcript the lists do not have.
    pub(crate) fn keep_stray(&mut self, item: SessionIndexItem) {
        let listed = self.rows().any(|i| i.session_id == item.session_id);
        if !listed && self.chats.contains_key(&item.session_id) {
            self.index.strays.insert(item.session_id.clone(), item);
        }
    }

    /// A settle made while the link was down reached nobody, and the list read
    /// only drops the row: each open transcript's is read by itself.
    pub(crate) fn reread_open(&mut self) -> Vec<Effect> {
        let ids: Vec<String> = self.chats.keys().cloned().collect();
        ids.iter().map(|id| self.reread(id)).collect()
    }

    pub(crate) fn patch(&mut self, id: &str, change: impl Fn(&mut SessionIndexItem)) {
        let lists = self.sessions.iter_mut().chain(self.settled.iter_mut().flatten());
        lists
            .chain(self.index.strays.values_mut())
            .filter(|i| i.session_id == id)
            .for_each(change);
    }

    pub(crate) fn land_issues(&mut self, id: &str, issues: Value) {
        if let Some(issues) = read::<Vec<_>>("the linked issues", issues) {
            self.patch(id, |i| i.issues = issues.clone());
            self.list_version += 1;
        }
    }

    /// Lets go of everything held for a deleted session.
    pub(crate) fn forget(&mut self, id: &str) {
        self.index.deleted.insert(id.into());
        self.note_write(id);
        self.sessions.retain(|i| i.session_id != id);
        self.settled.iter_mut().for_each(|s| s.retain(|i| i.session_id != id));
        self.asks.retain(|a| a.session_id != id);
        self.chats.remove(id);
        self.statuses.remove(id);
        self.tasks.remove(id);
        self.serving.remove(id);
        self.working.remove(id);
        self.queued.remove(id);
        self.secret_asks.remove(id);
        self.questions.forget(id);
        self.unread_working.remove(id);
        self.picked.remove(id);
        self.index.strays.remove(id);
        self.index.titles.remove(id);
        self.list_version += 1;
    }

    /// The reader picked `id`, which answers every mark on it, one set by hand too.
    pub fn opened(&mut self, id: &str) {
        self.index.kept_unread = None;
        self.unread_working.remove(id);
        self.list_version += 1;
    }

    /// The reader has seen it: a finished turn's mark comes off at once, ahead
    /// of the server's answer. Whether there was one to clear.
    pub fn seen(&mut self, id: &str) -> bool {
        if self.status_of(id) != SessionStatus::Completed || self.index.kept_unread.as_deref() == Some(id) {
            return false;
        }
        self.statuses.insert(id.into(), SessionStatus::Idle);
        self.unread_working.remove(id);
        self.list_version += 1;
        true
    }

    /// Reads `id` if it is unread, and says so. Losing the write costs one
    /// stale dot after a restart, so a failure is not surfaced.
    pub fn mark_read(&mut self, id: &str) -> Vec<Effect> {
        if !self.seen(id) {
            return Vec::new();
        }
        vec![self.quietly(id, "mark_session_read", json!({ "sessionId": id, "read": true }))]
    }

    /// A turn that just ended in front of the reader is read, over a mark they
    /// had set by hand on the turn before.
    pub fn finished_in_view(&mut self, id: &str) -> Vec<Effect> {
        let kept = self.index.kept_unread.take();
        let read = self.mark_read(id);
        self.index.kept_unread = kept;
        read
    }

    /// Puts the unread mark back, to stay until the session is picked again.
    pub fn mark_unread(&mut self, id: &str) -> Vec<Effect> {
        self.index.kept_unread = Some(id.into());
        self.statuses.insert(id.into(), SessionStatus::Completed);
        self.list_version += 1;
        vec![self.quietly(id, "mark_session_read", json!({ "sessionId": id, "read": false }))]
    }

    /// What events asked for beside their reads: writes, and rows to look at again.
    pub fn outbox(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.out)
    }
}

#[cfg(test)]
mod tests;
