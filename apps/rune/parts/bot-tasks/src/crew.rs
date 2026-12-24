//! The sessions a chat started, at any depth, and what each is doing
//! (`lib/crew.ts`). Held here until `store-index` has a `crew` of its own.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use ui_base::dray_core::github::PrMark;
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::store::time::millis;

#[derive(Clone, Debug)]
pub struct CrewRow<'a> {
    pub item: &'a SessionIndexItem,
    /// A turn is in flight.
    pub busy: bool,
    /// Standing still behind a card somebody has to answer.
    pub asking: bool,
    pub unread: bool,
    /// No turn running, but a background shell or subagent still is. False
    /// where `serving` says what is left.
    pub background: bool,
    /// All that is left in the background is servers, on these ports: the task
    /// waits on the reader, not on work.
    pub serving: &'a [u16],
    /// The listed task that started it, where that is not the chat itself.
    pub parent: Option<&'a str>,
}

/// The live readings a row is made from.
pub struct Live<'l, 'a> {
    pub status: &'l dyn Fn(&SessionIndexItem) -> SessionStatus,
    pub asking: &'l dyn Fn(&str) -> bool,
    pub tasked: &'l dyn Fn(&str) -> bool,
    pub serving: &'l dyn Fn(&str) -> &'a [u16],
}

/// Everything `parent` started: depth-first, each level newest first by when it
/// was *started*, since `modified` moves every time a turn ends.
///
/// Archived sessions go, with what is under them, bar a sub-task another live
/// session adopted. `also` are more sessions whose children count as the
/// parent's: a bot chat's earlier ones.
pub fn crew_rows<'a>(
    items: &'a [SessionIndexItem],
    parent: &'a str,
    live: &Live<'_, 'a>,
    also: &[&'a str],
) -> Vec<CrewRow<'a>> {
    let held: HashSet<&str> = items
        .iter()
        .filter(|i| !i.archived)
        .map(|i| i.session_id.as_str())
        .collect();
    let mut kids: HashMap<&str, Vec<&SessionIndexItem>> = HashMap::new();
    for item in items {
        // A routine's run is the bot's own scheduled work, not a task to list.
        if item.archived || item.routine_run.is_some() {
            continue;
        }
        if let Some(up) = tree_parent(item, &held).filter(|up| *up != item.session_id) {
            kids.entry(up).or_default().push(item);
        }
    }
    let roots: Vec<&str> = std::iter::once(parent).chain(also.iter().copied()).collect();
    let mut walk = Walk {
        held: &held,
        kids: &kids,
        live,
        // A cycle in the index costs a short list rather than a hung window.
        seen: roots.iter().copied().collect(),
        out: Vec::new(),
    };
    walk.under(&roots, false);
    walk.out
}

struct Walk<'w, 'a> {
    held: &'w HashSet<&'a str>,
    kids: &'w HashMap<&'a str, Vec<&'a SessionIndexItem>>,
    live: &'w Live<'w, 'a>,
    seen: HashSet<&'a str>,
    out: Vec<CrewRow<'a>>,
}

impl<'a> Walk<'_, 'a> {
    fn under(&mut self, ids: &[&'a str], nested: bool) {
        let mut kids: Vec<&'a SessionIndexItem> = ids
            .iter()
            .filter_map(|id| self.kids.get(id))
            .flatten()
            .copied()
            .collect();
        kids.sort_by_key(|i| Reverse(millis(&i.created)));
        for kid in kids {
            if !self.seen.insert(&kid.session_id) {
                continue;
            }
            let mut row = row(kid, self.live);
            row.parent = tree_parent(kid, self.held).filter(|_| nested);
            self.out.push(row);
            self.under(&[&kid.session_id], true);
        }
    }
}

/// Its parent while that is live, else the one that adopted it.
fn tree_parent<'a>(item: &'a SessionIndexItem, held: &HashSet<&str>) -> Option<&'a str> {
    let parent = item.parent_session_id.as_deref();
    parent
        .filter(|p| held.contains(p))
        .or(item.adopted_by.as_deref())
        .or(parent)
}

/// A session behind a card is `in_progress` to the server, and rightly: its
/// turn is open. Asking is the reader's question, so it is read first.
fn row<'a>(item: &'a SessionIndexItem, live: &Live<'_, 'a>) -> CrewRow<'a> {
    let id = item.session_id.as_str();
    let status = (live.status)(item);
    let asking = (live.asking)(id);
    let busy = !asking && status == SessionStatus::InProgress;
    let tasked = !asking && !busy && (live.tasked)(id);
    let serving = if tasked { (live.serving)(id) } else { &[] };
    CrewRow {
        item,
        busy,
        asking,
        unread: status == SessionStatus::Completed,
        background: tasked && serving.is_empty(),
        serving,
        parent: None,
    }
}

/// The pull request a task answers for. A subtask on its parent's branch shares
/// the parent's, which the parent's row carries: it gets none of its own.
pub fn own_pr<'a>(row: &CrewRow, pr_of: impl Fn(&str) -> Option<&'a PrMark>) -> Option<&'a PrMark> {
    let pr = pr_of(&row.item.session_id)?;
    let theirs = row.parent.and_then(pr_of);
    let shared = theirs.is_some_and(|t| t.url == pr.url && t.number == pr.number);
    (!shared).then_some(pr)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use ui_base::store::fixture::session_json;

    use super::*;

    const AT: &str = "2026-09-01T00:00:00Z";

    fn item(id: &str, parent: Option<&str>, more: Value) -> SessionIndexItem {
        let mut item = session_json(id, id, AT, json!({ "parentSessionId": parent }));
        if let (Some(item), Value::Object(more)) = (item.as_object_mut(), more) {
            item.extend(more);
        }
        serde_json::from_value(item).expect("a session")
    }

    fn plain(id: &str, parent: Option<&str>) -> SessionIndexItem {
        item(id, parent, Value::Null)
    }

    /// `status` over the index's own, who asks, who holds tasks, who serves.
    #[derive(Default)]
    struct Heard {
        status: HashMap<&'static str, SessionStatus>,
        asking: Vec<&'static str>,
        tasked: Vec<&'static str>,
        serving: Vec<&'static str>,
    }

    /// Runs `check` on the rows, which borrow what they are made from.
    fn crew(items: &[SessionIndexItem], parent: &str, heard: &Heard, also: &[&str], check: impl Fn(&[CrewRow])) {
        let live = Live {
            status: &|i| heard.status.get(i.session_id.as_str()).copied().unwrap_or(i.status),
            asking: &|id| heard.asking.contains(&id),
            tasked: &|id| heard.tasked.contains(&id),
            serving: &|id| if heard.serving.contains(&id) { &[5173] } else { &[] },
        };
        check(&crew_rows(items, parent, &live, also));
    }

    fn ids(items: &[SessionIndexItem], parent: &str, also: &[&str], want: &[&str]) {
        crew(items, parent, &Heard::default(), also, |rows| {
            let ids: Vec<_> = rows.iter().map(|r| r.item.session_id.as_str()).collect();
            assert_eq!(ids, want);
        });
    }

    #[test]
    fn lists_what_the_selected_session_started_and_nothing_else() {
        let items = [
            plain("a", None),
            plain("b", Some("a")),
            plain("c", Some("a")),
            plain("d", None),
            plain("e", Some("d")),
        ];
        ids(&items, "a", &[], &["b", "c"]);
        ids(&items, "b", &[], &[]);
    }

    #[test]
    fn walks_every_depth_each_child_followed_by_its_own() {
        let items = [
            plain("a", None),
            item("b", Some("a"), json!({ "created": "2026-09-02T00:00:00Z" })),
            plain("c", Some("b")),
            plain("d", Some("a")),
        ];
        ids(&items, "a", &[], &["b", "c", "d"]);
        ids(&items, "b", &[], &["c"]);
    }

    #[test]
    fn counts_a_bot_chats_earlier_sessions_tasks_as_its_own() {
        let items = [
            plain("old", None),
            plain("new", None),
            plain("t1", Some("old")),
            item("t2", Some("new"), json!({ "created": "2026-09-02T00:00:00Z" })),
        ];
        ids(&items, "new", &["old"], &["t2", "t1"]);
    }

    #[test]
    fn lists_a_sub_task_whose_parent_is_settled_under_the_session_that_adopted_it() {
        let items = [
            plain("bot", None),
            item("task", Some("bot"), json!({ "created": "2026-09-02T00:00:00Z" })),
            item("sub", Some("task"), json!({ "hidden": true })),
            item("orphan", Some("settled"), json!({ "hidden": true, "adoptedBy": "bot" })),
        ];
        ids(&items, "bot", &[], &["task", "sub", "orphan"]);
    }

    #[test]
    fn survives_a_cycle_in_the_index() {
        let items = [
            plain("a", None),
            plain("b", Some("a")),
            plain("c", Some("b")),
            plain("a", Some("c")),
        ];
        ids(&items, "a", &[], &["b", "c"]);
    }

    #[test]
    fn refuses_a_session_that_names_itself_as_its_own_parent() {
        let items = [plain("a", None), plain("a2", Some("a2")), plain("b", Some("a"))];
        ids(&items, "a2", &[], &[]);
    }

    #[test]
    fn drops_archived_sessions_and_what_sits_under_them() {
        let items = [
            plain("a", None),
            item("b", Some("a"), json!({ "archived": true })),
            plain("b2", Some("b")),
            plain("c", Some("a")),
        ];
        ids(&items, "a", &[], &["c"]);
    }

    #[test]
    fn leaves_out_a_routines_run() {
        let items = [
            plain("a", None),
            item("run", Some("a"), json!({ "routineRun": "routine" })),
        ];
        ids(&items, "a", &[], &[]);
    }

    #[test]
    fn puts_the_newest_first_and_holds_that_order_across_a_turn_ending() {
        let items = [
            item("old", Some("a"), json!({ "modified": "2026-09-09T00:00:00Z" })),
            plain("a", None),
            item(
                "new",
                Some("a"),
                json!({ "created": "2026-09-05T00:00:00Z", "modified": "2026-09-02T00:00:00Z" }),
            ),
        ];
        ids(&items, "a", &[], &["new", "old"]);
    }

    #[test]
    fn reads_live_status_over_the_indexs() {
        let items = [plain("a", None), item("b", Some("a"), json!({ "status": "completed" }))];
        let heard = Heard {
            status: HashMap::from([("b", SessionStatus::Idle)]),
            ..Heard::default()
        };
        crew(&items, "a", &heard, &[], |rows| assert!(!rows[0].unread));
        crew(&items, "a", &Heard::default(), &[], |rows| assert!(rows[0].unread));
    }

    #[test]
    fn asking_outranks_the_in_progress_the_server_still_reports() {
        let items = [
            plain("a", None),
            item("b", Some("a"), json!({ "status": "in_progress" })),
        ];
        let heard = Heard {
            asking: vec!["b"],
            ..Heard::default()
        };
        crew(&items, "a", &heard, &[], |rows| {
            assert!(rows[0].asking && !rows[0].busy)
        });
    }

    #[test]
    fn flags_a_background_task_only_once_no_turn_runs() {
        let items = [
            plain("a", None),
            plain("b", Some("a")),
            item("c", Some("a"), json!({ "status": "in_progress" })),
        ];
        let heard = Heard {
            tasked: vec!["b", "c"],
            ..Heard::default()
        };
        crew(&items, "a", &heard, &[], |rows| {
            assert!(rows[0].background && !rows[1].background)
        });
        crew(&items, "a", &Heard::default(), &[], |rows| assert!(!rows[0].background));
    }

    #[test]
    fn reads_a_task_left_only_serving_as_not_in_the_background() {
        let items = [
            plain("a", None),
            plain("b", Some("a")),
            item("c", Some("a"), json!({ "status": "in_progress" })),
            plain("d", Some("a")),
        ];
        let heard = Heard {
            tasked: vec!["b", "c"],
            serving: vec!["b", "c", "d"],
            ..Heard::default()
        };
        crew(&items, "a", &heard, &[], |rows| {
            assert_eq!((rows[0].background, rows[0].serving), (false, &[5173][..]));
            assert!(rows[1].busy && rows[1].serving.is_empty());
            assert!(rows[2].serving.is_empty());
        });
    }

    #[test]
    fn names_a_nested_rows_parent() {
        let items = [
            plain("bot", None),
            plain("t", Some("bot")),
            item("c", Some("t"), json!({ "hidden": true, "status": "in_progress" })),
        ];
        crew(&items, "bot", &Heard::default(), &[], |rows| {
            assert_eq!((rows[0].parent, rows[1].parent), (None, Some("t")));
        });
    }

    #[test]
    fn a_subtask_on_its_parents_branch_has_no_pr_of_its_own() {
        let items = [
            plain("bot", None),
            plain("t", Some("bot")),
            plain("same", Some("t")),
            plain("own", Some("t")),
        ];
        let prs = HashMap::from([
            ("t", crate::pr::fixture(1, json!({}))),
            ("same", crate::pr::fixture(1, json!({}))),
            ("own", crate::pr::fixture(2, json!({}))),
        ]);
        crew(&items, "bot", &Heard::default(), &[], |rows| {
            let of = |id: &str| {
                let row = rows.iter().find(|r| r.item.session_id == id).expect("a row");
                own_pr(row, |id| prs.get(id)).map(|pr| pr.number)
            };
            assert_eq!((of("t"), of("same"), of("own")), (Some(1), None, Some(2)));
        });
    }
}
