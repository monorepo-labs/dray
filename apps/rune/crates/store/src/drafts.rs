//! Tasks saved to start later (`useDrafts.ts`), and the writes that keep the
//! server's file in step.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::acts::ask;
use crate::path::LOCAL;
use crate::{Effect, Store, read};

/// How long typing settles before an open draft's text is written.
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// A task written and saved but not started, with the picks it will start with.
///
/// The server keeps the file untyped, and a pick this build cannot spell must
/// come back out as it went in, so the picks stay as JSON. No branch among
/// them: picking one checks it out, so restoring it would move the tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub id: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub project_path: String,
    #[serde(default)]
    pub created: String,
    /// `harness` `model` `effort` `permissionMode` `fast` `useWorktree` `base`.
    #[serde(flatten)]
    pub picks: Map<String, Value>,
}

impl Draft {
    /// What its row says: its first line, or a word for none.
    pub fn title(&self) -> &str {
        let line = self.prompt.trim().lines().next().unwrap_or_default().trim();
        if line.is_empty() { "Empty draft" } else { line }
    }

    /// One of the picks, `None` where it is unset or this build cannot read it.
    pub fn pick<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        serde_json::from_value(self.picks.get(name)?.clone()).ok()
    }
}

/// The key an open draft's text lives under in the composer, apart from the
/// new task's, so opening one never overwrites text typed there.
pub fn key(id: &str) -> String {
    format!("draft:{id}")
}

enum Step {
    /// A new draft carries the number its caller waits on, and is listed once it lands.
    Save(Draft, Option<u64>),
    Delete(String),
    Read,
}

#[derive(Default)]
pub struct Drafts {
    listed: Vec<Draft>,
    /// The truth, ahead of `listed` by what the autosave still holds.
    /// Drawing it redrew the whole list on every key.
    held: Vec<Draft>,
    /// The draft the new-task composer shows.
    open: Option<String>,
    /// Autosaves waiting out their delay, by the ticket each was given.
    waiting: HashMap<String, u64>,
    /// Counts autosaves and new drafts, so each is told from the last.
    ticket: u64,
    /// Unsaved edits to a draft the command line took away, kept in case a
    /// start that failed puts it back.
    parked: HashMap<String, Draft>,
    /// Writes queued and not yet landed, by draft. A read answered ahead of
    /// them cannot know them.
    writes: HashMap<String, usize>,
    /// One at a time, in the order they were made: a save in flight could land
    /// after the delete that followed it and bring the draft back.
    queue: VecDeque<Step>,
    busy: bool,
}

impl Drafts {
    /// The list to draw.
    pub fn list(&self) -> &[Draft] {
        &self.listed
    }

    /// The draft as it stands, ahead of what the list draws.
    pub fn get(&self, id: &str) -> Option<&Draft> {
        self.held.iter().find(|d| d.id == id)
    }

    pub fn open(&self) -> Option<&str> {
        self.open.as_deref()
    }

    fn publish(&mut self, next: Vec<Draft>) {
        // One taken away from the command line closes.
        self.open.take_if(|open| !next.iter().any(|d| d.id == *open));
        self.listed = next.clone();
        self.held = next;
    }

    fn enqueue(&mut self, step: Step) {
        if let Step::Save(Draft { id, .. }, _) | Step::Delete(id) = &step {
            *self.writes.entry(id.clone()).or_default() += 1;
        }
        self.queue.push_back(step);
    }

    fn written(&mut self, id: &str) {
        if let Some(left) = self.writes.get_mut(id).filter(|n| **n > 1) {
            *left -= 1;
        } else {
            self.writes.remove(id);
        }
    }

    /// Takes the file as the list. A draft with an autosave waiting, or a
    /// write queued behind the read, keeps the copy here, which is newer.
    fn land(&mut self, loaded: Vec<Draft>) {
        let gone: Vec<String> = self
            .waiting
            .keys()
            .filter(|id| !loaded.iter().any(|d| d.id == **id))
            .cloned()
            .collect();
        for id in gone {
            // The server refuses a removed draft's saves.
            self.waiting.remove(&id);
            if let Some(local) = self.get(&id).cloned() {
                self.parked.insert(id, local);
            }
        }
        let mut next = Vec::with_capacity(loaded.len());
        for draft in loaded {
            let local = self.get(&draft.id).cloned();
            if self.writes.contains_key(&draft.id) {
                next.extend(local);
            } else if let Some(back) = self.parked.remove(&draft.id) {
                self.enqueue(Step::Save(back.clone(), None));
                next.push(back);
            } else if self.waiting.contains_key(&draft.id) {
                next.push(local.unwrap_or(draft));
            } else {
                next.push(draft);
            }
        }
        self.publish(next);
    }
}

impl Store {
    /// Reads the drafts again, behind any write on its way.
    pub fn reload_drafts(&mut self) -> Vec<Effect> {
        self.drafts.enqueue(Step::Read);
        self.next_draft_step()
    }

    /// Saves a new draft. It is listed only once it is on disk, and the
    /// caller empties the composer on that answer, so a failed write leaves
    /// the text where it was typed.
    pub fn save_draft(&mut self, draft: Draft) -> Vec<Effect> {
        let drafts = &mut self.drafts;
        drafts.waiting.remove(&draft.id);
        drafts.ticket += 1;
        let ticket = drafts.ticket;
        drafts.enqueue(Step::Save(draft, Some(ticket)));
        let mut out = vec![Effect::Hold(ticket)];
        out.extend(self.next_draft_step());
        out
    }

    /// Edits an open draft, written once typing settles. A change to nothing
    /// writes nothing, so restoring a draft's own picks is free.
    pub fn update_draft(&mut self, id: &str, change: impl FnOnce(&mut Draft)) -> Vec<Effect> {
        let drafts = &mut self.drafts;
        let Some(held) = drafts.held.iter_mut().find(|d| d.id == id) else {
            return Vec::new();
        };
        let was = held.clone();
        change(held);
        (held.id, held.created) = (was.id.clone(), was.created.clone());
        if *held == was {
            return Vec::new();
        }
        drafts.ticket += 1;
        let ticket = drafts.ticket;
        drafts.waiting.insert(id.into(), ticket);
        let id = id.to_string();
        let write = move |store: &mut Store| {
            let drafts = &mut store.drafts;
            if drafts.waiting.get(&id) != Some(&ticket) {
                return Vec::new();
            }
            drafts.waiting.remove(&id);
            let Some(draft) = drafts.get(&id).cloned() else {
                return Vec::new();
            };
            drafts.listed = drafts.held.clone();
            drafts.enqueue(Step::Save(draft, None));
            store.list_version += 1;
            store.next_draft_step()
        };
        vec![Effect::Later(SAVE_DELAY, Box::new(write))]
    }

    pub fn remove_draft(&mut self, id: &str) -> Vec<Effect> {
        let drafts = &mut self.drafts;
        drafts.waiting.remove(id);
        let left = drafts.held.iter().filter(|d| d.id != id).cloned().collect();
        drafts.publish(left);
        drafts.enqueue(Step::Delete(id.into()));
        self.list_version += 1;
        self.next_draft_step()
    }

    /// Opens a draft in the new-task composer, or none. One left with no text
    /// says nothing and goes, judged by what was saved and not by the composer.
    pub fn open_draft(&mut self, id: Option<&str>) -> Vec<Effect> {
        let id = id.filter(|id| self.drafts.get(id).is_some());
        let left = std::mem::replace(&mut self.drafts.open, id.map(Into::into));
        self.list_version += 1;
        let empty = |left: &String| {
            let draft = self.drafts.get(left);
            Some(left.as_str()) != id && draft.is_some_and(|d| d.prompt.trim().is_empty())
        };
        match left.filter(empty) {
            Some(left) => self.remove_draft(&left),
            None => Vec::new(),
        }
    }

    /// Closes the open draft for a send, ahead of the composer clearing its
    /// text, which would be saved as the prompt. Not leaving it: a prompt that
    /// is all attachments has no text, and its send may yet fail.
    pub fn close_draft(&mut self) -> Option<Draft> {
        let open = self.drafts.open.take()?;
        self.list_version += 1;
        self.drafts.get(&open).cloned()
    }

    fn next_draft_step(&mut self) -> Vec<Effect> {
        if self.drafts.busy {
            return Vec::new();
        }
        let Some(step) = self.drafts.queue.pop_front() else {
            return Vec::new();
        };
        self.drafts.busy = true;
        let (cmd, args) = match &step {
            Step::Save(draft, _) => ("save_draft", json!({ "draft": draft })),
            Step::Delete(id) => ("delete_draft", json!({ "id": id })),
            Step::Read => ("list_drafts", json!({})),
        };
        vec![ask(LOCAL, cmd, args, move |store, reply| {
            let drafts = &mut store.drafts;
            drafts.busy = false;
            let mut out = Vec::new();
            let landed = reply.is_ok();
            match step {
                Step::Save(draft, ticket) => {
                    drafts.written(&draft.id);
                    if let Some(ticket) = ticket {
                        if landed {
                            let mut next = drafts.held.clone();
                            next.retain(|d| d.id != draft.id);
                            next.push(draft);
                            drafts.publish(next);
                        }
                        out.push(Effect::Release(ticket, landed));
                    }
                }
                Step::Delete(id) => drafts.written(&id),
                Step::Read => {
                    if let Some(loaded) = reply.as_ref().ok().and_then(|r| read("the drafts", r.clone())) {
                        drafts.land(loaded);
                    }
                }
            }
            out.extend(reply.err().map(Effect::Fail));
            store.list_version += 1;
            out.extend(store.next_draft_step());
            out
        })]
    }
}

#[cfg(test)]
mod tests;
