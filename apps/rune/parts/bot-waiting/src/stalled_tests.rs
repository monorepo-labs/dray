//! `lib/stalled.test.ts`, case for case. `fixLine`'s are bot-tasks', which
//! draws the line, and `fixAskDone`'s are `ui_base::to_task`'s.

use ui_base::dray_core::store::TaskNeed;
use ui_base::json;
use ui_base::store::fixture::session_json;
use ui_base::store::time::rfc3339;
use ui_base::to_task::FixAsk;

use super::*;

const T0: i64 = 1_794_477_600_000;

fn item(id: &str, at: i64) -> SessionIndexItem {
    serde_json::from_value(session_json(id, id, &rfc3339(at), json!({}))).expect("an item")
}

fn child(id: &str, parent: &str, at: i64) -> SessionIndexItem {
    SessionIndexItem {
        parent_session_id: Some(parent.into()),
        ..item(id, at)
    }
}

fn row(item: &SessionIndexItem) -> CrewRow<'_> {
    CrewRow {
        item,
        busy: false,
        asking: false,
        unread: false,
        background: false,
        serving: Vec::new(),
        parent: None,
    }
}

fn pr(more: ui_base::Value) -> PrMark {
    let mut mark = json!({
        "number": 908, "url": "", "headRefName": "b", "isDraft": false, "state": "OPEN",
        "checksState": "CLEAR", "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN",
        "reviewDecision": null,
    });
    if let (Some(mark), ui_base::Value::Object(more)) = (mark.as_object_mut(), more) {
        mark.extend(more);
    }
    serde_json::from_value(mark).expect("a mark")
}

type Since = HashMap<String, i64>;

/// One task `a`, last touched at [`T0`], on `mark`, whose read is fresh.
fn one(mark: Option<&PrMark>, seen: &mut Since, now: i64) -> Option<Stall> {
    let a = item("a", T0);
    stalled_tasks(&[row(&a)], |_| mark, seen, now, |_| true).pop()
}

fn judge(rows: &[CrewRow], now: i64) -> Vec<Stall> {
    stalled_tasks(rows, |_| None, &mut Since::new(), now, |_| true)
}

fn ids(stalls: &[Stall]) -> Vec<&str> {
    stalls.iter().map(Stall::id).collect()
}

#[test]
fn waits_two_minutes_before_calling_an_idle_task_stalled() {
    assert_eq!(STALL_MS, 2 * 60_000);
    let a = item("a", T0);
    assert!(judge(&[row(&a)], T0 + STALL_MS - 1).is_empty());
    assert_eq!(judge(&[row(&a)], T0 + STALL_MS)[0].kind, Kind::Waiting);
}

#[test]
fn skips_a_task_that_is_working_asking_or_set_aside() {
    let (a, b, d) = (item("a", T0), item("b", T0), item("d", T0));
    let c = SessionIndexItem {
        aside: true,
        ..item("c", T0)
    };
    let limited = SessionIndexItem {
        continue_at: Some(rfc3339(T0)),
        ..item("e", T0)
    };
    let mut rows = [row(&a), row(&b), row(&c), row(&d), row(&limited)];
    (rows[0].busy, rows[1].asking, rows[3].background) = (true, true, true);
    let now = T0 + 2 * STALL_MS;
    assert!(judge(&rows, now).is_empty());
    let conflict = pr(json!({ "mergeable": "CONFLICTING" }));
    assert!(stalled_tasks(&rows, |_| Some(&conflict), &mut Since::new(), now, |_| true).is_empty());
}

/// "The dev app is running, try it": the server is for the reader.
#[test]
fn calls_a_task_left_only_serving_stalled() {
    let a = item("a", T0);
    let mut row = row(&a);
    row.serving = vec![1420];
    assert_eq!(judge(&[row], T0 + STALL_MS)[0].kind, Kind::Waiting);
}

#[test]
fn counts_a_pr_already_ready_from_the_tasks_last_activity() {
    let ready = pr(json!({}));
    assert!(one(Some(&ready), &mut Since::new(), T0 + STALL_MS - 1).is_none());
    let s = one(Some(&ready), &mut Since::new(), T0 + STALL_MS).expect("a stall");
    assert_eq!((s.kind, s.since), (Kind::Ready, T0));
}

#[test]
fn counts_a_pr_seen_turning_ready_from_when_it_turned() {
    let mut seen = Since::new();
    let blocked = pr(json!({ "mergeStateStatus": "BLOCKED" }));
    // Blocked but idle long enough: waiting on the reader, not ready.
    let s = one(Some(&blocked), &mut seen, T0 + STALL_MS).expect("a stall");
    assert_eq!(s.kind, Kind::Waiting);
    let turned = T0 + STALL_MS + 1000;
    let ready = pr(json!({}));
    assert!(one(Some(&ready), &mut seen, turned).is_none());
    let s = one(Some(&ready), &mut seen, turned + STALL_MS).expect("a stall");
    assert_eq!((s.kind, s.since), (Kind::Ready, turned));
}

/// A draft waits on the reader's look, so the bot hears "waiting", never "ready to merge".
#[test]
fn never_calls_a_draft_ready_even_once_it_is_clean() {
    for more in [
        json!({ "isDraft": true, "mergeStateStatus": "DRAFT" }),
        json!({ "isDraft": true }),
    ] {
        let s = one(Some(&pr(more)), &mut Since::new(), T0 + STALL_MS).expect("a stall");
        assert_eq!(s.kind, Kind::Waiting);
    }
}

#[test]
fn keeps_a_ready_pr_on_the_card_checking_while_github_recomputes_it() {
    let mut seen = Since::new();
    let (ready, unknown) = (pr(json!({})), pr(json!({ "mergeable": "UNKNOWN" })));
    let mut at = |mark| one(Some(mark), &mut seen, T0 + STALL_MS).expect("a stall");
    let was = at(&ready);
    assert_eq!((was.kind, was.checking), (Kind::Ready, false));
    let checking = at(&unknown);
    assert_eq!((checking.kind, checking.checking), (Kind::Ready, true));
    assert_eq!((checking.key, checking.since), (was.key, T0));
    let back = at(&ready);
    assert_eq!((back.checking, back.since), (false, T0));
}

#[test]
fn draws_nothing_for_a_pr_first_seen_unknown_or_last_seen_not_ready() {
    let unknown = pr(json!({ "mergeable": "UNKNOWN" }));
    assert!(one(Some(&unknown), &mut Since::new(), T0 + STALL_MS).is_none());
    let mut seen = Since::new();
    one(
        Some(&pr(json!({ "mergeStateStatus": "BLOCKED" }))),
        &mut seen,
        T0 + STALL_MS,
    );
    assert!(one(Some(&unknown), &mut seen, T0 + STALL_MS).is_none());
}

#[test]
fn never_carries_one_prs_readiness_to_another_on_the_same_task() {
    let mut seen = Since::new();
    let s = one(Some(&pr(json!({}))), &mut seen, T0 + STALL_MS).expect("a stall");
    assert_eq!(s.kind, Kind::Ready);
    let other = pr(json!({ "number": 909, "mergeable": "UNKNOWN" }));
    assert!(one(Some(&other), &mut seen, T0 + STALL_MS).is_none());
}

#[test]
fn leaves_a_task_whose_checks_are_still_running_alone() {
    let running = pr(json!({ "checksState": "RUNNING", "mergeStateStatus": "BLOCKED" }));
    assert!(one(Some(&running), &mut Since::new(), T0 + 2 * STALL_MS).is_none());
}

#[test]
fn hands_what_the_task_can_mend_to_the_bot_with_the_problem_at_once() {
    let at = |more, now| one(Some(&pr(more)), &mut Since::new(), now);
    let mut keys = HashSet::new();
    for (more, says) in [
        (json!({ "mergeable": "CONFLICTING" }), "PR #908 has merge conflicts."),
        (json!({ "checksState": "FAILING" }), "PR #908 has failing checks."),
        (
            json!({ "mergeStateStatus": "BEHIND" }),
            "PR #908 is behind its base branch.",
        ),
        (
            json!({ "reviewDecision": "CHANGES_REQUESTED", "mergeStateStatus": "BLOCKED" }),
            "A review on PR #908 asked for changes.",
        ),
    ] {
        let s = at(more, T0).expect("a stall");
        assert_eq!(s.kind, Kind::Fix);
        assert_eq!(s.problem.as_ref().map(|(p, _)| p.as_str()), Some(says));
        assert!(keys.insert(s.key));
    }
    assert!(at(json!({ "state": "MERGED" }), T0).is_none());
    let blocked = json!({ "reviewDecision": "REVIEW_REQUIRED", "mergeStateStatus": "BLOCKED" });
    assert!(at(blocked.clone(), T0).is_none());
    assert_eq!(at(blocked, T0 + STALL_MS).expect("a stall").kind, Kind::Waiting);
}

#[test]
fn reads_a_drafts_failing_checks_as_the_draft_waiting_on_the_reader_never_a_fix() {
    let draft = pr(json!({ "isDraft": true, "checksState": "FAILING", "mergeStateStatus": "DRAFT" }));
    assert!(one(Some(&draft), &mut Since::new(), T0).is_none());
    let s = one(Some(&draft), &mut Since::new(), T0 + STALL_MS).expect("a stall");
    assert_eq!((s.kind, s.problem), (Kind::Waiting, None));
    let conflict = pr(json!({ "isDraft": true, "checksState": "FAILING", "mergeable": "CONFLICTING" }));
    assert_eq!(
        one(Some(&conflict), &mut Since::new(), T0).expect("a stall").kind,
        Kind::Fix
    );
    let ask = FixAsk {
        pr: 908,
        status: "checksFailing".into(),
        at: T0,
    };
    assert!(ask.done(&draft));
}

/// The words the asks are filed under are the ones their end is told by.
#[test]
fn a_fix_is_filed_under_the_word_its_pr_goes_by() {
    for more in [
        json!({ "mergeable": "CONFLICTING" }),
        json!({ "checksState": "FAILING" }),
        json!({ "mergeStateStatus": "BEHIND" }),
        json!({ "reviewDecision": "CHANGES_REQUESTED", "mergeStateStatus": "BLOCKED" }),
    ] {
        let mark = pr(more);
        let (_, word) = one(Some(&mark), &mut Since::new(), T0)
            .and_then(|s| s.problem)
            .expect("a fix");
        let ask = FixAsk {
            pr: 908,
            status: word.into(),
            at: T0,
        };
        assert!(!ask.done(&mark), "{word}");
    }
}

#[test]
fn waits_out_the_stall_on_a_fix_judged_by_a_mark_older_than_the_tasks_last_move() {
    let failing = pr(json!({ "checksState": "FAILING" }));
    let a = item("a", T0);
    let at = |now| stalled_tasks(&[row(&a)], |_| Some(&failing), &mut Since::new(), now, |_| false);
    assert!(at(T0 + 60_000).is_empty());
    assert_eq!(at(T0 + STALL_MS)[0].kind, Kind::Fix);
}

fn needs(id: &str, text: &str, at: i64) -> SessionIndexItem {
    SessionIndexItem {
        need: Some(TaskNeed {
            text: text.into(),
            at: rfc3339(at),
        }),
        ..item(id, T0)
    }
}

#[test]
fn reads_a_need_only_where_the_bot_wrote_it_since_the_task_moved() {
    let stall = |a: SessionIndexItem| judge(&[row(&a)], T0 + STALL_MS).remove(0);
    let bare = stall(item("a", T0));
    assert!(!on_card(&bare) && need_line(&bare).is_none());
    let said = stall(needs("a", "Pick one", T0 + 1000));
    assert!(on_card(&said));
    assert_eq!(need_line(&said), Some("Pick one"));
    assert_eq!(need_line(&stall(needs("a", "Pick one", T0 - 1000))), None);
    assert!(on_card(
        &one(Some(&pr(json!({}))), &mut Since::new(), T0 + STALL_MS).expect("a stall")
    ));
    let conflict = pr(json!({ "mergeable": "CONFLICTING" }));
    assert!(!on_card(&one(Some(&conflict), &mut Since::new(), T0).expect("a stall")));
}

#[test]
fn counts_the_cards_rows_alone() {
    let (a, d) = (needs("a", "Pick one", T0 + 1000), needs("d", "Pick one", T0 + 1000));
    let (b, c, e) = (item("b", T0), item("c", T0), item("e", T0));
    let rows = [row(&a), row(&b), row(&c), row(&e), row(&d)];
    let conflict = pr(json!({ "mergeable": "CONFLICTING" }));
    let failing = pr(json!({ "checksState": "FAILING" }));
    let pr_of = |r: &CrewRow| match r.item.session_id.as_str() {
        "b" => Some(&conflict),
        "c" => Some(&failing),
        _ => None,
    };
    let stalls = stalled_tasks(&rows, pr_of, &mut Since::new(), T0 + STALL_MS, |_| true);
    assert_eq!(stalls.len(), 5);
    let shown = |dismissed: &[&str]| -> Vec<String> {
        let rows = card_rows(&stalls, dismissed);
        rows.iter().map(|s| s.id().to_string()).collect()
    };
    assert_eq!(shown(&[]), ["a", "d"]);
    let first = stalls.iter().find(|s| s.id() == "a").expect("a's");
    assert_eq!(shown(&[&first.key]), ["d"]);
}

#[test]
fn leaves_out_a_task_waiting_on_a_child_of_its_own_and_its_ancestors() {
    let later = T0 + 10 * STALL_MS;
    let task = item("task", T0);
    let tester = child("tester", "task", T0);
    let busy = |item| CrewRow {
        busy: true,
        ..row(item)
    };
    // The tester is working: the task waits on it, not on the reader.
    assert!(judge(&[row(&task), busy(&tester)], later).is_empty());
    let background = CrewRow {
        background: true,
        ..row(&tester)
    };
    assert!(judge(&[row(&task), background], later).is_empty());
    // Two levels down: the task waits on its child's child.
    let sub = child("sub", "task", T0);
    let deep = child("tester", "sub", T0);
    assert!(judge(&[row(&task), row(&sub), busy(&deep)], later).is_empty());
    // The tester finished after the task last moved: its report is on its way.
    let done = T0 + 9 * STALL_MS;
    let reported = child("tester", "task", done);
    let rows = [row(&task), row(&reported)];
    assert!(judge(&rows, done + STALL_MS - 1).is_empty());
    // A report that never lands holds the task one stall wait at most.
    assert_eq!(ids(&judge(&rows, done + STALL_MS)), ["task"]);
    // It landed and the task moved since: judged as any idle task. The tester
    // waits on the task and is never stalled.
    let moved = item("task", done + 1);
    let now = done + 1 + STALL_MS;
    assert_eq!(ids(&judge(&[row(&moved), row(&reported)], now)), ["task"]);
    // A subtask's own pull request to mend still goes to the bot; a ready one
    // waits on the task, never on the reader's card.
    let (c, r) = (child("c", "task", T0), child("r", "task", T0));
    let conflict = pr(json!({ "mergeable": "CONFLICTING" }));
    let ready = pr(json!({ "number": 9 }));
    let pr_of = |row: &CrewRow| match row.item.session_id.as_str() {
        "c" => Some(&conflict),
        "r" => Some(&ready),
        _ => None,
    };
    let stalls = stalled_tasks(&[row(&moved), row(&c), row(&r)], pr_of, &mut Since::new(), now, |_| {
        true
    });
    let mut kinds: Vec<_> = stalls.iter().map(|s| (s.id(), s.kind)).collect();
    kinds.sort_by_key(|(id, _)| *id);
    assert_eq!(kinds, [("c", Kind::Fix), ("task", Kind::Waiting)]);
    let asking = CrewRow {
        asking: true,
        ..row(&tester)
    };
    let held = waiting_on_children(&[row(&task), asking], later);
    assert_eq!(held, HashSet::from(["task"]));
}

#[test]
fn hands_each_stall_to_the_banner_once() {
    let mut seen = HashSet::new();
    let (a, b) = (item("a", T0), item("b", T0));
    let stalls = judge(&[row(&a), row(&b)], T0 + STALL_MS);
    let stalls: Vec<&Stall> = stalls.iter().collect();
    assert_eq!(fresh_stalls(&mut seen, &stalls), 2);
    assert_eq!(fresh_stalls(&mut seen, &stalls), 0);
}

#[test]
fn says_its_age_the_way_an_inbox_row_does() {
    let at = rfc3339(T0);
    assert_eq!(compact_age(&at, T0 + 45 * 60_000), "45m");
    assert_eq!(compact_age(&at, T0 + 150 * 60_000), "2h");
    assert_eq!(compact_age(&at, T0 + 50 * 3_600_000), "2d");
    // Never "0m", and a stamp nobody can read is now.
    assert_eq!(compact_age(&at, T0), "1m");
    assert_eq!(compact_age("", T0), "1m");
}

#[test]
fn names_a_new_stall_once_the_task_moves() {
    let (a, b) = (item("a", T0), item("a", T0 + 1000));
    let first = judge(&[row(&a)], T0 + STALL_MS).remove(0);
    let next = judge(&[row(&b)], T0 + 2 * STALL_MS).remove(0);
    assert_ne!(first.key, next.key);
}

#[test]
fn keeps_one_key_for_a_fix_across_checks_so_it_is_nudged_once() {
    let conflict = pr(json!({ "mergeable": "CONFLICTING" }));
    let key = |now| one(Some(&conflict), &mut Since::new(), now).expect("a stall").key;
    assert_eq!(key(T0), key(T0 + 60_000));
}

#[test]
fn a_need_is_drawn_on_a_ready_pr_and_never_on_a_fix() {
    let need = |text: &str, more| {
        let a = needs("a", text, T0 + 1000);
        let mark = pr(more);
        let of = stalled_tasks(&[row(&a)], |_| Some(&mark), &mut Since::new(), T0 + STALL_MS, |_| true);
        need_line(&of[0]).map(str::to_string)
    };
    let hints = "Try the ⌥ hints in the dev app first";
    assert_eq!(need(hints, json!({})).as_deref(), Some(hints));
    assert_eq!(need("", json!({})), None);
    assert_eq!(need("Fix the checks", json!({ "checksState": "FAILING" })), None);
}
