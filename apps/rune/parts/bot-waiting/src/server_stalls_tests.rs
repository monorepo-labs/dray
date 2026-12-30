//! `lib/serverStalls.test.ts`, case for case.

use ui_base::store::fixture::session_json;
use ui_base::store::place::{LOCAL, server_of};

use super::*;
use crate::stalled::need_line;

const MODIFIED: &str = "2026-11-12T10:00:00Z";

fn item(id: &str, more: Value) -> SessionIndexItem {
    let mut at = json!({ "cwd": "/r", "projectPath": "/r", "modified": MODIFIED });
    if let (Some(at), Value::Object(more)) = (at.as_object_mut(), more) {
        at.extend(more);
    }
    serde_json::from_value(session_json(id, id, MODIFIED, at)).expect("an item")
}

fn own(id: &str) -> SessionIndexItem {
    item(id, json!({}))
}

fn crew(item: &SessionIndexItem) -> CrewRow<'_> {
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

fn stall_of(item: SessionIndexItem) -> StallRow {
    StallRow {
        key: format!("{}:waiting:{MODIFIED}", item.session_id),
        kind: StallKind::Waiting,
        checking: false,
        since: 1,
        need: None,
        pr: None,
        item,
        machine: None,
        offline: false,
        repo: None,
    }
}

fn stall(id: &str) -> StallRow {
    stall_of(own(id))
}

fn card(rows: Vec<StallRow>) -> BotStalls {
    BotStalls {
        bot_id: "b".into(),
        chat_id: "c".into(),
        tasks: rows.len() as u32,
        fixes: Vec::new(),
        judged: rows.iter().map(|r| r.item.session_id.clone()).collect(),
        last_known: Vec::new(),
        rows,
    }
}

fn shown(rows: Vec<StallRow>, held: &[CrewRow]) -> Vec<Stall> {
    server_card(Some(&card(rows)), held, LOCAL, &[])
}

fn ids(stalls: &[Stall]) -> Vec<&str> {
    stalls.iter().map(Stall::id).collect()
}

#[test]
fn draws_a_held_task_from_its_own_row_in_the_servers_order_with_its_need() {
    let mine = item("a", json!({ "title": "Mine" }));
    let b = own("b");
    let answer = StallRow {
        need: Some("Answer it".into()),
        ..stall("a")
    };
    let stalls = shown(vec![answer, stall("b")], &[crew(&b), crew(&mine)]);
    assert_eq!(ids(&stalls), ["a", "b"]);
    assert_eq!(stalls[0].task.item.title, "Mine");
    assert_eq!(stalls[0].key, format!("a:waiting:{MODIFIED}"));
    assert_eq!(need_line(&stalls[0]), Some("Answer it"));
    assert_eq!(need_line(&stalls[1]), None);
    assert!(stalls[0].offline.is_none());
}

#[test]
fn leaves_out_a_subtask_an_older_server_still_sends_held_here_or_not() {
    let under = |id| item(id, json!({ "parentSessionId": "a" }));
    let (a, sub) = (own("a"), under("sub"));
    let rows = vec![stall("a"), stall_of(under("sub")), stall_of(under("far"))];
    assert_eq!(ids(&shown(rows, &[crew(&a), crew(&sub)])), ["a"]);
}

#[test]
fn leaves_out_a_subtask_whose_parent_was_judged_but_has_no_row() {
    let sub = stall_of(item("sub", json!({ "parentSessionId": "busy" })));
    let mut card = card(vec![sub]);
    card.judged.push("busy".into());
    assert!(server_card(Some(&card), &[], LOCAL, &[]).is_empty());
}

#[test]
fn drops_a_task_that_moved_since_the_server_judged_it() {
    let a = item("a", json!({ "modified": "2026-11-12T10:05:00Z" }));
    let b = own("b");
    let busy = CrewRow { busy: true, ..crew(&b) };
    assert!(shown(vec![stall("a"), stall("b")], &[crew(&a), busy]).is_empty());
}

#[test]
fn leaves_out_a_task_set_aside_or_settled_here_while_its_machine_is_down() {
    let flag = |session: &str, aside, archived| HeldFlag {
        session_id: session.into(),
        aside: Some(aside),
        archived: Some(archived),
        ..HeldFlag::default()
    };
    let flags = [
        flag("a", true, false),
        flag("far", false, true),
        flag("b", false, false),
    ];
    let far = StallRow {
        machine: Some("boat".into()),
        ..stall("far")
    };
    let (a, b) = (own("a"), own("b"));
    let rows = card(vec![stall("a"), far, stall("b")]);
    let stalls = server_card(Some(&rows), &[crew(&a), crew(&b)], "vps", &flags);
    assert_eq!(ids(&stalls), ["b"]);
    // Landed, and the bot's server not yet read it again.
    let aside = item("a", json!({ "aside": true }));
    assert!(shown(vec![stall("a")], &[crew(&aside)]).is_empty());
}

#[test]
fn keeps_a_ready_row_checking_and_never_mergeable() {
    let a = own("a");
    let row = StallRow {
        kind: StallKind::Ready,
        checking: true,
        ..stall("a")
    };
    let stalls = shown(vec![row], &[crew(&a)]);
    assert!(stalls[0].kind == Kind::Ready && stalls[0].checking);
}

#[test]
fn draws_a_task_on_a_machine_out_of_reach_as_offline_off_any_known_server() {
    let far = |offline, machine: Option<&str>| {
        let row = StallRow {
            machine: machine.map(Into::into),
            offline,
            ..stall("far")
        };
        shown(vec![row], &[]).remove(0)
    };
    let s = far(true, Some("boat"));
    assert_eq!(s.offline.as_deref(), Some("boat is offline"));
    assert_eq!(server_of(&s.task.item.cwd), "machine:boat");
    let says = |s: Stall| s.offline.expect("a reason");
    assert_eq!(says(far(false, Some("boat"))), "boat is not connected here");
    assert_eq!(says(far(true, None)), "Its machine is offline");
}

#[test]
fn merges_a_task_it_cannot_reach_through_the_bots_server_by_repo() {
    let pr: ui_prs::PrMark = serde_json::from_value(json!({
        "number": 7, "url": "https://github.com/acme/widgets/pull/7", "headRefName": "b",
        "isDraft": false, "state": "OPEN", "checksState": "CLEAR", "mergeable": "MERGEABLE",
        "mergeStateStatus": "CLEAN", "reviewDecision": null,
    }))
    .expect("a mark");
    let row = |id: &str, machine: Option<&str>| StallRow {
        kind: StallKind::Ready,
        machine: machine.map(Into::into),
        pr: Some(pr.clone()),
        ..stall(id)
    };
    let far = server_card(Some(&card(vec![row("far", Some("boat"))])), &[], "srv", &[]);
    let via = Via {
        server: "srv".into(),
        repo: "acme/widgets".into(),
    };
    assert_eq!(far[0].via, Some(via));
    let a = own("a");
    let held = server_card(Some(&card(vec![row("a", None)])), &[crew(&a)], "srv", &[]);
    assert_eq!(held[0].via, None);
}

#[test]
fn draws_nothing_for_a_bot_with_no_card() {
    let a = own("a");
    assert!(server_card(None, &[crew(&a)], LOCAL, &[]).is_empty());
}

fn of_bot(bot: &str, row: &str) -> BotStalls {
    BotStalls {
        bot_id: bot.into(),
        ..card(vec![stall(row)])
    }
}

fn first<'c>(cards: &'c Cards, bot: &str) -> Option<&'c str> {
    let held = cards.of("srv")??;
    let card = held.iter().find(|c| c.bot_id == bot)?;
    Some(card.rows[0].item.session_id.as_str())
}

#[test]
fn keeps_a_bots_newer_card_when_the_reply_was_overtaken_and_takes_the_rest() {
    let mut cards = Cards::default();
    assert!(cards.asks("srv"));
    assert!(!cards.asks("srv"));
    cards.changed("srv", of_bot("A", "a2"));
    cards.land("srv", Ok(json!([of_bot("A", "a1"), of_bot("B", "b1")])));
    assert_eq!(first(&cards, "A"), Some("a2"));
    assert_eq!(first(&cards, "B"), Some("b1"));
    assert!(!cards.asks("srv"));
}

#[test]
fn a_whole_snapshot_voids_the_reply_it_overtook() {
    let mut cards = Cards::default();
    cards.asks("srv");
    cards.connected("srv", &json!({ "stalls": [of_bot("A", "a2")] }));
    cards.land("srv", Ok(json!([of_bot("A", "a1")])));
    assert_eq!(first(&cards, "A"), Some("a2"));
}

#[test]
fn a_server_too_old_to_judge_is_told_from_one_that_could_not_be_reached() {
    let mut cards = Cards::default();
    cards.asks("srv");
    cards.land("srv", Err(json!("timed out")));
    assert!(cards.of("srv").is_none() && cards.asks("srv"));
    cards.land("srv", Err(json!("unknown command `bot_stalls`")));
    assert!(matches!(cards.of("srv"), Some(None)));
    // A connect to one says so by leaving them out.
    cards.connected("old", &json!({}));
    assert!(matches!(cards.of("old"), Some(None)));
    // One card this build cannot read costs that bot's alone.
    cards.connected("srv", &json!({ "stalls": [{ "botId": 1 }, of_bot("B", "b1")] }));
    assert_eq!(first(&cards, "B"), Some("b1"));
}
