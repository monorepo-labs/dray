//! Tasks written and saved but not started (`hooks/useDrafts.ts`).
//!
//! The list here is the truth, and the file follows it through one queue: two
//! calls at once race for the file's lock, and a save already on its way could
//! land after the delete that followed it and bring the draft back.

use std::collections::{HashMap, VecDeque};

use ui_base::{DraftRow, Value, json};

/// How long typing settles before an open draft is written.
pub const SAVE_DELAY_MS: i64 = 400;

/// The prompt and the picks it starts with. Kept as the file holds it, so a
/// field another build wrote is carried and one it can't spell costs nothing.
///
/// No branch: picking one checks it out, so restoring it would move the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft(pub Value);

impl Draft {
    fn str(&self, key: &str) -> Option<&str> {
        self.0[key].as_str()
    }

    pub fn id(&self) -> &str {
        self.str("id").unwrap_or_default()
    }

    pub fn prompt(&self) -> &str {
        self.str("prompt").unwrap_or_default()
    }

    pub fn project(&self) -> Option<&str> {
        self.str("projectPath")
    }

    /// Where the worktree starts, `None` for the default branch.
    pub fn base(&self) -> Option<&str> {
        self.str("base")
    }

    pub fn worktree(&self) -> bool {
        self.0["useWorktree"] == true
    }

    /// What its row says: the first line, or a word for none.
    fn title(&self) -> &str {
        let line = self.prompt().trim().lines().next().unwrap_or_default().trim();
        if line.is_empty() { "Empty draft" } else { line }
    }

    pub fn row(&self) -> DraftRow {
        DraftRow {
            id: self.id().into(),
            title: self.title().into(),
            project: self.project().map(Into::into),
            created: self.str("created").unwrap_or_default().into(),
        }
    }

    /// Whether any of `patch` was news. A `null` for a key it lacks is not.
    fn patch(&mut self, patch: &Value) -> bool {
        let mut moved = false;
        for (key, value) in patch.as_object().into_iter().flatten() {
            if self.0[key.as_str()] != *value {
                self.0[key.as_str()] = value.clone();
                moved = true;
            }
        }
        moved
    }
}

/// One turn of the queue.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Read,
    /// `from` is the composer it was just saved out of, which gives up that
    /// text only once the draft is on disk.
    Save {
        draft: Draft,
        from: Option<Source>,
    },
    Delete(String),
}

/// A composer, by its key. `None` is the new task's.
#[derive(Clone, Debug, PartialEq)]
pub struct Source(pub Option<String>);

impl Job {
    /// The command, and what it takes.
    pub fn call(&self) -> (&'static str, Value) {
        match self {
            Job::Read => ("list_drafts", json!({})),
            Job::Save { draft, .. } => ("save_draft", json!({ "draft": draft.0 })),
            Job::Delete(id) => ("delete_draft", json!({ "id": id })),
        }
    }

    fn writes(&self) -> Option<&str> {
        match self {
            Job::Read => None,
            Job::Save { draft, .. } => Some(draft.id()),
            Job::Delete(id) => Some(id),
        }
    }
}

#[derive(Default)]
pub struct Drafts {
    list: Vec<Draft>,
    /// What the sidebar lists. Behind `list` while typing settles, so a title
    /// doesn't change under every keystroke.
    rows: Vec<DraftRow>,
    /// Edits waiting out the typing, and when each is due.
    waiting: HashMap<String, i64>,
    queue: VecDeque<Job>,
    /// The one at the server now.
    out: Option<Job>,
    /// Unsaved edits to a draft the CLI took away, kept in case a start that
    /// failed puts it back.
    parked: HashMap<String, Draft>,
}

impl Drafts {
    pub fn rows(&self) -> &[DraftRow] {
        &self.rows
    }

    fn publish(&mut self) {
        self.rows = self.list.iter().map(Draft::row).collect();
    }

    pub fn get(&self, id: &str) -> Option<&Draft> {
        self.list.iter().find(|d| d.id() == id)
    }

    /// Read through the queue, so a save already on its way is on disk first.
    pub fn reload(&mut self) {
        self.queue.push_back(Job::Read);
    }

    /// A new draft, listed only once it is on disk.
    pub fn save(&mut self, draft: Draft, from: Source) {
        self.waiting.remove(draft.id());
        self.queue.push_back(Job::Save {
            draft,
            from: Some(from),
        });
    }

    /// The autosave: the list has it now, and the file once typing settles.
    pub fn update(&mut self, id: &str, patch: &Value, now: i64) {
        let Some(draft) = self.list.iter_mut().find(|d| d.id() == id) else {
            return;
        };
        if draft.patch(patch) {
            self.waiting.insert(id.into(), now + SAVE_DELAY_MS);
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.waiting.remove(id);
        self.list.retain(|d| d.id() != id);
        self.publish();
        self.queue.push_back(Job::Delete(id.into()));
    }

    /// One left with no text says nothing, and would only clutter the list.
    pub fn discard_if_empty(&mut self, id: &str) {
        if self.get(id).is_some_and(|d| d.prompt().trim().is_empty()) {
            self.remove(id);
        }
    }

    pub fn due(&self) -> Option<i64> {
        self.waiting.values().min().copied()
    }

    /// Queues every edit whose typing has settled.
    pub fn tick(&mut self, now: i64) {
        let settled: Vec<String> = self
            .waiting
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in settled {
            self.waiting.remove(&id);
            if let Some(draft) = self.get(&id).cloned() {
                self.publish();
                self.queue.push_back(Job::Save { draft, from: None });
            }
        }
    }

    /// The next call to make, or `None` while one is out.
    pub fn next(&mut self) -> Option<Job> {
        if self.out.is_none() {
            self.out = self.queue.pop_front();
            return self.out.clone();
        }
        None
    }

    /// The call that was out ended, with the list where it was a read. Answers
    /// the job where it landed.
    pub fn land(&mut self, reply: Result<Value, ()>) -> Option<Job> {
        let job = self.out.take()?;
        let reply = reply.ok()?;
        match &job {
            Job::Read => self.take(reply),
            Job::Save { draft, from: Some(_) } => {
                self.list.retain(|d| d.id() != draft.id());
                self.list.push(draft.clone());
                self.publish();
            }
            _ => {}
        }
        Some(job)
    }

    /// Takes the file as the list. A draft with an edit still waiting, or a
    /// write queued behind the read, keeps its local copy, being newer. One the
    /// CLI took away goes, since the server refuses a removed id's saves; an
    /// edit waiting on it parks, and is written if the draft comes back.
    fn take(&mut self, reply: Value) {
        let Value::Array(loaded) = reply else { return };
        let loaded: Vec<Draft> = loaded.into_iter().map(Draft).collect();
        let gone: Vec<String> = self
            .waiting
            .keys()
            .filter(|id| !loaded.iter().any(|d| d.id() == *id))
            .cloned()
            .collect();
        for id in gone {
            self.waiting.remove(&id);
            if let Some(local) = self.get(&id).cloned() {
                self.parked.insert(id, local);
            }
        }
        let mut list = Vec::with_capacity(loaded.len());
        for draft in loaded {
            let id = draft.id().to_string();
            if self.queue.iter().any(|j| j.writes() == Some(&id)) {
                list.extend(self.get(&id).cloned());
            } else if let Some(back) = self.parked.remove(&id) {
                self.queue.push_back(Job::Save {
                    draft: back.clone(),
                    from: None,
                });
                list.push(back);
            } else if self.waiting.contains_key(&id) {
                list.push(self.get(&id).cloned().unwrap_or(draft));
            } else {
                list.push(draft);
            }
        }
        self.list = list;
        self.publish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(id: &str, prompt: &str) -> Draft {
        Draft(json!({ "id": id, "prompt": prompt, "projectPath": "/p", "created": "2026-01-01T00:00:00Z" }))
    }
    fn held(list: &[Draft]) -> Drafts {
        Drafts {
            list: list.to_vec(),
            ..Drafts::default()
        }
    }
    fn prompts(drafts: &Drafts) -> Vec<&str> {
        drafts.list.iter().map(Draft::prompt).collect()
    }
    /// Makes every call due, the server answering a read with `file`.
    fn run(drafts: &mut Drafts, file: &[Draft]) -> Vec<&'static str> {
        let mut made = Vec::new();
        while let Some(job) = drafts.next() {
            made.push(job.call().0);
            let file = file.iter().map(|d| d.0.clone()).collect();
            drafts.land(Ok(Value::Array(file)));
        }
        made
    }

    #[test]
    fn a_title_is_the_first_line_or_a_word_for_none() {
        assert_eq!(draft("a", "\n  Fix the login \nand more").title(), "Fix the login");
        assert_eq!(draft("a", " \n ").title(), "Empty draft");
    }

    #[test]
    fn a_new_draft_is_listed_only_once_it_is_on_disk() {
        let mut d = Drafts::default();
        d.save(draft("a", "one"), Source(None));
        assert!(d.next().is_some());
        assert!(d.rows().is_empty());
        assert!(d.land(Err(())).is_none());
        assert!(d.rows().is_empty());

        d.save(draft("a", "one"), Source(None));
        d.next();
        assert!(matches!(
            d.land(Ok(Value::Null)),
            Some(Job::Save {
                from: Some(Source(None)),
                ..
            })
        ));
        assert_eq!(prompts(&d), ["one"]);
    }

    #[test]
    fn typing_is_written_once_it_settles_and_an_edit_that_changes_nothing_is_not() {
        let mut d = held(&[draft("a", "one")]);
        d.update("a", &json!({ "prompt": "one", "base": null }), 0);
        assert_eq!(d.due(), None);
        d.update("a", &json!({ "prompt": "one t" }), 0);
        d.update("a", &json!({ "prompt": "one two" }), 300);
        assert_eq!(d.due(), Some(300 + SAVE_DELAY_MS));
        d.tick(SAVE_DELAY_MS);
        assert_eq!(d.next(), None);
        d.tick(300 + SAVE_DELAY_MS);
        let job = d.next().unwrap();
        assert_eq!(job.call().1["draft"]["prompt"], "one two");
        assert_eq!(d.due(), None);
    }

    #[test]
    fn one_call_is_out_at_a_time_in_the_order_they_were_made() {
        let mut d = held(&[draft("a", "one")]);
        d.update("a", &json!({ "prompt": "two" }), 0);
        d.tick(SAVE_DELAY_MS);
        d.remove("a");
        assert!(matches!(d.next(), Some(Job::Save { .. })));
        assert_eq!(d.next(), None);
        d.land(Ok(Value::Null));
        assert_eq!(d.next(), Some(Job::Delete("a".into())));
    }

    #[test]
    fn a_read_keeps_the_local_copy_of_a_draft_still_being_edited() {
        let mut d = held(&[draft("a", "one"), draft("b", "b")]);
        d.update("a", &json!({ "prompt": "newer" }), 0);
        d.reload();
        run(&mut d, &[draft("a", "one"), draft("b", "b from the file")]);
        assert_eq!(prompts(&d), ["newer", "b from the file"]);
        assert!(d.due().is_some());
    }

    #[test]
    fn a_write_queued_behind_the_read_wins_over_it() {
        let mut d = held(&[draft("a", "one"), draft("b", "b")]);
        d.reload();
        d.next();
        d.remove("b");
        d.update("a", &json!({ "prompt": "newer" }), 0);
        d.tick(SAVE_DELAY_MS);
        d.land(Ok(json!([draft("a", "one").0, draft("b", "b").0])));
        assert_eq!(prompts(&d), ["newer"]);
    }

    #[test]
    fn a_draft_the_cli_took_away_goes_and_gets_its_edit_back_if_it_returns() {
        let mut d = held(&[draft("a", "one")]);
        d.update("a", &json!({ "prompt": "edited" }), 0);
        d.reload();
        run(&mut d, &[]);
        assert!(d.rows().is_empty());
        assert_eq!(d.due(), None);

        d.reload();
        assert_eq!(run(&mut d, &[draft("a", "one")]), ["list_drafts", "save_draft"]);
        assert_eq!(prompts(&d), ["edited"]);
    }

    #[test]
    fn only_an_empty_draft_is_dropped_on_leaving() {
        let mut d = held(&[draft("a", " \n"), draft("b", "b")]);
        d.discard_if_empty("b");
        assert_eq!(d.next(), None);
        d.discard_if_empty("a");
        assert_eq!(d.next(), Some(Job::Delete("a".into())));
        assert_eq!(prompts(&d), ["b"]);
    }
}
