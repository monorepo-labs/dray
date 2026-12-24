//! Holding on to what a list already had, so a write that says nothing new
//! moves nothing and what draws it is left alone.
//!
//! React keeps the very objects and compares identity. Here a list is changed
//! in place and each of these says whether it moved, which is when the caller
//! bumps the version its rows are cached under.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};

use dray_core::store::{SessionIndexItem, SessionStatus};
use serde::Serialize;

/// Whether two records say the same on the wire. The core's own derive no
/// `PartialEq`, and what they send is what a reader sees.
fn same<T: Serialize>(a: &T, b: &T) -> bool {
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Puts `next` in `held`'s place, unless it says the same.
pub fn keep<T: Serialize>(held: &mut T, next: T) -> bool {
    let moved = !same(held, &next);
    if moved {
        *held = next;
    }
    moved
}

/// Puts one session's row through `change`. `false` where there is no such row
/// or `change` moved nothing in it.
pub fn patch_row(rows: &mut [SessionIndexItem], id: &str, change: impl Fn(&mut SessionIndexItem)) -> bool {
    let mut moved = false;
    for row in rows.iter_mut().filter(|row| row.session_id == id) {
        let mut next = row.clone();
        change(&mut next);
        moved |= keep(row, next);
    }
    moved
}

/// Takes a fresh read of a list, its order and its members.
pub fn keep_rows(held: &mut Vec<SessionIndexItem>, next: Vec<SessionIndexItem>) -> bool {
    keep(held, next)
}

/// A server's `read` list of its rows, with each one that `moved` here since
/// the read was asked for left as `held` has it. A server's replies and events
/// leave on separate queues, so the list can land after a newer event: taken
/// whole, a task made elsewhere went missing and one settled or deleted came back.
pub fn overtaken(
    held: &[SessionIndexItem],
    read: Vec<SessionIndexItem>,
    moved: impl Fn(&str) -> bool,
) -> Vec<SessionIndexItem> {
    let newer = held.iter().filter(|row| moved(&row.session_id)).cloned();
    let mut rows: Vec<_> = read.into_iter().filter(|row| !moved(&row.session_id)).collect();
    rows.extend(newer);
    rows
}

/// Gives an open transcript's own copy of the index fields what `row` has. The
/// composer reads `archived` off it and the titlebar `title`; the location
/// rides along for `dray session settle --delete-worktree`, which moves `cwd`
/// out of the deleted tree.
pub fn with_row(open: &mut SessionIndexItem, row: &SessionIndexItem) {
    open.title.clone_from(&row.title);
    open.title_locked = row.title_locked;
    open.harness = row.harness;
    open.archived = row.archived;
    open.pinned = row.pinned;
    open.hidden = row.hidden;
    open.cwd.clone_from(&row.cwd);
    open.worktree_name.clone_from(&row.worktree_name);
    open.worktree_removed = row.worktree_removed;
    open.branch.clone_from(&row.branch);
}

/// A session's title as one event said it, and whether the reader gave it.
#[derive(Clone, Debug)]
pub struct Titled {
    pub title: String,
    pub locked: bool,
    /// Which hearing this was. Named one thing, then another, then the first
    /// again, a session was still renamed twice, which the words don't say.
    nth: u64,
}

impl Titled {
    /// A title just heard. A copy is still the same hearing.
    pub fn heard(title: impl Into<String>, locked: bool) -> Titled {
        static HEARD: AtomicU64 = AtomicU64::new(0);
        Titled {
            title: title.into(),
            locked,
            nth: HEARD.fetch_add(1, Ordering::Relaxed),
        }
    }
}

/// Puts `row`, as read, under the title `heard` since the read was asked for,
/// `was` being the last one heard before. One made by Dray never undoes a rename.
pub fn retitled(row: &mut SessionIndexItem, was: Option<&Titled>, heard: Option<&Titled>) {
    if let Some(now) = heard.filter(|now| Some(now.nth) != was.map(|was| was.nth))
        && (now.locked || !row.title_locked)
    {
        row.title.clone_from(&now.title);
        row.title_locked = now.locked;
    }
}

/// `status` once a server's rows are read: a task its server says is running,
/// with no live word `heard` since, is not idle because it was marked read here
/// on an older row. That mark would outrank the row for the whole turn.
pub fn still_running(
    status: &mut HashMap<String, SessionStatus>,
    read: &[SessionIndexItem],
    heard: &HashMap<String, SessionStatus>,
) -> bool {
    let mut moved = false;
    for row in read
        .iter()
        .filter(|row| row.status == SessionStatus::InProgress && !heard.contains_key(&row.session_id))
    {
        if let Some(mark) = status
            .get_mut(&row.session_id)
            .filter(|mark| **mark == SessionStatus::Idle)
        {
            *mark = SessionStatus::InProgress;
            moved = true;
        }
    }
    moved
}

/// Sets `key`. `false` where the record already says so.
pub fn with_entry<K: Eq + Hash, V: PartialEq>(record: &mut HashMap<K, V>, key: K, value: V) -> bool {
    if record.get(&key) == Some(&value) {
        return false;
    }
    record.insert(key, value);
    true
}

/// Takes `next` whole, dropping what it lacks.
pub fn keep_values<V: Serialize>(held: &mut HashMap<String, V>, next: HashMap<String, V>) -> bool {
    keep(held, next)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn row(id: &str, title: &str, more: Value) -> SessionIndexItem {
        let mut row = json!({
            "sessionId": id, "harness": "claude_code", "cwd": "/repo", "projectPath": "/repo",
            "branch": null, "worktreeName": null, "title": title, "model": "haiku",
            "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z",
            "archived": false, "pinned": false,
        });
        if let Value::Object(more) = more {
            row.as_object_mut().unwrap().extend(more);
        }
        serde_json::from_value(row).expect("a session row")
    }

    fn one(id: &str) -> SessionIndexItem {
        row(id, "one", Value::Null)
    }

    fn issue(n: &str) -> Value {
        json!({ "issues": [{ "tracker": "github", "id": n, "identifier": n, "title": n, "url": "" }] })
    }

    fn titles(rows: &[SessionIndexItem]) -> Vec<&str> {
        rows.iter().map(|r| r.title.as_str()).collect()
    }

    fn ids(rows: &[SessionIndexItem]) -> Vec<&str> {
        rows.iter().map(|r| r.session_id.as_str()).collect()
    }

    #[test]
    fn a_fresh_copy_that_says_the_same_moves_nothing() {
        let mut held = row("a", "one", issue("x"));
        assert!(!keep(&mut held, row("a", "one", issue("x"))));
    }

    #[test]
    fn takes_the_new_one_where_any_field_moved_nested_ones_too() {
        for next in [row("a", "two", issue("x")), row("a", "one", issue("y")), one("a")] {
            let mut held = row("a", "one", issue("x"));
            assert!(keep(&mut held, next.clone()));
            assert!(same(&held, &next));
        }
    }

    #[test]
    fn sees_a_field_that_came_or_went_and_reads_null_as_left_out() {
        let gained = row("a", "one", json!({ "continueAt": "now" }));
        let mut held = one("a");
        assert!(!keep(&mut held, row("a", "one", json!({ "continueAt": null }))));
        assert!(keep(&mut held, gained));
        assert!(keep(&mut held, one("a")));
    }

    #[test]
    fn patching_changes_one_row_and_leaves_the_others() {
        let mut rows = [one("a"), one("b"), one("c")];
        assert!(patch_row(&mut rows, "b", |r| r.title = "two".into()));
        assert_eq!(titles(&rows), ["one", "two", "one"]);
    }

    #[test]
    fn patching_says_where_nothing_moved_or_the_row_is_not_here() {
        let mut rows = [one("a"), one("b")];
        assert!(!patch_row(&mut rows, "b", |_| {}));
        assert!(!patch_row(&mut rows, "z", |r| r.title = "two".into()));
        assert_eq!(titles(&rows), ["one", "one"]);
    }

    #[test]
    fn a_fresh_read_is_followed_in_order_and_members() {
        let mut rows = vec![one("a"), one("b"), one("c")];
        assert!(!keep_rows(&mut rows, vec![one("a"), one("b"), one("c")]));
        assert!(keep_rows(
            &mut rows,
            vec![one("c"), row("a", "two", Value::Null), one("d")]
        ));
        assert_eq!(ids(&rows), ["c", "a", "d"]);
        assert_eq!(rows[1].title, "two");
    }

    #[test]
    fn a_fresh_record_drops_the_values_that_left() {
        let record = |keys: &[&str]| -> HashMap<String, Value> {
            keys.iter().map(|k| (k.to_string(), json!({ "text": "hi" }))).collect()
        };
        let mut held = record(&["a", "b"]);
        assert!(!keep_values(&mut held, record(&["b", "a"])));
        assert!(keep_values(&mut held, record(&["a"])));
        assert_eq!(held, record(&["a"]));
    }

    #[test]
    fn a_value_already_held_moves_nothing() {
        let mut statuses = HashMap::from([("a", "idle")]);
        assert!(!with_entry(&mut statuses, "a", "idle"));
        assert!(with_entry(&mut statuses, "a", "in_progress"));
        assert_eq!(statuses, HashMap::from([("a", "in_progress")]));
    }

    #[test]
    fn an_overtaken_read_keeps_a_task_made_since_and_never_brings_back_one_that_left() {
        let moved = |id: &str| id == "made" || id == "gone";
        let mut rows = overtaken(&[one("a"), one("made")], vec![one("a"), one("gone")], moved);
        rows.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        assert_eq!(ids(&rows), ["a", "made"]);
    }

    #[test]
    fn an_overtaken_read_keeps_the_newer_row_of_one_that_moved_and_its_own_of_the_rest() {
        let titled = |id: &str, title: &str| row(id, title, Value::Null);
        let held = [titled("a", "old"), titled("b", "new")];
        let kept = overtaken(&held, vec![titled("a", "read"), titled("b", "read")], |id| id == "b");
        assert_eq!(titles(&kept), ["read", "new"]);
    }

    #[test]
    fn a_running_task_outranks_a_read_mark_made_on_its_older_row() {
        use SessionStatus::{Idle, InProgress};
        let read = [
            row("a", "one", json!({ "status": "in_progress" })),
            row("b", "one", json!({ "status": "idle" })),
        ];
        let marks = || HashMap::from([("a".to_string(), Idle), ("b".to_string(), Idle)]);
        let mut status = marks();
        assert!(still_running(&mut status, &read, &HashMap::new()));
        assert_eq!(
            status,
            HashMap::from([("a".to_string(), InProgress), ("b".to_string(), Idle)])
        );

        let mut status = marks();
        assert!(!still_running(
            &mut status,
            &read,
            &HashMap::from([("a".to_string(), Idle)])
        ));
        assert_eq!(status, marks(), "a live word since stands");
    }

    #[test]
    fn a_title_given_elsewhere_reaches_the_open_chat_with_the_rest_of_its_row() {
        let mut open = row("a", "old", json!({ "effort": "high" }));
        let new = row(
            "a",
            "new",
            json!({ "titleLocked": true, "archived": true, "cwd": "/repo/b", "worktreeRemoved": true }),
        );
        with_row(&mut open, &new);
        assert_eq!(
            (open.title.as_str(), open.title_locked, open.archived),
            ("new", true, true)
        );
        assert_eq!((open.cwd.as_str(), open.worktree_removed), ("/repo/b", true));
        assert!(open.effort.is_some(), "what the composer picked is its own");
    }

    #[test]
    fn a_title_heard_stands_over_a_row_read_before_it_and_only_then() {
        let was = Titled::heard("one", true);
        let after = |heard: &Titled| {
            let mut read = row("a", "two", json!({ "titleLocked": true }));
            retitled(&mut read, Some(&was), Some(heard));
            read.title
        };
        assert_eq!(after(&Titled::heard("three", true)), "three");
        assert_eq!(after(&was.clone()), "two");
        assert_eq!(after(&Titled::heard("made up", false)), "two");
        // Renamed away and back while the list was read, which caught the middle.
        assert_eq!(after(&Titled::heard("one", true)), "one");
    }
}
