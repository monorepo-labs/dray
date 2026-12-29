//! The card driven as the reader drives it, and what the server is asked.

use rune::{Key, KeyEvent, Mods, Runtime};
use ui_base::{Value, json, reply as reply_of};

use super::*;
use crate::testing::{BOT, World, drive, heard, hold, merged};

fn need(text: &str) -> Value {
    json!({ "need": { "text": text, "at": "2026-01-01T11:30:00Z" } })
}

/// One task waiting on the reader, and one with a pull request ready to merge.
fn two() -> World {
    let mut world = World::new(&[
        ("plan", need("Approve the plan"), json!(null)),
        ("ship", json!({}), json!({})),
    ]);
    world.answers("bot_task_reply", Ok(json!("It wants a yes.")));
    world.wait(5);
    world
}

fn ask(world: &mut World, id: &str, text: &str, context: Value) {
    let asked = json!([{
        "id": id, "sessionId": BOT, "text": text, "context": context, "source": "filed",
        "eventId": "e1", "askedAt": "2026-01-01T11:00:00Z",
    }]);
    world.event("questions_changed", &json!({ "sessionId": BOT, "questions": asked }));
}

fn press(rt: &mut Runtime<App>, key: Key) {
    let mods = Mods::default();
    rt.key(KeyEvent { key, mods });
    rt.frame(0.0);
}

fn click(rt: &mut Runtime<App>, key: &str) {
    rt.click(key);
    rt.frame(0.0);
}

fn open(rt: &Runtime<App>) -> Option<&str> {
    state(&rt.state).card.open.as_deref()
}

fn opened(rt: &Runtime<App>) -> Vec<(String, bool)> {
    let of = |a: &Action| match a {
        Action::OpenTask { id, alone } => Some((id.clone(), *alone)),
        _ => None,
    };
    heard(&rt.state).iter().filter_map(of).collect()
}

/// The end of a row's merge: pressed, then confirmed.
fn merge(rt: &mut Runtime<App>, run: &str) {
    click(rt, &format!("{run}/merge"));
    click(rt, &format!("{run}/confirm"));
}

#[test]
fn a_click_opens_the_bots_reply_under_the_row_and_a_second_shuts_it() {
    let world = two();
    let log = world.log();
    let mut rt = drive(world);
    click(&mut rt, "waiting/plan");
    assert_eq!(open(&rt), Some("plan"));
    let (cmd, args) = log.last();
    assert_eq!(cmd, "bot_task_reply");
    assert_eq!(args, json!({ "sessionId": BOT, "taskId": "plan" }));
    assert!(rt.find("waiting/plan/reply-text").is_some());
    // One at a time.
    click(&mut rt, "waiting/ship");
    assert_eq!(open(&rt), Some("ship"));
    click(&mut rt, "waiting/ship");
    assert_eq!(open(&rt), None);
    assert!(state(&rt.state).card.read.is_none());
    assert!(opened(&rt).is_empty());
}

#[test]
fn enter_opens_a_row_and_space_does_not() {
    let mut rt = drive(two());
    // Past the card's own Dismiss.
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    assert_eq!(state(&rt.state).card.on_row.as_deref(), Some("plan"));
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(open(&rt), None);
    press(&mut rt, Key::Enter);
    assert_eq!(open(&rt), Some("plan"));
    // Whatever is held with it.
    let held = |cmd| Mods {
        cmd,
        ctrl: !cmd,
        ..Mods::default()
    };
    for mods in [held(true), held(false)] {
        let was = open(&rt).map(str::to_string);
        rt.key(KeyEvent { key: Key::Enter, mods });
        rt.frame(0.0);
        assert_ne!(open(&rt), was.as_deref());
    }
    assert!(opened(&rt).is_empty());
    // On its Reply, both are the button's, and the row stays as it is.
    press(&mut rt, Key::Tab);
    assert_eq!(state(&rt.state).card.on_row, None);
    assert_eq!(state(&rt.state).card.within.as_deref(), Some("plan"));
    press(&mut rt, Key::Text(" ".into()));
    assert!(reply_of(&rt.state, BOT).is_some());
    assert_eq!(open(&rt), Some("plan"));
}

#[test]
fn a_mod_click_on_the_row_and_open_task_open_it() {
    let mut rt = drive(two());
    click(&mut rt, "waiting/plan/open");
    hold(&mut rt, true);
    click(&mut rt, "waiting/plan");
    click(&mut rt, "waiting/plan/open");
    hold(&mut rt, false);
    let to = |alone| ("plan".to_string(), alone);
    assert_eq!(opened(&rt), [to(false), to(false), to(true)]);
    assert_eq!(open(&rt), None);
}

#[test]
fn reply_puts_the_task_in_the_composer_with_what_it_needs() {
    let mut rt = drive(two());
    click(&mut rt, "waiting/plan/reply");
    let to = ReplyRef {
        event_id: None,
        text: "plan".into(),
        question_id: None,
        task_id: Some("plan".into()),
        need: Some("Approve the plan".into()),
    };
    assert_eq!(reply_of(&rt.state, BOT), Some(&to));
    assert!(heard(&rt.state).contains(&Action::FocusComposer));
    click(&mut rt, "waiting/ship/reply");
    assert_eq!(reply_of(&rt.state, BOT).and_then(|r| r.need.clone()), None);
    assert_eq!(open(&rt), None);
}

#[test]
fn a_swipe_right_over_a_row_replies_to_it_and_opens_nothing() {
    let mut rt = drive(two());
    let rect = |rt: &Runtime<App>, key: &str| rt.presented(key).expect("it is drawn").0;
    let [x, y, wide, tall] = rect(&rt, "waiting/plan");
    let middle = (x + wide / 2.0, y + tall / 2.0);
    let sweep = |rt: &mut Runtime<App>, wheels: usize| {
        for _ in 0..wheels {
            rt.wheel_xy(middle.0, middle.1, 10.0, 0.0);
            rt.frame(1.0 / 60.0);
        }
    };
    sweep(&mut rt, 4);
    assert_eq!(reply_of(&rt.state, BOT), None, "not far enough");
    assert!(rect(&rt, "waiting/plan")[0] > x, "it slides");
    let glyph = rect(&rt, "swipe");
    assert!((glyph[1] + glyph[3] / 2.0 - middle.1).abs() < 1.5, "beside the fingers");
    sweep(&mut rt, 8);
    let to = reply_of(&rt.state, BOT).expect("a reply");
    assert_eq!(
        (to.task_id.as_deref(), to.need.as_deref()),
        (Some("plan"), Some("Approve the plan"))
    );
    assert!(heard(&rt.state).contains(&Action::FocusComposer));
    assert_eq!(open(&rt), None);
}

#[test]
fn no_reply_shuts_the_row_and_opens_its_task() {
    for none in [Ok(Value::Null), Ok(json!("")), Err(json!("unknown command"))] {
        let mut world = two();
        world.answers("bot_task_reply", none);
        let mut rt = drive(world);
        click(&mut rt, "waiting/plan");
        assert_eq!(open(&rt), None);
        assert_eq!(opened(&rt), [("plan".to_string(), false)]);
    }
}

#[test]
fn a_reply_that_never_comes_gives_way_to_the_task_and_a_late_one_is_dropped() {
    let mut world = two();
    world.answers("bot_task_reply", rune_waiting());
    let mut rt = drive(world);
    click(&mut rt, "waiting/plan");
    assert_eq!(open(&rt), Some("plan"));
    assert!(rt.find("wide").is_some());
    let turn = state(&rt.state).reads;
    // The clock of an earlier opening is not this one's.
    reply::land(&mut rt.state, turn - 1, None, &mut Tx::default());
    assert_eq!(open(&rt), Some("plan"));
    reply::land(&mut rt.state, turn, None, &mut Tx::default());
    assert_eq!(open(&rt), None);
    assert_eq!(opened(&rt).len(), 1);
    reply::land(&mut rt.state, turn, Some("Late".into()), &mut Tx::default());
    assert!(state(&rt.state).card.read.is_none());
}

fn rune_waiting() -> ui_base::Reply {
    ui_base::snapshot::WAITING
}

#[test]
fn a_question_opens_on_the_message_it_was_asked_in() {
    let mut world = two();
    ask(&mut world, "q", "Ship it?", json!(" All green. "));
    let mut rt = drive(world);
    assert!(rt.find("waiting/q/context").is_none());
    click(&mut rt, "waiting/q");
    assert!(rt.find("waiting/q/context").is_some());
    click(&mut rt, "waiting/q/reply");
    let to = reply_of(&rt.state, BOT).expect("a reply");
    assert_eq!(
        (to.question_id.as_deref(), to.event_id.as_deref()),
        (Some("q"), Some("e1"))
    );
    assert_eq!((to.text.as_str(), to.task_id.as_ref()), ("Ship it?", None));
    // With nothing more to say than the question, it opens on nothing.
    for context in [json!("Ship it?"), json!("  "), json!(null)] {
        let mut world = two();
        ask(&mut world, "q", "Ship it?", context);
        let mut rt = drive(world);
        click(&mut rt, "waiting/q");
        assert_eq!(open(&rt), Some("q"));
        assert!(rt.find("waiting/q/context").is_none());
    }
}

#[test]
fn a_question_is_dismissed_on_its_own_and_everything_at_once() {
    let mut world = two();
    ask(&mut world, "q", "Ship it?", json!(null));
    let log = world.log();
    let mut rt = drive(world);
    click(&mut rt, "waiting/q/dismiss");
    assert_eq!(
        log.last(),
        ("dismiss_question".into(), json!({ "sessionId": BOT, "id": "q" }))
    );
    assert!(rt.find("waiting/q").is_none());
    assert!(rt.find("waiting/plan").is_some());

    let mut world = two();
    ask(&mut world, "q", "Ship it?", json!(null));
    let log = world.log();
    let mut rt = drive(world);
    click(&mut rt, "waiting/dismiss");
    assert!(rt.find("waiting").is_none());
    assert_eq!(log.last().0, "dismiss_question");
    assert_eq!(crate::watch::keys(&rt.state, DISMISSED).len(), 2);
}

#[test]
fn a_dismissed_task_is_back_once_it_changes_and_stalls_again() {
    let mut world = two();
    let keys = shown(&world.app, BOT).iter().map(|s| s.key.clone()).collect();
    keep(&mut world.app, DISMISSED, keys, DISMISSED_CAP);
    assert!(draw(&world.app, BOT).is_none());
    let again = json!({
        "modified": "2026-01-01T12:01:00Z", "need": { "text": "Still?", "at": "2026-01-01T12:02:00Z" },
    });
    world.change("plan", again);
    world.wait(5);
    let ids: Vec<_> = shown(&world.app, BOT).iter().map(|s| s.id().to_string()).collect();
    assert_eq!(ids, ["plan"]);
}

#[test]
fn past_five_rows_the_rest_wait_behind_show_more() {
    let ids: Vec<String> = (0..7).map(|n| format!("t{n}")).collect();
    let tasks: Vec<_> = ids
        .iter()
        .map(|id| (id.as_str(), need("Say so"), json!(null)))
        .collect();
    let mut world = World::new(&tasks);
    world.wait(5);
    let mut rt = drive(world);
    let rows = |rt: &Runtime<App>| {
        ids.iter()
            .filter(|id| rt.find(&format!("waiting/{id}")).is_some())
            .count()
    };
    assert_eq!(rows(&rt), 5);
    assert!(!rt.find_all_by_role("button", "Show 2 more").is_empty());
    click(&mut rt, "waiting/more");
    assert_eq!(rows(&rt), 7);
    assert!(!rt.find_all_by_role("button", "Show less").is_empty());
    click(&mut rt, "waiting/more");
    assert_eq!(rows(&rt), 5);
}

/// Or an answer with nothing in it would open the task, and leave the split.
#[test]
fn a_row_left_open_behind_a_split_is_let_go() {
    let mut rt = drive(two());
    click(&mut rt, "waiting/plan");
    assert!(state(&rt.state).card.read.is_some());
    rt.state.nav.group = Some("split".into());
    crate::watch::look(&mut rt.state, &mut Tx::default());
    assert_eq!(open(&rt), None);
    assert!(state(&rt.state).card.read.is_none());
}

#[test]
fn another_chat_and_a_split_draw_no_card() {
    let mut world = two();
    assert!(draw(&world.app, BOT).is_some());
    assert!(draw(&world.app, "plan").is_none());
    world.app.nav.session = Some("plan".into());
    world.look();
    assert!(draw(&world.app, BOT).is_none());
    assert!(draw(&world.app, "plan").is_none());
}

#[test]
fn a_question_on_a_task_draws_the_card_there_too() {
    let mut world = two();
    let asked = json!([{
        "id": "q", "sessionId": "plan", "text": "Which one?", "context": null, "source": "filed",
        "eventId": null, "askedAt": "2026-01-01T11:00:00Z",
    }]);
    world.event("questions_changed", &json!({ "sessionId": "plan", "questions": asked }));
    world.app.nav.session = Some("plan".into());
    let rt = drive(world);
    assert!(rt.find("waiting/q").is_some());
    assert!(rt.find("waiting/ship").is_none());
}

/// A task with a tree of its own and a pull request ready to merge.
fn landing(more: Value) -> World {
    let own = json!({ "worktreeName": "ship", "cwd": "/home/ada/dray/.claude/worktrees/ship" });
    let mut world = World::new(&[("ship", merged(own, more), json!({ "headRefName": "b-ship" }))]);
    world.answers("merge_pr", Ok(Value::Null));
    let settled = json!({ "archived": true, "parentSessionId": BOT });
    let row = ui_base::store::fixture::session_json("ship", "Ship", "2026-01-01T11:00:00Z", settled);
    world.answers("set_session_flags", Ok(row));
    world.answers(
        "worktree_disposition",
        Ok(json!({ "exists": true, "changedFiles": 0, "unpushedCommits": 0, "unchecked": false })),
    );
    world.wait(5);
    world
}

#[test]
fn a_merge_settles_its_task_and_tidies_the_tree_away() {
    let world = landing(json!({}));
    let log = world.log();
    let mut rt = drive(world);
    let before = log.cmds().len();
    merge(&mut rt, "waiting/ship#7");
    let cmds = &log.cmds()[before..];
    let ours = ["merge_pr", "set_session_flags", "worktree_disposition"];
    let asked: Vec<_> = cmds.iter().filter(|c| ours.contains(&c.as_str())).collect();
    assert_eq!(asked, ours);
    assert_eq!(open(&rt), None);
    assert_eq!(deleted(&rt), Some(("ship".into(), false, false)));
}

#[test]
fn a_tree_with_work_in_it_or_that_nobody_could_check_is_asked_about() {
    let held = json!({ "exists": true, "changedFiles": 2, "unpushedCommits": 0, "unchecked": false });
    for tree in [Ok(held), Err(json!("timed out"))] {
        let mut world = landing(json!({}));
        world.answers("worktree_disposition", tree);
        let mut rt = drive(world);
        merge(&mut rt, "waiting/ship#7");
        assert_eq!(deleted(&rt), Some(("ship".into(), true, false)));
    }
}

#[test]
fn one_on_a_machine_out_of_reach_merges_by_its_repo_and_is_settled_there() {
    let mut world = World::new(&[]);
    let at = "2026-01-01T11:00:00Z";
    let item = ui_base::store::fixture::session_json("far", "Far", at, json!({ "parentSessionId": BOT }));
    let pr = json!({
        "number": 4, "url": "https://github.com/acme/site/pull/4", "headRefName": "x", "isDraft": false,
        "state": "OPEN", "checksState": "CLEAR", "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN",
        "reviewDecision": null,
    });
    let row = json!({
        "key": "far-1", "kind": "ready", "checking": false, "since": 1, "need": null, "pr": pr,
        "item": item, "machine": "Studio", "offline": true,
    });
    let cards = json!([{
        "botId": world.app.store.bots[0].id, "chatId": BOT, "tasks": 1, "fixes": [], "judged": [], "rows": [row],
    }]);
    world.answers("bot_stalls", Ok(cards.clone()));
    world.answers("merge_pr", Ok(Value::Null));
    world.event("live_state", &json!({ "stalls": cards }));
    let log = world.log();
    let mut rt = drive(world);
    assert!(rt.find("waiting/far/offline").is_some());
    assert!(rt.find("waiting/far/open").is_none());
    merge(&mut rt, "waiting/far#4");
    let sent = json!({ "cwd": "github:acme/site", "number": 4, "method": "squash", "settle": "far" });
    assert_eq!(log.last(), ("merge_pr".into(), sent));
}

fn deleted(rt: &Runtime<App>) -> Option<(String, bool, bool)> {
    heard(&rt.state).into_iter().find_map(|a| match a {
        Action::DeleteWorktree { session, ask, quiet } => Some((session, ask, quiet)),
        _ => None,
    })
}

#[test]
fn a_refused_merge_says_so_and_settles_nothing() {
    let mut world = landing(json!({}));
    world.answers("merge_pr", Err(json!("Not mergeable")));
    let log = world.log();
    let mut rt = drive(world);
    merge(&mut rt, "waiting/ship#7");
    assert!(rt.find("waiting/ship#7/failed").is_some());
    assert!(!log.cmds().contains(&"set_session_flags".to_string()));
}
