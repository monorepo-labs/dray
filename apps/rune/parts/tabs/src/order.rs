//! The order a row's tabs sit in, and what ⌘⇧T brings back (`lib/tabOrder.ts`).

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::Value;

use crate::tasks::PickKind;

/// `chat`, `changes`, the `files` stand-in drawn while no file is open,
/// `blank:<n>` for a new browser tab awaiting its address, `page:<id>` and
/// `file:<path>`; in a bot's row, `pick:<id>` for a Diff or Files pick and
/// `pickfile:<id>:<path>` for a file one opened.
pub type Key = String;

/// What a key stands for, so one arriving can take the slot of one of its own
/// kind that just left.
fn kind_of(key: &str) -> String {
    if key.starts_with("blank:") || key.starts_with("page:") {
        return "browser".into();
    }
    if key == "files" || key.starts_with("file:") {
        return "files".into();
    }
    // A pick's files take its slot and give it back, as Files does.
    if let Some((id, _)) = key.strip_prefix("pickfile:").and_then(|k| k.split_once(':')) {
        return format!("pick:{id}");
    }
    key.into()
}

/// The row the reader arranged, brought up to date with what is open.
///
/// Gone entries drop out and new ones are appended, except that a new entry
/// takes the place of one of its own kind that left in the same change. That
/// keeps the row still as a new tab becomes its page, and puts Files back
/// where its last file had been.
pub fn reconcile(prev: &[Key], present: &[Key]) -> Vec<Key> {
    let live: HashSet<&Key> = present.iter().collect();
    let known: HashSet<&Key> = prev.iter().collect();
    let mut arriving: Vec<&Key> = present.iter().filter(|k| !known.contains(k)).collect();
    let mut next = Vec::with_capacity(present.len());
    for key in prev {
        if live.contains(key) {
            next.push(key.clone());
        } else if let Some(heir) = arriving.iter().position(|k| kind_of(k) == kind_of(key)) {
            next.push(arriving.remove(heir).clone());
        }
    }
    next.extend(arriving.into_iter().cloned());
    next
}

/// Moves `key` to index `to`.
pub fn move_key(order: &[Key], key: &str, to: usize) -> Vec<Key> {
    let mut next: Vec<Key> = order.iter().filter(|k| *k != key).cloned().collect();
    next.insert(to.min(next.len()), key.into());
    next
}

/// [`move_key`] for a drop at `to` among the tabs drawn, which leave out the
/// split ones: the tab lands after the drawn tab it follows, wherever that sits
/// in the full order, so a hidden tab never shifts the slot.
pub fn moved_to(order: &[Key], drawn: &[Key], key: &str, to: usize) -> Vec<Key> {
    let rest: Vec<&Key> = drawn.iter().filter(|k| *k != key).collect();
    let full: Vec<Key> = order.iter().filter(|k| *k != key).cloned().collect();
    let at = |key: Option<&&Key>| key.and_then(|key| full.iter().position(|k| k == *key));
    let slot = match to {
        0 => at(rest.first()).unwrap_or(0),
        _ => at(rest.get(to - 1)).map_or(0, |i| i + 1),
    };
    move_key(&full, key, slot)
}

/// What a closed tab needs to come back, past its key.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Kept {
    #[default]
    Nothing,
    /// A pick's id is minted again on reopen.
    Pick { kind: PickKind, target: String },
    /// A file a pick opened, and what the pick was on.
    File { target: String, path: String },
    /// What the browser gave for a page: its address, title and icon.
    Page(Value),
}

/// A tab the reader closed. `at` is the slot it sat in, where the row knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Closed {
    pub key: Key,
    pub kept: Kept,
    pub at: Option<usize>,
}

/// In memory and capped, a browser's own bargain; a restart forgets.
const CLOSED_CAP: usize = 25;

/// What ⌘⇧T brings back, per row, newest last. Only the reader's own closes:
/// the agent's are not theirs to undo.
#[derive(Default)]
pub struct ClosedTabs(HashMap<String, VecDeque<Closed>>);

impl ClosedTabs {
    pub fn push(&mut self, row: &str, key: impl Into<Key>, kept: Kept) {
        let tabs = self.0.entry(row.into()).or_default();
        tabs.push_back(Closed {
            key: key.into(),
            kept,
            at: None,
        });
        if tabs.len() > CLOSED_CAP {
            tabs.pop_front();
        }
    }

    /// Notes the slot the tab just closed left, unless `key` is still open:
    /// unsaved edits can hold a file.
    pub fn slot(&mut self, row: &str, key: &str, at: usize) {
        let last = self.0.get_mut(row).and_then(|tabs| tabs.back_mut());
        if let Some(tab) = last.filter(|t| t.key == key) {
            tab.at.get_or_insert(at);
        }
    }

    pub fn pop(&mut self, row: &str) -> Option<Closed> {
        self.0.get_mut(row)?.pop_back()
    }

    /// Takes back a tab that stayed open after all.
    pub fn take(&mut self, row: &str, key: &str) -> Option<Closed> {
        let tabs = self.0.get_mut(row)?;
        let at = tabs.iter().rposition(|t| t.key == key)?;
        tabs.remove(at)
    }

    /// Drops a page that stayed open after all, whichever row closed it.
    pub fn forget_page(&mut self, id: i64) {
        let key = format!("page:{id}");
        self.0.values_mut().for_each(|tabs| tabs.retain(|t| t.key != key));
    }

    /// Notes one taken with [`Self::take`] as closed now.
    pub fn put(&mut self, row: &str, tab: Closed) {
        let (key, at) = (tab.key.clone(), tab.at);
        self.push(row, key.clone(), tab.kept);
        if let Some(at) = at {
            self.slot(row, &key, at);
        }
    }

    /// Drops a deleted session's closed tabs, and its own tab wherever a bot's
    /// row closed it, or ⌘⇧T would reopen a task that is gone.
    pub fn forget(&mut self, session: &str) {
        self.0.remove(session);
        let key = format!("task:{session}");
        let on_it = |t: &Closed| t.key == key || matches!(&t.kept, Kept::Pick { target, .. } if target == session);
        self.0.values_mut().for_each(|tabs| tabs.retain(|t| !on_it(t)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(keys: &[&str]) -> Vec<Key> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    fn reconciled(prev: &[&str], present: &[&str]) -> Vec<Key> {
        reconcile(&keys(prev), &keys(present))
    }

    #[test]
    fn forget_drops_a_deleted_tasks_tab_from_its_bots_closed_list() {
        let mut closed = ClosedTabs::default();
        closed.push("bot", "task:t1", Kept::Nothing);
        closed.push("bot", "task:t2", Kept::Nothing);
        closed.forget("t2");
        assert_eq!(closed.pop("bot").unwrap().key, "task:t1");
        assert_eq!(closed.pop("bot"), None);
    }

    #[test]
    fn forget_drops_a_closed_pick_on_a_deleted_task_keeping_others() {
        let mut closed = ClosedTabs::default();
        let pick = |kind, target: &str| Kept::Pick {
            kind,
            target: target.into(),
        };
        closed.push("bot", "pick:1", pick(PickKind::Changes, "t1"));
        closed.push("bot", "pick:2", pick(PickKind::Files, "t2"));
        closed.forget("t2");
        assert_eq!(closed.pop("bot").unwrap().key, "pick:1");
        assert_eq!(closed.pop("bot"), None);
    }

    #[test]
    fn a_slot_is_noted_once_and_only_for_the_tab_just_closed() {
        let mut closed = ClosedTabs::default();
        closed.push("s", "file:a", Kept::Nothing);
        closed.slot("s", "file:b", 4);
        assert_eq!(closed.pop("s").unwrap().at, None);
        closed.push("s", "file:a", Kept::Nothing);
        closed.slot("s", "file:a", 2);
        closed.slot("s", "file:a", 5);
        assert_eq!(closed.pop("s").unwrap().at, Some(2));
    }

    #[test]
    fn closed_tabs_are_capped_oldest_first() {
        let mut closed = ClosedTabs::default();
        for i in 0..30 {
            closed.push("s", format!("file:{i}"), Kept::Nothing);
        }
        let back: Vec<_> = std::iter::from_fn(|| closed.pop("s")).collect();
        assert_eq!(back.len(), 25);
        assert_eq!((back[0].key.as_str(), back[24].key.as_str()), ("file:29", "file:5"));
    }

    #[test]
    fn reconcile_keeps_the_readers_order_and_appends_what_is_new() {
        let row = reconciled(&["changes", "chat"], &["chat", "changes", "file:/a"]);
        assert_eq!(row, ["changes", "chat", "file:/a"]);
    }

    #[test]
    fn reconcile_puts_a_new_tabs_page_where_the_new_tab_was() {
        let row = reconciled(&["page:1", "blank:1", "chat"], &["chat", "page:1", "page:2"]);
        assert_eq!(row, ["page:1", "page:2", "chat"]);
    }

    #[test]
    fn reconcile_puts_files_back_where_the_last_file_was() {
        assert_eq!(reconciled(&["file:/a", "chat"], &["chat", "files"]), ["files", "chat"]);
    }

    #[test]
    fn reconcile_trades_a_picks_slot_with_its_own_files_and_no_other_picks() {
        assert_eq!(
            reconciled(&["pick:1", "pick:2", "chat"], &["chat", "pick:2", "pickfile:1:/a:b"]),
            ["pickfile:1:/a:b", "pick:2", "chat"]
        );
        assert_eq!(
            reconciled(&["pickfile:1:/a", "chat"], &["chat", "pick:1"]),
            ["pick:1", "chat"]
        );
        assert_eq!(
            reconciled(&["pick:1", "chat"], &["chat", "pickfile:2:/a"]),
            ["chat", "pickfile:2:/a"]
        );
    }

    #[test]
    fn reconcile_never_lets_one_kind_take_anothers_slot() {
        assert_eq!(
            reconciled(&["chat", "page:1"], &["chat", "file:/a"]),
            ["chat", "file:/a"]
        );
    }

    #[test]
    fn move_key_moves_to_the_index_the_drag_answered() {
        assert_eq!(move_key(&keys(&["a", "b", "c"]), "a", 2), ["b", "c", "a"]);
    }

    #[test]
    fn moved_to_counts_a_drop_among_the_drawn_tabs_past_a_split_one_hidden_between() {
        let order = keys(&["chat", "page:1", "file:a", "changes"]);
        // page:1 is split out, so the row draws chat, file:a, changes.
        let row = keys(&["chat", "file:a", "changes"]);
        assert_eq!(
            moved_to(&order, &row, "file:a", 2),
            ["chat", "page:1", "changes", "file:a"]
        );
        assert_eq!(
            moved_to(&order, &row, "changes", 0),
            ["changes", "chat", "page:1", "file:a"]
        );
    }
}
