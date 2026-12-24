use serde_json::{Value, json};

use super::*;
use crate::fixture::session_json;

fn item(id: &str, parent: Option<&str>) -> SessionIndexItem {
    with(id, parent, Value::Null)
}

fn with(id: &str, parent: Option<&str>, more: Value) -> SessionIndexItem {
    let at = "2026-09-01T00:00:00Z";
    let mut row = session_json(
        id,
        id,
        at,
        json!({ "cwd": format!("/work/{id}"), "parentSessionId": parent }),
    );
    if let (Some(row), Value::Object(more)) = (row.as_object_mut(), more) {
        row.extend(more);
    }
    serde_json::from_value(row).expect("an entry")
}

fn refs(items: &[SessionIndexItem]) -> Vec<&SessionIndexItem> {
    items.iter().collect()
}

/// What a test has heard: a status by id, who is asking, who holds a task and
/// who serves on 5173.
#[derive(Default)]
struct Told {
    status: &'static [(&'static str, SessionStatus)],
    asking: &'static [&'static str],
    tasked: &'static [&'static str],
    serving: &'static [&'static str],
}

impl Told {
    fn read<T>(&self, then: impl FnOnce(Heard) -> T) -> T {
        then(Heard {
            status: &|i| {
                let said = self.status.iter().find(|(id, _)| *id == i.session_id);
                said.map_or(i.status, |(_, s)| *s)
            },
            asking: &|id| self.asking.contains(&id),
            tasked: &|id| self.tasked.contains(&id),
            serving: &|id| {
                if self.serving.contains(&id) {
                    vec![5173]
                } else {
                    Vec::new()
                }
            },
        })
    }

    fn rows<'a>(&self, items: &'a [SessionIndexItem], parent: &'a str) -> Vec<CrewRow<'a>> {
        self.read(|heard| rows(&refs(items), parent, &[], heard))
    }
}

fn ids<'a>(rows: &[CrewRow<'a>]) -> Vec<&'a str> {
    rows.iter().map(|r| r.item.session_id.as_str()).collect()
}

fn crew<'a>(items: &'a [SessionIndexItem], parent: &'a str) -> Vec<&'a str> {
    ids(&Told::default().rows(items, parent))
}

#[test]
fn a_crew_is_what_the_session_started_and_nothing_else() {
    let items = [
        item("a", None),
        item("b", Some("a")),
        item("c", Some("a")),
        item("d", None),
        item("e", Some("d")),
    ];
    assert_eq!(crew(&items, "a"), ["b", "c"]);
    assert!(crew(&items, "b").is_empty());
}

#[test]
fn every_depth_is_walked_each_child_before_its_own() {
    let items = [
        item("a", None),
        with("b", Some("a"), json!({ "created": "2026-09-02T00:00:00Z" })),
        item("c", Some("b")),
        with("d", Some("a"), json!({ "created": "2026-09-01T00:00:00Z" })),
    ];
    assert_eq!(crew(&items, "a"), ["b", "c", "d"]);
    assert_eq!(crew(&items, "b"), ["c"]);
}

#[test]
fn a_bot_chats_earlier_sessions_count_as_its_own() {
    let items = [
        item("old", None),
        item("new", None),
        with("t1", Some("old"), json!({ "created": "2026-09-01T00:00:00Z" })),
        with("t2", Some("new"), json!({ "created": "2026-09-02T00:00:00Z" })),
    ];
    let both = Told::default().read(|heard| ids(&rows(&refs(&items), "new", &["old"], heard)));
    assert_eq!(both, ["t2", "t1"]);
}

#[test]
fn a_subtask_whose_parent_is_settled_hangs_under_what_adopted_it() {
    let items = [
        item("bot", None),
        with("task", Some("bot"), json!({ "created": "2026-09-02T00:00:00Z" })),
        with("sub", Some("task"), json!({ "hidden": true })),
        with("orphan", Some("settled"), json!({ "hidden": true, "adoptedBy": "bot" })),
    ];
    assert_eq!(crew(&items, "bot"), ["task", "sub", "orphan"]);
}

#[test]
fn a_cycle_and_a_session_that_is_its_own_parent_both_end() {
    let cycle = [
        item("a", None),
        item("b", Some("a")),
        item("c", Some("b")),
        item("a", Some("c")),
    ];
    assert_eq!(crew(&cycle, "a"), ["b", "c"]);
    let own = [item("a", None), item("a2", Some("a2")), item("b", Some("a"))];
    assert!(crew(&own, "a2").is_empty());
}

#[test]
fn a_settled_child_goes_with_everything_under_it() {
    let items = [
        item("a", None),
        with("b", Some("a"), json!({ "archived": true })),
        item("b2", Some("b")),
        item("c", Some("a")),
    ];
    assert_eq!(crew(&items, "a"), ["c"]);
}

#[test]
fn a_routines_run_is_left_out() {
    let items = [
        item("a", None),
        with("run", Some("a"), json!({ "routineRun": "routine" })),
    ];
    assert!(crew(&items, "a").is_empty());
}

#[test]
fn newest_started_leads_whatever_moved_last() {
    let at = |created: &str, modified: &str| json!({ "created": created, "modified": modified });
    let items = [
        with("old", Some("a"), at("2026-09-01T00:00:00Z", "2026-09-09T00:00:00Z")),
        item("a", None),
        with("new", Some("a"), at("2026-09-05T00:00:00Z", "2026-09-02T00:00:00Z")),
    ];
    assert_eq!(crew(&items, "a"), ["new", "old"]);
}

#[test]
fn a_live_status_beats_the_indexs() {
    let items = [item("a", None), with("b", Some("a"), json!({ "status": "completed" }))];
    let live = Told {
        status: &[("b", SessionStatus::Idle)],
        ..Told::default()
    };
    assert!(!live.rows(&items, "a")[0].unread);
    assert!(Told::default().rows(&items, "a")[0].unread);
}

#[test]
fn asking_outranks_the_turn_the_server_still_reports() {
    let items = [
        item("a", None),
        with("b", Some("a"), json!({ "status": "in_progress" })),
    ];
    let live = Told {
        asking: &["b"],
        ..Told::default()
    };
    let row = &live.rows(&items, "a")[0];
    assert!(row.asking && !row.busy);
}

#[test]
fn a_background_task_shows_once_no_turn_runs() {
    let items = [
        item("a", None),
        item("b", Some("a")),
        with("c", Some("a"), json!({ "status": "in_progress" })),
    ];
    let live = Told {
        tasked: &["b", "c"],
        ..Told::default()
    };
    let background: Vec<_> = live.rows(&items, "a").iter().map(|r| r.background).collect();
    assert_eq!(background, [true, false]);
    assert!(!Told::default().rows(&items, "a")[0].background);
}

#[test]
fn a_task_left_only_serving_is_not_in_the_background() {
    let items = [
        item("a", None),
        item("b", Some("a")),
        with("c", Some("a"), json!({ "status": "in_progress" })),
        item("d", Some("a")),
    ];
    let live = Told {
        tasked: &["b", "c"],
        serving: &["b", "c", "d"],
        ..Told::default()
    };
    let rows = live.rows(&items, "a");
    assert_eq!((rows[0].background, &rows[0].serving[..]), (false, &[5173][..]));
    assert!(rows[1].busy && rows[1].serving.is_empty());
    assert!(rows[2].serving.is_empty(), "ports with no task behind them");
}

#[test]
fn a_nested_row_names_its_parent() {
    let items = [
        item("bot", None),
        item("t", Some("bot")),
        with("c", Some("t"), json!({ "hidden": true })),
    ];
    let parents: Vec<_> = Told::default().rows(&items, "bot").iter().map(|r| r.parent).collect();
    assert_eq!(parents, [None, Some("t")]);
}

#[test]
fn a_subtask_on_its_parents_branch_has_no_pr_of_its_own() {
    let pr = |number: u64| -> PrMark {
        serde_json::from_value(json!({
            "number": number, "url": format!("https://github.com/o/r/pull/{number}"), "headRefName": "b",
            "isDraft": false, "state": "OPEN", "checksState": "CLEAR",
            "mergeable": null, "mergeStateStatus": null, "reviewDecision": null,
        }))
        .expect("a mark")
    };
    let prs = HashMap::from([("t", pr(1)), ("same", pr(1)), ("own", pr(2))]);
    let items = [
        item("bot", None),
        item("t", Some("bot")),
        item("same", Some("t")),
        item("own", Some("t")),
    ];
    let rows = Told::default().rows(&items, "bot");
    let of = |id: &str| {
        let row = rows.iter().find(|r| r.item.session_id == id).expect("a row");
        let held = |id: &str| items.iter().find(|i| i.session_id == id);
        own_pr(row, |i| prs.get(i.session_id.as_str()), held).map(|p| p.number)
    };
    assert_eq!((of("t"), of("same"), of("own")), (Some(1), None, Some(2)));
}
