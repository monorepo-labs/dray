//! The reads' own rules, which `useChanges.ts` and `useRepo.ts` have no tests for.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use rune::Tx;
use ui_base::servers::SERVER_CONNECTED;
use ui_base::{App, Part, Reply, Value, json};

use crate::commit::SubTab;
use crate::reads::*;
use crate::{Changes, state};

thread_local! {
    static CALLS: RefCell<Vec<(String, Value)>> = const { RefCell::new(Vec::new()) };
    static ANSWER: RefCell<fn(&str, &Value) -> Reply> = const { RefCell::new(git) };
}

fn git(cmd: &str, args: &Value) -> Reply {
    let commit = |sha: usize| {
        json!({ "sha": sha.to_string(), "parent": null, "subject": "s", "body": "",
            "author": "A", "authorEmail": "", "authoredAt": "2026-01-01T00:00:00Z" })
    };
    Ok(match cmd {
        "changes_since" => json!({
            "base": args["baseline"], "head": args["head"].as_str().unwrap_or("now"),
            "files": [{ "path": "a.rs", "oldPath": null, "status": "modified", "added": 1, "removed": 0, "binary": false }],
            "added": 1, "removed": 0,
        }),
        "file_change" => json!({ "oldText": "a\n", "newText": "b\n", "unreadable": null }),
        "head_tree" => json!("tree"),
        "log_commits" => {
            let skip = args["skip"].as_u64().unwrap() as usize;
            // One row again after a page: a commit landed between the two reads.
            let from = skip.saturating_sub(1);
            json!(
                (from..from + if skip == 0 { 50 } else { 10 })
                    .map(commit)
                    .collect::<Vec<_>>()
            )
        }
        _ => return Err(json!("no")),
    })
}

fn broken(_: &str, _: &Value) -> Reply {
    Err(json!({ "message": "git said no" }))
}

fn app() -> App {
    let mut app = App::with_parts(&[&Changes]);
    let every = [
        "changes_since",
        "file_change",
        "head_tree",
        "log_commits",
        "log_branch_commits",
    ];
    app.answer_everywhere(&every, |cmd, args| {
        CALLS.with(|c| c.borrow_mut().push((cmd.into(), args.clone())));
        ANSWER.with(|a| *a.borrow())(cmd, args)
    });
    CALLS.with(|c| c.borrow_mut().clear());
    ANSWER.with(|a| *a.borrow_mut() = git);
    app
}

fn calls() -> usize {
    CALLS.with(|c| c.borrow().len())
}

fn want(baseline: &str, head: Option<&str>, revision: &str) -> Want {
    Want {
        cwd: "/repo".into(),
        baseline: Some(baseline.into()),
        head: head.map(Into::into),
        revision: revision.into(),
        active: true,
        busy: false,
    }
}

fn range(app: &mut App) -> &RangeRead {
    &state(app).reads.ranges[&("s".into(), Slot::Panel)]
}

#[test]
fn a_live_range_waits_out_the_gap_only_while_a_turn_runs() {
    let secs = Duration::from_secs;
    let debounce = Duration::from_millis(300);
    assert_eq!(wait_for(false, Some(secs(1))), debounce);
    assert_eq!(wait_for(true, Some(secs(1))), secs(14));
    assert_eq!(wait_for(true, Some(secs(20))), debounce);
    assert_eq!(wait_for(true, None), debounce);
}

#[test]
fn a_turn_starting_and_a_frozen_range_read_nothing_again() {
    let mut app = app();
    sync_range(&mut app, "s", Slot::Panel, want("a", None, "1"));
    assert_eq!(calls(), 1);
    let busy = Want {
        busy: true,
        ..want("a", None, "1")
    };
    sync_range(&mut app, "s", Slot::Panel, busy);
    sync_range(&mut app, "s", Slot::Panel, want("a", Some("b"), "2"));
    assert_eq!(calls(), 2, "the frozen range itself, once");
    sync_range(&mut app, "s", Slot::Panel, want("a", Some("b"), "3"));
    state(&mut app).reads.hide("s", &[Slot::Panel]);
    sync_range(&mut app, "s", Slot::Panel, want("a", Some("b"), "3"));
    assert_eq!(calls(), 2);
}

#[test]
fn a_hidden_range_reads_nothing() {
    let mut app = app();
    let hidden = Want {
        active: false,
        ..want("a", None, "1")
    };
    sync_range(&mut app, "s", Slot::Panel, hidden);
    assert_eq!(calls(), 0);
}

#[test]
fn the_same_two_trees_keep_the_object_they_had() {
    let mut app = app();
    sync_range(&mut app, "s", Slot::Panel, want("a", None, "1"));
    let first = range(&mut app).changes.clone().unwrap();
    read_range(&mut app, "s", Slot::Panel);
    assert_eq!(calls(), 2);
    assert!(Rc::ptr_eq(&first, range(&mut app).changes.as_ref().unwrap()));
}

#[test]
fn a_turn_ending_keeps_its_rows_until_the_frozen_read_lands() {
    let mut app = app();
    sync_range(&mut app, "s", Slot::Panel, want("a", None, "1"));
    ANSWER.with(|a| *a.borrow_mut() = broken);
    sync_range(&mut app, "s", Slot::Panel, want("a", Some("b"), "2"));
    let read = range(&mut app);
    assert_eq!(read.changes.as_ref().unwrap().head, "now");
    assert_eq!(read.error.as_deref(), Some("git said no"));
    // Another turn's rows are never left under this one.
    sync_range(&mut app, "s", Slot::Panel, want("c", None, "3"));
    assert!(range(&mut app).changes.is_none());
}

#[test]
fn twelve_change_sets_are_kept_and_the_oldest_goes() {
    let mut app = app();
    for i in 0..13 {
        sync_range(&mut app, "s", Slot::Panel, want(&format!("t{i}"), Some("h"), ""));
    }
    assert_eq!(calls(), 13);
    sync_range(&mut app, "s", Slot::Panel, want("t1", Some("h"), ""));
    assert_eq!(calls(), 13);
    sync_range(&mut app, "s", Slot::Panel, want("t0", Some("h"), ""));
    assert_eq!(calls(), 14);
}

fn file(path: &str) -> FileWant {
    FileWant {
        cwd: "/repo".into(),
        base: "a".into(),
        head: "b".into(),
        path: path.into(),
        enabled: true,
        ..FileWant::default()
    }
}

#[test]
fn a_file_is_fetched_once_and_only_when_its_row_is_open() {
    let mut app = app();
    let spot: Spot = ("s".into(), Some("a.rs".into()));
    sync_file(
        &mut app,
        spot.clone(),
        FileWant {
            enabled: false,
            ..file("a.rs")
        },
    );
    assert_eq!(calls(), 0);
    sync_file(&mut app, spot.clone(), file("a.rs"));
    let fold = ui_code::Press::Fold(0, ui_code::Way::All);
    state(&mut app).reads.files.get_mut(&spot).unwrap().opened.press(fold);
    close_file(&mut app, &spot);
    // A row that shuts forgets what was unfolded in it.
    assert_eq!(state(&mut app).reads.files[&spot].opened, ui_code::Opened::default());
    sync_file(&mut app, spot.clone(), file("a.rs"));
    // The Diff view reads the same two trees out of the same cache.
    sync_file(&mut app, ("s".into(), None), file("a.rs"));
    assert_eq!(calls(), 1);
    let file = state(&mut app).reads.files[&spot].loaded.clone().unwrap();
    assert_eq!((file.sides.old.as_deref(), &*file.sides.new), (Some("a\n"), "b\n"));
}

#[test]
fn file_contents_are_dropped_by_size_and_never_the_last() {
    fn big(_: &str, _: &Value) -> Reply {
        Ok(json!({ "oldText": "x".repeat(20 << 20), "newText": null, "unreadable": "too_large" }))
    }
    let mut app = app();
    ANSWER.with(|a| *a.borrow_mut() = big);
    let read = |app: &mut App, path: &str| sync_file(app, (path.into(), None), file(path));
    read(&mut app, "one");
    sync_file(&mut app, ("again".into(), None), file("one"));
    assert_eq!(calls(), 1);
    read(&mut app, "two");
    sync_file(&mut app, ("once more".into(), None), file("one"));
    assert_eq!(calls(), 3);
}

#[test]
fn a_page_is_added_once_and_a_repeated_commit_never() {
    let mut app = app();
    sync_log(&mut app, "s", LogKind::History, "/repo", true);
    let log = |app: &mut App| {
        let log = &state(app).reads.logs[&("s".into(), LogKind::History)];
        (log.commits.len(), log.has_more, log.settled)
    };
    assert_eq!(log(&mut app), (50, true, true));
    load_more(&mut app, "s", LogKind::History);
    assert_eq!(log(&mut app), (59, false, true));
    // Another folder's list starts from nothing.
    sync_log(&mut app, "s", LogKind::History, "/other", false);
    assert_eq!(log(&mut app), (0, false, false));
}

#[test]
fn what_a_dropped_server_missed_is_read_once_it_is_back() {
    fn lost(_: &str, _: &Value) -> Reply {
        Err(json!("box is not connected"))
    }
    let mut app = app();
    ANSWER.with(|a| *a.borrow_mut() = lost);
    let cwd = "dray://box/repo";
    let far = Want {
        cwd: cwd.into(),
        ..want("a", None, "1")
    };
    sync_range(&mut app, "s", Slot::Panel, far);
    sync_head(&mut app, "s", cwd);
    sync_log(&mut app, "s", LogKind::History, cwd, true);
    assert!(range(&mut app).error.is_some());
    assert!(
        !state(&mut app).reads.heads["s"].settled,
        "no answer isn't no repository"
    );
    assert_eq!(calls(), 3);
    ANSWER.with(|a| *a.borrow_mut() = git);
    let back =
        |app: &mut App, server| Changes.event_from(server, SERVER_CONNECTED, &Value::Null, app, &mut Tx::default());
    back(&mut app, "den");
    assert!(state(&mut app).reads.missed("s"), "not another server's");
    assert_eq!(calls(), 3);
    back(&mut app, "box");
    assert!(range(&mut app).error.is_none());
    assert_eq!(calls(), 4, "the lists wait out the debounce");
    assert!(!state(&mut app).reads.missed("s"), "all asked for");
    back(&mut app, "box");
    assert_eq!(calls(), 4);
    // Out of sight it waits to be shown, and is read then.
    let far = || Want {
        cwd: cwd.into(),
        ..want("b", None, "2")
    };
    ANSWER.with(|a| *a.borrow_mut() = lost);
    sync_range(&mut app, "s", Slot::Panel, far());
    state(&mut app).reads.hide("s", &[Slot::Panel]);
    ANSWER.with(|a| *a.borrow_mut() = git);
    back(&mut app, "box");
    assert_eq!(calls(), 5);
    sync_range(&mut app, "s", Slot::Panel, far());
    assert_eq!(calls(), 6);
}

#[test]
fn the_chord_steps_the_row_only_while_the_view_is_up() {
    let mut app = app();
    app.nav.session = Some("s".into());
    assert!(!crate::view::step(&mut app, 1));
    app.nav.page = ui_base::Page::Task;
    app.nav.view = ui_base::View::Changes;
    assert!(crate::view::step(&mut app, 1));
    assert!(crate::view::step(&mut app, 1));
    // Taken even at the end, where it moves nothing.
    assert!(crate::view::step(&mut app, 1));
    assert_eq!(state(&mut app).views["s"].tab(), Some(SubTab::History));
}

#[test]
fn a_chord_that_moves_nothing_leaves_the_tab_to_the_default() {
    let mut app = app();
    app.nav.session = Some("s".into());
    app.nav.page = ui_base::Page::Task;
    app.nav.view = ui_base::View::Changes;
    assert!(crate::view::step(&mut app, -1));
    assert!(state(&mut app).views.get("s").is_none_or(|v| v.tab().is_none()));
}

#[test]
fn a_message_folds_again_once_its_commit_is_left() {
    let mut app = app();
    app.nav.session = Some("s".into());
    app.nav.page = ui_base::Page::Task;
    app.nav.view = ui_base::View::Changes;
    let pose = crate::Pose {
        tab: Some(SubTab::History),
        commit: Some(git("log_commits", &json!({ "skip": 0 })).unwrap()[0].clone()),
        message: true,
        ..crate::Pose::default()
    };
    crate::pose(&mut app, "s", pose);
    assert!(state(&mut app).views["s"].unfolded());
    crate::view::step(&mut app, -1);
    assert!(!state(&mut app).views["s"].unfolded());
}

#[test]
fn branch_and_history_are_one_list_that_keeps_its_place() {
    let mut app = app();
    app.nav.session = Some("s".into());
    app.nav.page = ui_base::Page::Task;
    app.nav.view = ui_base::View::Changes;
    let pose = crate::Pose {
        tab: Some(SubTab::History),
        ..crate::Pose::default()
    };
    crate::pose(&mut app, "s", pose);
    let at = |app: &mut App| state(app).views["s"].scrolled();
    at(&mut app).set(120.0);
    crate::view::step(&mut app, -1);
    assert_eq!(at(&mut app).get(), 120.0);
    crate::view::step(&mut app, -1);
    assert_eq!(at(&mut app).get(), 0.0);
}

#[test]
fn a_file_that_leaves_the_list_is_let_go_and_the_panes_stays() {
    let mut app = app();
    for path in [Some("a.rs"), Some("b.rs"), None] {
        sync_file(&mut app, ("s".into(), path.map(Into::into)), file("a.rs"));
    }
    let reads = &mut state(&mut app).reads;
    reads.keep_files("s", &["b.rs".into()]);
    let mut left: Vec<_> = reads.files.keys().map(|(_, p)| p.clone()).collect();
    left.sort();
    assert_eq!(left, [None, Some("b.rs".into())]);
}

#[test]
fn another_file_in_the_pane_opens_folded() {
    let mut app = app();
    let spot: Spot = ("s".into(), None);
    sync_file(&mut app, spot.clone(), file("a.rs"));
    let version = |app: &mut App| {
        let (key, opened) = state(app).reads.files[&spot].version();
        (key.to_string(), opened)
    };
    let shut = version(&mut app);
    let fold = ui_code::Press::Fold(0, ui_code::Way::All);
    state(&mut app).reads.files.get_mut(&spot).unwrap().opened.press(fold);
    assert_ne!(version(&mut app), shut);
    sync_file(&mut app, spot.clone(), file("b.rs"));
    assert_eq!(version(&mut app).1, shut.1);
}
