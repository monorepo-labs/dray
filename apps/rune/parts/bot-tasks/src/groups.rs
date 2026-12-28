//! Which heading a task files under, and in what order (`TasksPanel.tsx`).

use std::collections::{HashMap, HashSet};

use ui_base::dray_core::github::PrMark;
use ui_prs::{PrStatus, pr_status, ready_to_merge};

use ui_base::store::crew::CrewRow;

/// What the reader acts on first, in the order the groups are drawn. Not the
/// sidebar's order, which leads with working.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Pinned,
    Asking,
    Ready,
    /// Checks running or waiting on review: likely to pass on its own.
    Soon,
    Idle,
    Busy,
    Aside,
}

impl State {
    /// Set aside takes none: its faded rows already say it.
    pub fn label(self) -> Option<&'static str> {
        Some(match self {
            State::Pinned => "Pinned",
            State::Asking => "Needs you",
            State::Ready => "Ready to merge",
            State::Soon => "Almost ready",
            State::Idle => "Idle",
            State::Busy => "Working",
            State::Aside => return None,
        })
    }
}

/// The PR's state wins over working, since Merge is what the reader came for.
/// Failing checks, conflicts and changes requested are the task's to mend, so
/// they file with idle.
fn state(row: &CrewRow, pr: Option<&PrMark>) -> State {
    let status = pr.map(pr_status);
    if row.asking {
        State::Asking
    } else if pr.and_then(ready_to_merge) == Some(true) {
        State::Ready
    } else if pr.is_some_and(|p| !p.is_draft)
        && matches!(
            status,
            Some(PrStatus::ChecksRunning | PrStatus::NeedsReview | PrStatus::Unknown)
        )
    {
        State::Soon
    } else if row.busy || row.background {
        State::Busy
    } else {
        State::Idle
    }
}

/// Listed tasks, and each one's subtasks by its id. A subtask whose parent is
/// not listed files as a task.
pub fn nest<'r, 'a>(rows: &'r [CrewRow<'a>]) -> (Vec<&'r CrewRow<'a>>, HashMap<&'a str, Vec<&'r CrewRow<'a>>>) {
    let listed: HashSet<&str> = rows.iter().map(|r| r.item.session_id.as_str()).collect();
    let mut kids: HashMap<&str, Vec<&CrewRow>> = HashMap::new();
    let mut top = Vec::new();
    for row in rows {
        match row.parent.filter(|p| listed.contains(p)) {
            Some(parent) => kids.entry(parent).or_default().push(row),
            None => top.push(row),
        }
    }
    (top, kids)
}

/// Subtasks drawn before "Show all N".
pub const SUBTASKS_SHOWN: usize = 5;

/// The subtasks listed while the rest are folded away, in the order they came:
/// the first few, and every one that is working or needs the reader. One left
/// only serving is neither: a subtask waits on its parent.
pub fn folded<'r, 'a, 'p>(
    under: &[&'r CrewRow<'a>],
    kids: &HashMap<&'a str, Vec<&'r CrewRow<'a>>>,
    pr_of: impl Fn(&CrewRow<'a>) -> Option<&'p PrMark>,
) -> Vec<&'r CrewRow<'a>> {
    let rows = under.iter().enumerate();
    let kept = rows.filter(|(i, row)| *i < SUBTASKS_SHOWN || live(row, kids, &pr_of));
    kept.map(|(_, row)| *row).collect()
}

/// A row also counts for what is under it, which would be hidden with it.
fn live<'a, 'p>(
    row: &CrewRow<'a>,
    kids: &HashMap<&'a str, Vec<&CrewRow<'a>>>,
    pr_of: &impl Fn(&CrewRow<'a>) -> Option<&'p PrMark>,
) -> bool {
    let under = kids.get(row.item.session_id.as_str());
    row.asking
        || row.busy
        || row.background
        || pr_of(row).and_then(ready_to_merge) == Some(true)
        || under.is_some_and(|under| under.iter().any(|kid| live(kid, kids, pr_of)))
}

/// The pinned rows, then one group per state that has rows, set aside last.
/// Setting aside unpins, so a row is never both.
pub fn groups<'r, 'a, 'p>(
    rows: &[&'r CrewRow<'a>],
    pr_of: impl Fn(&CrewRow<'a>) -> Option<&'p PrMark>,
) -> Vec<(State, Vec<&'r CrewRow<'a>>)> {
    let mut ranked: Vec<_> = rows.iter().map(|r| (state(r, pr_of(r)), *r)).collect();
    // Within Pinned and set aside, rows still go by what they are doing.
    ranked.sort_by_key(|(state, _)| *state);
    let mut out: Vec<(State, Vec<&CrewRow>)> = Vec::new();
    for (state, row) in ranked {
        let at = match row.item {
            i if i.aside => State::Aside,
            i if i.pinned => State::Pinned,
            _ => state,
        };
        match out.iter_mut().find(|(s, _)| *s == at) {
            Some((_, rows)) => rows.push(row),
            None => out.push((at, vec![row])),
        }
    }
    out.sort_by_key(|(state, _)| *state);
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub working: usize,
    pub ready: usize,
    /// Waiting on CI. Apart from the rest since it moves on its own.
    pub checks: usize,
    /// Needs you, waiting on review, idle.
    pub other: usize,
}

/// What the bot composer's status counts. Set-aside tasks count nowhere, and
/// one with only a background task is idle: it counts tasks, not what runs
/// under them.
pub fn counts<'a, 'p>(rows: &[CrewRow<'a>], pr_of: impl Fn(&CrewRow<'a>) -> Option<&'p PrMark>) -> Counts {
    let mut counts = Counts::default();
    for row in rows.iter().filter(|r| !r.item.aside) {
        let pr = pr_of(row);
        *match state(row, pr) {
            State::Ready => &mut counts.ready,
            State::Soon if pr.map(pr_status) == Some(PrStatus::ChecksRunning) => &mut counts.checks,
            State::Busy if row.busy => &mut counts.working,
            _ => &mut counts.other,
        } += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use ui_base::dray_core::store::SessionIndexItem;
    use ui_base::store::fixture::session_json;

    use super::*;

    fn item(id: &str, flags: Value) -> SessionIndexItem {
        serde_json::from_value(session_json(id, id, "2026-09-01T00:00:00Z", flags)).expect("a session")
    }

    /// `is` holds any of `busy`, `asking` and `background`.
    fn row<'a>(item: &'a SessionIndexItem, is: &str) -> CrewRow<'a> {
        CrewRow {
            item,
            busy: is.contains("busy"),
            asking: is.contains("asking"),
            unread: false,
            background: is.contains("background"),
            serving: Vec::new(),
            parent: None,
        }
    }

    /// Each task's id, what it is doing, its flags and its PR's fields.
    type Case = (&'static str, &'static str, Value, Option<Value>);

    fn case(id: &'static str, is: &'static str) -> Case {
        (id, is, json!({}), None)
    }

    fn with(cases: &[Case], check: impl Fn(&[CrewRow], &dyn Fn(&CrewRow) -> Option<&'static PrMark>)) {
        let items: Vec<_> = cases.iter().map(|(id, _, flags, _)| item(id, flags.clone())).collect();
        let rows: Vec<_> = items.iter().zip(cases).map(|(i, c)| row(i, c.1)).collect();
        // Leaked so the closure can be named; a test process is short.
        let prs: &'static HashMap<String, PrMark> = Box::leak(Box::new(
            cases
                .iter()
                .filter_map(|(id, _, _, pr)| Some((id.to_string(), crate::pr::fixture(1, pr.clone()?))))
                .collect(),
        ));
        check(&rows, &|r| prs.get(&r.item.session_id));
    }

    fn filed(cases: &[Case], want: &[(State, &[&str])]) {
        with(cases, |rows, pr_of| {
            let (top, _) = nest(rows);
            let got = groups(&top, pr_of);
            let got: Vec<(State, Vec<&str>)> = got
                .iter()
                .map(|(s, rows)| (*s, rows.iter().map(|r| r.item.session_id.as_str()).collect()))
                .collect();
            let want: Vec<(State, Vec<&str>)> = want.iter().map(|(s, ids)| (*s, ids.to_vec())).collect();
            assert_eq!(got, want);
        });
    }

    #[test]
    fn files_subtasks_under_their_parent_at_any_depth_and_an_orphan_as_a_task() {
        let items = ["t", "sub", "deep", "orphan"].map(|id| item(id, json!({})));
        let mut rows: Vec<_> = items.iter().map(|i| row(i, "")).collect();
        for (at, parent) in [(1, "t"), (2, "sub"), (3, "gone")] {
            rows[at].parent = Some(parent);
        }
        let (top, kids) = nest(&rows);
        let ids = |rows: &[&CrewRow]| rows.iter().map(|r| r.item.session_id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&top), ["t", "orphan"]);
        assert_eq!(ids(&kids["t"]), ["sub"]);
        assert_eq!(ids(&kids["sub"]), ["deep"]);
    }

    /// The rows left of `n` subtasks once folded, each of `is` being `(which, what it does)`
    /// and `under` a further row under one of them.
    fn left(n: usize, is: &[(usize, &str)], under: Option<(usize, &str)>) -> Vec<usize> {
        let items: Vec<_> = (0..=n).map(|i| item(&i.to_string(), json!({}))).collect();
        let what = |i| is.iter().find(|(at, _)| *at == i).map_or("", |(_, is)| is);
        let rows: Vec<_> = items[..n].iter().enumerate().map(|(i, it)| row(it, what(i))).collect();
        let deep = under.map(|(at, is)| (rows[at].item.session_id.as_str(), row(&items[n], is)));
        let kids = deep.iter().map(|(up, row)| (*up, vec![row])).collect();
        let kept = folded(&rows.iter().collect::<Vec<_>>(), &kids, |_| None);
        kept.iter().map(|r| r.item.session_id.parse().unwrap()).collect()
    }

    #[test]
    fn folds_subtasks_past_the_first_five() {
        assert_eq!(left(5, &[], None), [0, 1, 2, 3, 4]);
        assert_eq!(left(40, &[], None), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn keeps_a_working_or_asking_subtask_where_it_is_on_top_of_the_five() {
        let is = [(1, "busy"), (9, "asking"), (20, "busy"), (39, "background")];
        assert_eq!(left(40, &is, None), [0, 1, 2, 3, 4, 9, 20, 39]);
    }

    #[test]
    fn keeps_a_subtask_ready_to_merge_and_folds_one_whose_checks_run() {
        let mut cases: Vec<_> = ["a", "b", "c", "d", "e", "f"].map(|id| case(id, "")).into();
        cases.push(prd("ready", "", json!({})));
        let running = json!({ "checksState": "RUNNING", "mergeStateStatus": "BLOCKED" });
        cases.push(prd("running", "", running));
        with(&cases, |rows, pr_of| {
            let kept = folded(&rows.iter().collect::<Vec<_>>(), &HashMap::new(), pr_of);
            let kept: Vec<_> = kept.iter().map(|r| r.item.session_id.as_str()).collect();
            assert_eq!(kept, ["a", "b", "c", "d", "e", "ready"]);
        });
    }

    #[test]
    fn keeps_a_subtask_with_something_live_under_it() {
        assert_eq!(left(40, &[], Some((30, "asking"))), [0, 1, 2, 3, 4, 30]);
        assert_eq!(left(40, &[], Some((30, ""))), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn splits_even_a_two_row_list_a_waiting_task_above_a_newer_idle_one() {
        filed(
            &[case("idle", ""), case("ask", "asking")],
            &[(State::Asking, &["ask"]), (State::Idle, &["idle"])],
        );
    }

    #[test]
    fn groups_by_state_idle_above_working_set_aside_last() {
        filed(
            &[
                case("idle1", ""),
                case("busy", "busy"),
                case("idle2", ""),
                case("ask", "asking"),
                ("old", "", json!({ "aside": true }), None),
            ],
            &[
                (State::Asking, &["ask"]),
                (State::Idle, &["idle1", "idle2"]),
                (State::Busy, &["busy"]),
                (State::Aside, &["old"]),
            ],
        );
    }

    #[test]
    fn files_a_task_with_background_work_under_working() {
        filed(
            &[
                case("idle1", ""),
                case("idle2", ""),
                case("bg", "background"),
                case("busy", "busy"),
            ],
            &[(State::Idle, &["idle1", "idle2"]), (State::Busy, &["bg", "busy"])],
        );
    }

    #[test]
    fn draws_no_group_for_a_state_with_no_rows() {
        filed(&[], &[]);
        filed(&[case("busy", "busy")], &[(State::Busy, &["busy"])]);
    }

    #[test]
    fn leads_pinned_rows_out_of_the_groups() {
        filed(
            &[
                ("pin", "", json!({ "pinned": true }), None),
                case("idle", ""),
                case("busy", "busy"),
            ],
            &[
                (State::Pinned, &["pin"]),
                (State::Idle, &["idle"]),
                (State::Busy, &["busy"]),
            ],
        );
    }

    fn prd(id: &'static str, is: &'static str, pr: Value) -> Case {
        (id, is, json!({}), Some(pr))
    }

    #[test]
    fn leads_with_needs_you_then_ready_then_about_to_be_then_idle_then_working() {
        filed(
            &[
                case("busy", "busy"),
                prd(
                    "failing",
                    "",
                    json!({ "checksState": "FAILING", "mergeStateStatus": "BLOCKED" }),
                ),
                prd(
                    "merged",
                    "",
                    json!({ "state": "MERGED", "mergeable": null, "mergeStateStatus": null }),
                ),
                prd(
                    "running",
                    "",
                    json!({ "checksState": "RUNNING", "mergeStateStatus": "BLOCKED" }),
                ),
                prd("draft", "", json!({ "isDraft": true, "checksState": "RUNNING" })),
                prd("readyBusy", "busy", json!({})),
                prd("ready", "", json!({})),
                prd(
                    "review",
                    "",
                    json!({ "reviewDecision": "REVIEW_REQUIRED", "mergeStateStatus": "BLOCKED" }),
                ),
                case("ask", "asking"),
            ],
            &[
                (State::Asking, &["ask"]),
                (State::Ready, &["readyBusy", "ready"]),
                (State::Soon, &["running", "review"]),
                (State::Idle, &["failing", "merged", "draft"]),
                (State::Busy, &["busy"]),
            ],
        );
    }

    #[test]
    fn counts_working_ready_and_checks_apart_and_the_rest_as_extras_aside_left_out() {
        let running = json!({ "checksState": "RUNNING", "mergeStateStatus": "BLOCKED" });
        let cases = [
            case("busy", "busy"),
            prd("readyBusy", "busy", json!({})),
            prd("ready", "", json!({})),
            prd("running", "", running.clone()),
            prd("runningBusy", "busy", running),
            prd(
                "failing",
                "",
                json!({ "checksState": "FAILING", "mergeStateStatus": "BLOCKED" }),
            ),
            case("ask", "asking busy"),
            case("bg", "background"),
            case("idle", ""),
            ("aside", "busy", json!({ "aside": true }), None),
        ];
        with(&cases, |rows, pr_of| {
            let want = Counts {
                working: 1,
                ready: 2,
                checks: 2,
                other: 4,
            };
            assert_eq!(counts(rows, pr_of), want);
        });
    }

    #[test]
    fn counts_nothing_for_only_set_aside_tasks() {
        with(&[("a", "", json!({ "aside": true }), None)], |rows, pr_of| {
            assert_eq!(counts(rows, pr_of), Counts::default());
        });
    }
}
