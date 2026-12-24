//! `sessionOrder.test.ts`'s cases, bar those on split groups and drafts, which
//! belong to the parts that hold them.

use super::*;

fn item(id: &str, modified: &str, parent: Option<&str>, project: &str) -> SessionIndexItem {
    let mut item = crate::fixture::session(id, id, modified);
    item.branch = Some(id.into());
    item.parent_session_id = parent.map(Into::into);
    item.project_path = project.into();
    item
}

fn at(id: &str, modified: &str) -> SessionIndexItem {
    item(id, modified, None, "/repo")
}

fn kid(id: &str, modified: &str, parent: &str) -> SessionIndexItem {
    item(id, modified, Some(parent), "/repo")
}

fn day(n: u32) -> String {
    format!("2026-01-{n:02}T00:00:00Z")
}

fn pin(mut item: SessionIndexItem) -> SessionIndexItem {
    item.pinned = true;
    item
}

fn aside(mut item: SessionIndexItem) -> SessionIndexItem {
    item.aside = true;
    item
}

fn refs(items: &[SessionIndexItem]) -> Vec<&SessionIndexItem> {
    items.iter().collect()
}

type Shape = Vec<(String, Vec<String>)>;

fn shape(groups: &[Group]) -> Shape {
    let name = |g: &Group| match g {
        Group::Pinned(_) => "Pinned".to_string(),
        Group::Stage(stage, _) => format!("{stage:?}"),
        Group::Project(path, _) => path.to_string(),
    };
    groups
        .iter()
        .map(|g| (name(g), g.rows().iter().map(|r| r.item.session_id.clone()).collect()))
        .collect()
}

fn want(groups: &[(&str, &[&str])]) -> Shape {
    groups
        .iter()
        .map(|(name, ids)| (name.to_string(), ids.iter().map(|i| i.to_string()).collect()))
        .collect()
}

#[derive(Default)]
struct Reading<'a> {
    now: &'a str,
    done: &'a [&'a str],
    asking: &'a [&'a str],
    marks: &'a [(&'a str, Mark)],
}

const OPEN: Mark = Mark::Open { checks_running: false };
const RUNNING: Mark = Mark::Open { checks_running: true };

fn staged(items: &[SessionIndexItem], r: Reading) -> Shape {
    let live = Live {
        status: &|i| {
            if r.done.contains(&i.session_id.as_str()) {
                SessionStatus::Completed
            } else {
                i.status
            }
        },
        asking: &|id| r.asking.contains(&id),
        mark: &|i| r.marks.iter().find(|(id, _)| *id == i.session_id).map(|(_, m)| *m),
        now: millis(if r.now.is_empty() {
            "2026-01-01T00:00:00Z"
        } else {
            r.now
        }),
    };
    shape(&live_groups(&refs(items), &live))
}

fn layout(items: &[SessionIndexItem]) -> Vec<(String, usize, Vec<bool>, bool)> {
    rows(&refs(items))
        .into_iter()
        .map(|r| (r.item.session_id.clone(), r.depth, r.guides, r.opens))
        .collect()
}

fn order(items: &[SessionIndexItem]) -> Vec<String> {
    layout(items).into_iter().map(|r| r.0).collect()
}

#[test]
fn a_spawned_session_sits_under_its_parent_and_siblings_go_newest_first() {
    let items = [
        kid("older", "2026-01-15T00:00:00Z", "parent"),
        at("parent", "2026-01-01T00:00:00Z"),
        at("other", "2026-03-01T00:00:00Z"),
        kid("younger", "2026-02-01T00:00:00Z", "parent"),
    ];
    assert_eq!(order(&items), ["other", "parent", "younger", "older"]);
}

#[test]
fn a_missing_parent_leaves_its_child_a_root() {
    let items = [kid("orphan", &day(1), "gone"), at("plain", &day(2))];
    assert_eq!(
        layout(&items),
        [("plain".into(), 0, vec![], false), ("orphan".into(), 0, vec![], false)]
    );
}

/// `isNested`: only under a parent in the same list.
#[test]
fn a_row_is_nested_only_where_its_parent_is_drawn() {
    let items = [
        at("parent", &day(3)),
        kid("child", &day(1), "parent"),
        kid("orphan", &day(2), "gone"),
    ];
    let depths: Vec<_> = layout(&items).into_iter().map(|(id, depth, ..)| (id, depth)).collect();
    let want = [("parent", 0), ("child", 1), ("orphan", 0)];
    assert_eq!(depths, want.map(|(id, d)| (id.to_string(), d)));
}

#[test]
fn an_ancestors_rail_stays_open_past_its_later_descendants() {
    let items = [
        at("root", "2026-04-01T00:00:00Z"),
        kid("younger", "2026-03-01T00:00:00Z", "root"),
        kid("older", "2026-01-01T00:00:00Z", "root"),
        kid("leaf", "2026-02-01T00:00:00Z", "younger"),
    ];
    assert_eq!(
        layout(&items),
        [
            ("root".into(), 0, vec![], true),
            ("younger".into(), 1, vec![true], true),
            ("leaf".into(), 2, vec![true, false], false),
            ("older".into(), 1, vec![false], false),
        ]
    );
}

#[test]
fn a_cycle_draws_every_row_once_and_opens_no_rail_to_nothing() {
    let items = [kid("a", &day(1), "b"), kid("b", &day(2), "a"), at("free", &day(3))];
    let drawn = layout(&items);
    let mut ids: Vec<_> = drawn.iter().map(|r| r.0.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["a", "b", "free"]);
    assert!(!drawn.last().unwrap().3);
}

#[test]
fn stages_run_strongest_first() {
    let ids = [
        "idle",
        "busy",
        "checks",
        "pr",
        "done",
        "donePr",
        "ready",
        "ask",
        "merged",
        "ask2",
        "done2",
        "busyPr",
        "busyChecks",
        "doneMerged",
        "busyMerged",
    ];
    let items: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| at(id, &day(9 - (i as u32).min(8))))
        .collect();
    let got = staged(
        &items,
        Reading {
            done: &["done", "done2", "donePr", "doneMerged"],
            asking: &["ask", "ask2"],
            marks: &[
                ("checks", RUNNING),
                ("pr", OPEN),
                ("donePr", OPEN),
                ("ready", OPEN),
                ("merged", Mark::Merged),
                ("ask2", RUNNING),
                ("busyPr", OPEN),
                ("busyChecks", RUNNING),
                ("doneMerged", Mark::Merged),
                ("busyMerged", Mark::Merged),
            ],
            ..Default::default()
        },
    );
    assert_eq!(
        got,
        want(&[
            ("Asking", &["ask", "ask2"]),
            ("Completed", &["done", "done2"]),
            ("Idle", &["idle", "busy"]),
            ("UnreadPr", &["donePr"]),
            ("Pr", &["pr", "ready", "busyPr"]),
            ("Checks", &["checks", "busyChecks"]),
            ("Merged", &["merged", "doneMerged", "busyMerged"]),
        ])
    );
}

#[test]
fn lone_pr_stages_share_a_break_until_a_longer_one_cuts_it() {
    let items = [
        at("donePr", &day(6)),
        at("pr", &day(5)),
        at("pr2", &day(4)),
        at("checks", &day(3)),
        at("merged", &day(2)),
        at("idle", &day(1)),
    ];
    let marks = [
        ("donePr", OPEN),
        ("pr", OPEN),
        ("pr2", OPEN),
        ("checks", RUNNING),
        ("merged", Mark::Merged),
    ];
    let reading = || Reading {
        done: &["donePr"],
        marks: &marks,
        ..Default::default()
    };
    assert_eq!(
        staged(&items, reading()),
        want(&[
            ("Idle", &["idle"]),
            ("UnreadPr", &["donePr"]),
            ("Pr", &["pr", "pr2"]),
            ("Checks", &["checks", "merged"])
        ])
    );
    let without: Vec<_> = items.into_iter().filter(|i| !i.session_id.starts_with("pr")).collect();
    assert_eq!(
        staged(&without, reading()),
        want(&[("Idle", &["idle"]), ("UnreadPr", &["donePr", "checks", "merged"])])
    );
}

#[test]
fn asking_and_unread_share_a_break_when_each_is_one_row() {
    let items = [at("ask", &day(4)), at("done", &day(3)), at("idle", &day(2))];
    let got = staged(
        &items,
        Reading {
            asking: &["ask"],
            done: &["done"],
            ..Default::default()
        },
    );
    assert_eq!(got, want(&[("Asking", &["ask", "done"]), ("Idle", &["idle"])]));
}

#[test]
fn set_aside_and_stale_rows_sink_unless_something_under_them_moves() {
    let items = [
        aside(at("parked", &day(9))),
        kid("parkedKid", &day(9), "parked"),
        at("fresh", &day(8)),
        at("old", &day(1)),
        kid("kid", &day(9), "old"),
        kid("oldKid", &day(1), "old"),
        at("stale", &day(2)),
        at("gran", &day(1)),
        aside(kid("mid", &day(9), "gran")),
        kid("leaf", &day(9), "mid"),
    ];
    let got = staged(
        &items,
        Reading {
            now: "2026-01-10T00:00:00Z",
            done: &["parked"],
            ..Default::default()
        },
    );
    assert_eq!(
        got,
        want(&[
            ("Idle", &["parkedKid", "leaf", "fresh", "old", "kid", "gran"]),
            ("Aside", &["parked", "mid", "stale", "oldKid"]),
        ])
    );
}

#[test]
fn a_nest_goes_where_the_strongest_thing_in_it_belongs() {
    let items = [
        at("parent", &day(2)),
        kid("child", &day(1), "parent"),
        at("other", &day(3)),
    ];
    let got = staged(
        &items,
        Reading {
            asking: &["child"],
            ..Default::default()
        },
    );
    assert_eq!(got, want(&[("Asking", &["parent", "child"]), ("Idle", &["other"])]));
}

#[test]
fn under_three_rows_is_one_run_and_rows_are_what_is_counted() {
    let two = [at("ask", &day(2)), at("idle", &day(1))];
    assert_eq!(
        staged(
            &two,
            Reading {
                asking: &["ask"],
                ..Default::default()
            }
        ),
        want(&[("Asking", &["ask", "idle"])])
    );
    let three = [
        at("parent", &day(3)),
        kid("child", &day(2), "parent"),
        at("done", &day(1)),
    ];
    assert_eq!(
        staged(
            &three,
            Reading {
                done: &["done"],
                ..Default::default()
            }
        ),
        want(&[("Completed", &["done"]), ("Idle", &["parent", "child"])])
    );
}

#[test]
fn pins_lead_once_each_and_take_their_children() {
    let items = [
        at("newest", "2026-04-01T00:00:00Z"),
        pin(at("pinned", "2026-01-01T00:00:00Z")),
        kid("under", "2026-02-01T00:00:00Z", "pinned"),
        aside(kid("parked", "2026-02-01T00:00:00Z", "pinned")),
        pin(kid("own", "2026-01-02T00:00:00Z", "newest")),
    ];
    assert_eq!(
        staged(&items, Reading::default()),
        want(&[
            ("Pinned", &["own", "pinned", "under"]),
            ("Idle", &["newest"]),
            ("Aside", &["parked"])
        ])
    );
}

#[test]
fn the_settled_list_is_one_run_per_project_in_the_project_lists_order() {
    let project = |path: &str| crate::fixture::project(path);
    let items = [
        item("a1", &day(1), None, "/a"),
        item("loose", &day(9), None, "/loose"),
        pin(item("b1", &day(3), None, "/b")),
        item("elsewhere", &day(1), Some("a1"), "/b"),
        item("a2", &day(2), None, "/a"),
    ];
    assert_eq!(
        shape(&settled_groups(&refs(&items), &[project("/a"), project("/b")])),
        want(&[
            ("/a", &["a2", "a1", "elsewhere"]),
            ("/b", &["b1"]),
            ("/loose", &["loose"])
        ])
    );
}
