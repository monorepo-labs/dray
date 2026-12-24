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

fn names<'a>(items: &[&'a SessionIndexItem]) -> Vec<&'a str> {
    items.iter().map(|i| i.session_id.as_str()).collect()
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
fn every_row_is_seen_whatever_it_is_doing_and_none_where_undrawn() {
    let items = [item("a", None), item("b", Some("a")), item("c", Some("a"))];
    let quiet = Told::default().rows(&items, "a");
    assert_eq!(seen(&quiet, true), ["b", "c"]);
    let live = Told {
        asking: &["b"],
        ..Told::default()
    };
    assert_eq!(seen(&live.rows(&items, "a"), true), ["b", "c"]);
    assert!(seen(&quiet, false).is_empty());
}

fn hidden() -> Vec<SessionIndexItem> {
    vec![
        item("a", None),
        with("review", Some("a"), json!({ "hidden": true })),
        item("shown", Some("a")),
        with("orphan", Some("gone"), json!({ "hidden": true })),
    ]
}

fn ops() -> Bot {
    serde_json::from_value(json!({ "id": "b", "name": "Ops", "path": "/h/bots/b", "created": "" })).expect("a bot")
}

fn listed(items: &[SessionIndexItem], bots: &[Bot]) -> Vec<String> {
    let shown = in_sidebar(items, bots, &refs(items));
    shown.iter().map(|i| i.session_id.clone()).collect()
}

#[test]
fn the_sidebar_leaves_out_a_hidden_child_and_a_bots_own_chat() {
    let mut items = hidden();
    assert_eq!(listed(&items, &[]), ["a", "shown", "orphan"]);
    items.push(with("chat", None, json!({ "cwd": "/h/bots/b" })));
    assert_eq!(listed(&items, &[ops()]), ["a", "shown", "orphan"]);
}

#[test]
fn a_filter_that_drops_the_parent_does_not_loose_its_hidden_child() {
    let items = hidden();
    let shown = in_sidebar(&items[1..], &[], &refs(&items));
    assert_eq!(names(&shown), ["shown", "orphan"]);
}

#[test]
fn a_bots_settled_chat_stays_in_the_history() {
    let settled = [with("old", None, json!({ "cwd": "/h/bots/b", "archived": true }))];
    assert_eq!(listed(&settled, &[ops()]), ["old"]);
}

#[test]
fn an_adopted_child_is_its_adopters_everywhere() {
    let mut items = hidden();
    let sub = |by: &str| with("sub", Some("settled-task"), json!({ "hidden": true, "adoptedBy": by }));
    items.push(sub("a"));
    assert_eq!(listed(&items, &[]), ["a", "shown", "orphan"]);
    assert_eq!(names(&hidden_children(&items, "a")), ["review", "sub"]);
    items[4] = sub("review");
    assert_eq!(
        with_hidden_asks(&refs(&items), ["sub"]),
        HashSet::from(["a", "review", "sub"])
    );
}

#[test]
fn a_settled_hidden_child_is_out_of_the_settled_list_too() {
    let settled = [
        with("a", None, json!({ "archived": true })),
        with("review", Some("a"), json!({ "hidden": true, "archived": true })),
    ];
    assert_eq!(listed(&settled, &[]), ["a"]);
}

#[test]
fn a_hidden_child_is_in_its_parents_crew_and_its_cascade() {
    let items = hidden();
    assert!(crew(&items, "a").contains(&"review"));
    assert_eq!(names(&hidden_children(&items, "a")), ["review"]);
}

#[test]
fn a_hidden_asker_lights_its_ancestors_and_no_one_elses() {
    let mut items = hidden();
    items.push(with("sub", Some("review"), json!({ "hidden": true })));
    let lit = |id| with_hidden_asks(&refs(&items), [id]);
    assert_eq!(lit("sub"), HashSet::from(["a", "review", "sub"]));
    assert_eq!(lit("shown"), HashSet::from(["shown"]));
}

#[test]
fn a_hidden_sessions_finish_is_its_parents_to_report_and_its_cards_are_not() {
    let hidden = with("h", Some("p"), json!({ "hidden": true }));
    let shown = item("v", Some("p"));
    assert!(left_to_parent(Some(&hidden), Some(News::Completed)));
    assert!(left_to_parent(Some(&hidden), Some(News::PrReady)));
    assert!(!left_to_parent(Some(&hidden), Some(News::Asking)));
    assert!(!left_to_parent(Some(&hidden), None));
    assert!(!left_to_parent(Some(&shown), Some(News::Completed)));
    assert!(!left_to_parent(None, Some(News::Completed)));
}

fn counted(items: &[SessionIndexItem], told: Told, of: &str) -> Option<Kids> {
    told.read(|heard| kids(&refs(items), heard, |_| true).get(of).copied())
}

#[test]
fn unsettled_children_are_counted_and_one_mid_turn_is_said() {
    let hide = || json!({ "hidden": true });
    let items = [
        item("bot", None),
        item("t1", Some("bot")),
        item("t2", Some("bot")),
        with("c1", Some("t1"), hide()),
        with("c2", Some("t1"), hide()),
        with("c3", Some("t2"), json!({ "hidden": true, "archived": true })),
        with("r", Some("t2"), json!({ "routineRun": "routine" })),
    ];
    let told = || Told {
        status: &[("c2", SessionStatus::InProgress)],
        ..Told::default()
    };
    let some = |count, working| Some(Kids { count, working });
    assert_eq!(counted(&items, told(), "bot"), some(2, false));
    assert_eq!(counted(&items, told(), "t1"), some(2, true));
    assert_eq!(counted(&items, told(), "t2"), None, "settled children and routine runs");
}

#[test]
fn a_child_on_a_card_is_not_working() {
    let items = [item("t", None), item("c", Some("t"))];
    let told = Told {
        status: &[("c", SessionStatus::InProgress)],
        asking: &["c"],
        ..Told::default()
    };
    assert_eq!(
        counted(&items, told, "t"),
        Some(Kids {
            count: 1,
            working: false
        })
    );
}

#[test]
fn only_the_children_let_through_are_counted() {
    let items = [
        item("t", None),
        item("shown", Some("t")),
        with("hid", Some("t"), json!({ "hidden": true })),
    ];
    let count = Told::default().read(|heard| kids(&refs(&items), heard, |i| i.hidden)["t"].count);
    assert_eq!(count, 1);
}

#[test]
fn a_child_of_a_settled_parent_counts_under_its_adopter() {
    let items = [
        item("bot", None),
        with("t", Some("bot"), json!({ "archived": true })),
        with("c", Some("t"), json!({ "adoptedBy": "bot" })),
    ];
    assert_eq!(counted(&items, Told::default(), "bot").unwrap().count, 1);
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

fn row(id: &str, more: Value) -> Value {
    session_json(id, id, "2026-09-01T00:00:00Z", more)
}

fn bot() -> Value {
    json!([{ "id": "b", "name": "Bot", "path": "/bots/b", "created": "2026-09-01T00:00:00Z" }])
}

#[test]
fn a_session_speaks_only_in_its_own_space_and_a_hidden_one_through_its_parent() {
    let mut store = Store::default();
    store.land_sessions(json!([
        row("a", json!({ "projectPath": "/work" })),
        row("kid", json!({ "projectPath": "/work", "hidden": true })),
    ]));
    let mut work = serde_json::to_value(crate::fixture::project("/work")).unwrap();
    work["space"] = "Work".into();
    store.land_projects(json!([work]));
    assert!(store.may_announce("a", None, Some("Work")));
    assert!(!store.may_announce("a", None, Some("Play")));
    assert!(!store.may_announce("nobody", None, Some("Work")));
    assert!(store.may_announce("nobody", None, None));
    assert!(!store.may_announce("kid", Some(News::Completed), None));
    assert!(store.may_announce("kid", Some(News::Asking), None));
}

#[test]
fn a_settled_bot_chat_stays_in_the_history() {
    let mut store = Store::default();
    store.land_sessions(json!([row("chat", json!({ "cwd": "/bots/b" }))]));
    store.land_bots(bot());
    assert!(store.listed_sessions().is_empty());
    assert!(store.listed_settled().is_none());
    store.land_settled(json!([
        row("old", json!({ "cwd": "/bots/b", "archived": true })),
        row(
            "kid",
            json!({ "archived": true, "hidden": true, "parentSessionId": "old" })
        ),
    ]));
    let settled = store.listed_settled().unwrap();
    let settled: Vec<_> = settled.iter().map(|i| i.session_id.as_str()).collect();
    assert_eq!(settled, ["old"]);
}

#[test]
fn a_failed_read_empties_this_machines_bots_and_keeps_anothers_unless_it_has_none() {
    let mut store = Store::default();
    store.land_bots(bot());
    store.servers.remotes.insert("vps".into(), Default::default());
    let far = json!([{ "id": "f", "name": "Far", "path": "dray://vps/bots/f", "created": "" }]);
    store.land_bots_of("vps", far);
    let names = |store: &Store| store.bots.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    store.bots_refused(crate::LOCAL, "gone");
    store.bots_refused("vps", "timed out");
    assert_eq!(names(&store), ["Far"]);
    store.bots_refused("vps", "unknown command");
    assert!(store.bots.is_empty());
}

#[test]
fn a_routines_run_is_left_out() {
    let items = [
        item("a", None),
        with("run", Some("a"), json!({ "routineRun": "routine" })),
    ];
    assert!(crew(&items, "a").is_empty());
}
