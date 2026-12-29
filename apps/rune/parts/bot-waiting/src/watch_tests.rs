//! What each bot is told, what is noticed, and what the card is judged from.

use ui_base::dray_core::stalls::STALL_MS;
use ui_base::store::fixture::session_json;

use super::*;
use crate::BotWaiting;
use crate::testing::{BOT, MOVED, World, heard, merged};

fn need(text: &str) -> Value {
    json!({ "need": { "text": text, "at": "2026-01-01T11:30:00Z" } })
}

fn drawn(world: &World) -> Vec<&str> {
    shown(&world.app, BOT).iter().map(|s| s.id()).collect()
}

fn banners(world: &World) -> Vec<String> {
    let said = |a: &Action| match a {
        Action::Banner { title, body, kind, .. } if *kind == NoticeKind::Asking => Some(format!("{title}: {body}")),
        _ => None,
    };
    heard(&world.app).iter().filter_map(said).collect()
}

fn away(world: &mut World) {
    let mut window = world.app.window.get();
    window.focused = false;
    world.app.window.set(window);
}

#[test]
fn a_bot_hears_of_each_stall_once_and_never_before_the_marks_had_time_to_land() {
    let red = json!({ "checksState": "FAILING" });
    let mut world = World::new(&[
        ("idle", json!({}), json!(null)),
        ("ready", json!({}), json!({})),
        ("red", json!({}), red),
        ("said", need("Pick one"), json!(null)),
    ]);
    world.answers("nudge_bot", Ok(json!(true)));
    world.look();
    assert!(world.sent("nudge_bot").is_empty());
    world.app.now += NUDGE_HOLD;
    world.look();
    let mut sent = world.sent("nudge_bot");
    sent.sort_by_key(|a| a["sessionId"].to_string());
    assert_eq!(
        sent,
        [
            json!({ "sessionId": "idle", "problem": null, "ready": null }),
            json!({ "sessionId": "ready", "problem": null, "ready": 8 }),
            json!({ "sessionId": "red", "problem": "PR #9 has failing checks.", "ready": null }),
        ]
    );
    world.wait(5);
    assert_eq!(world.sent("nudge_bot").len(), 3);
    // Kept across launches, and the fix it is on is filed.
    assert_eq!(keys(&world.app, NUDGED).len(), 3);
    let asks = fix_asks(&world.app.prefs);
    assert_eq!((asks.len(), asks["red"].status.as_str()), (1, "checksFailing"));
    // Moved and stalled again, it is a new one.
    world.change("idle", json!({ "modified": "2026-01-01T12:00:30Z" }));
    world.wait(5);
    assert_eq!(world.sent("nudge_bot").len(), 4);
}

#[test]
fn an_unread_nudge_is_tried_again_on_the_next_tick_alone() {
    for refused in [Ok(json!(false)), Err(json!("The connection dropped"))] {
        let mut world = World::new(&[("idle", json!({}), json!(null))]);
        world.answers("nudge_bot", refused);
        world.wait(1);
        assert_eq!(world.sent("nudge_bot").len(), 1);
        world.event("session_status", &json!({ "sessionId": "x", "status": "idle" }));
        world.look();
        assert_eq!(world.sent("nudge_bot").len(), 1);
        world.wait(1);
        assert_eq!(world.sent("nudge_bot").len(), 2);
        assert!(keys(&world.app, NUDGED).is_empty());
    }
}

/// `null` may have been sent, so it stands as nudged, but no fix is under way.
#[test]
fn an_older_servers_silence_counts_as_sent_and_files_no_fix() {
    let red = json!({ "checksState": "FAILING" });
    let mut world = World::new(&[("red", json!({}), red)]);
    world.answers("nudge_bot", Ok(Value::Null));
    world.wait(1);
    world.wait(1);
    assert_eq!(world.sent("nudge_bot").len(), 1);
    assert!(fix_asks(&world.app.prefs).is_empty());
}

#[test]
fn a_checking_pull_request_is_nobodys_to_hear_of() {
    let mut world = World::new(&[("ready", json!({}), json!({}))]);
    world.look();
    world.mark("ready", json!({ "mergeable": "UNKNOWN" }));
    assert_eq!(drawn(&world), ["ready"]);
    assert!(stalls(&world.app, BOT)[0].checking);
    world.answers("nudge_bot", Ok(json!(true)));
    world.wait(1);
    assert!(world.sent("nudge_bot").is_empty());
}

#[test]
fn a_fix_is_forgotten_once_its_pull_request_moves_on() {
    let mut world = World::new(&[("red", json!({}), json!({ "checksState": "FAILING" }))]);
    record_fix_ask(&mut world.app.prefs, "red", 7, "checksFailing", 1);
    world.look();
    assert_eq!(fix_asks(&world.app.prefs).len(), 1);
    world.mark("red", json!({ "checksState": "CLEAR" }));
    assert!(fix_asks(&world.app.prefs).is_empty());
}

#[test]
fn rows_already_standing_raise_no_notice_and_a_new_one_does_only_while_away() {
    let mut world = World::new(&[
        ("a", need("Pick one"), json!(null)),
        ("b", json!({}), json!(null)),
        ("c", json!({}), json!(null)),
    ]);
    away(&mut world);
    world.look();
    assert!(banners(&world).is_empty());
    world.change("b", need("Pick another"));
    assert_eq!(banners(&world), ["Developer: 2 tasks waiting on you"]);
    // The same rows again are no news.
    world.wait(1);
    assert_eq!(banners(&world).len(), 1);
    let mut window = world.app.window.get();
    window.focused = true;
    world.app.window.set(window);
    world.change("c", need("And this"));
    away(&mut world);
    world.wait(1);
    assert_eq!(banners(&world).len(), 1);
}

#[test]
fn a_dismissed_row_is_not_counted() {
    let mut world = World::new(&[("a", need("Pick one"), json!(null)), ("b", json!({}), json!(null))]);
    away(&mut world);
    world.look();
    let key = shown(&world.app, BOT)[0].key.clone();
    keep(&mut world.app, DISMISSED, vec![key], 200);
    world.change("b", need("Pick another"));
    assert_eq!(banners(&world), ["Developer: 1 task waiting on you"]);
}

#[test]
fn a_chat_the_phone_shows_is_left_to_it_and_the_island_goes_before_a_banner() {
    let raised = |more: &[(&str, ui_base::Reply)]| {
        let mut world = World::new(&[("a", json!({}), json!({ "mergeStateStatus": "BLOCKED" }))]);
        for (cmd, reply) in more {
            world.answers(cmd, reply.clone());
        }
        away(&mut world);
        world.look();
        world.change("a", need("Pick one"));
        (banners(&world).len(), world.sent("island_done"))
    };
    assert_eq!(raised(&[("viewed_elsewhere", Ok(json!(true)))]), (0, vec![]));
    let up = ("island_running", Ok(json!(true)));
    let (banners, done) = raised(&[up.clone(), ("island_done", Ok(Value::Null))]);
    assert_eq!((banners, done.len()), (0, 1));
    assert_eq!(done[0]["note"], "1 task waiting on you");
    assert_eq!(done[0]["sessionId"], BOT);
    let row = &done[0]["rows"][0];
    assert_eq!(
        (&row["id"], &row["need"], &row["ready"]),
        (&json!("a"), &json!("Pick one"), &json!(false))
    );
    assert_eq!(row["pr"]["number"], 7);
    let (banners, _) = raised(&[up, ("island_done", Err(json!("no")))]);
    assert_eq!(banners, 1);
}

fn stall(id: &str, more: Value) -> Value {
    let item = session_json(id, id, MOVED, json!({}));
    let own = json!({
        "key": format!("{id}:waiting:{MOVED}"), "kind": "waiting", "checking": false, "since": 1,
        "need": "Say so", "item": item, "offline": false,
    });
    merged(own, more)
}

fn card(rows: &[Value], judged: &[&str]) -> Value {
    json!({
        "botId": "bot", "chatId": BOT, "rows": rows, "tasks": 1, "judged": judged,
        "fixes": [{ "sessionId": "a", "pr": 7, "status": "conflict", "at": 5 }],
    })
}

/// Its bot is nudged there with no app open, so only what it could not judge is
/// judged and nudged from here.
#[test]
fn a_server_that_judges_is_drawn_and_left_to_nudge_its_own() {
    let mut world = World::new(&[
        ("a", json!({}), json!({ "mergeable": "CONFLICTING" })),
        ("b", json!({}), json!(null)),
        ("old", need("Mine to say"), json!(null)),
        ("quiet", json!({}), json!(null)),
    ]);
    world.answers("nudge_bot", Ok(json!(true)));
    world.answers("bot_stalls", Ok(json!([card(&[stall("b", json!({}))], &["a", "b"])])));
    world.wait(1);
    assert_eq!(drawn(&world), ["b", "old"]);
    let told: Vec<_> = world.sent("nudge_bot").iter().map(|a| a["sessionId"].clone()).collect();
    assert_eq!(told, ["quiet"]);
    assert_eq!(fix_asks(&world.app.prefs)["a"].at, 5);
    // It says a card moved, and a connect says them all.
    world.event("bot_stalls_changed", &card(&[], &["a", "b"]));
    assert_eq!(drawn(&world), ["old"]);
    world.event(
        "live_state",
        &json!({ "stalls": [card(&[stall("b", json!({}))], &["a", "b", "old", "quiet"])] }),
    );
    assert_eq!(drawn(&world), ["b"]);
    // Another machine's word says nothing of this one's bots.
    let tx = &mut rune::Tx::default();
    ui_base::Part::event_from(&BotWaiting, "studio", "live_state", &json!({}), &mut world.app, tx);
    ui_base::Part::event_from(
        &BotWaiting,
        "studio",
        "bot_stalls_changed",
        &card(&[], &[]),
        &mut world.app,
        tx,
    );
    assert_eq!(drawn(&world), ["b"]);
    // Gone from the card the moment it moves, a pass ahead of the server.
    world.change("b", json!({ "modified": "2026-01-01T11:59:00Z" }));
    assert!(drawn(&world).is_empty());
}

/// A mark read before the task's push would nudge about checks it just fixed.
#[test]
fn a_fix_waits_for_a_mark_read_since_the_task_moved() {
    let mut world = World::new(&[("red", json!({}), json!({ "checksState": "FAILING" }))]);
    world.answers("nudge_bot", Ok(json!(true)));
    world.wait(1);
    assert_eq!(world.sent("nudge_bot").len(), 1);
    // Moved just now, and its pull request not read since.
    let moved = ui_base::store::time::rfc3339(world.app.now);
    world.change("red", json!({ "modified": moved }));
    world.wait(1);
    assert_eq!(world.sent("nudge_bot").len(), 1);
    ui_prs::refresh(&mut world.app);
    assert_eq!(world.sent("nudge_bot").len(), 2);
    assert!(world.app.now - ui_base::store::time::millis(&moved) < STALL_MS);
}

#[test]
fn a_task_and_a_bot_with_no_chat_have_no_rows() {
    let mut world = World::new(&[("a", need("Pick one"), json!(null))]);
    world.look();
    assert!(shown(&world.app, "a").is_empty() && shown(&world.app, "gone").is_empty());
    world.app.store.land_sessions(json!([]));
    world.look();
    assert!(state(&world.app).by_bot.is_empty());
}

#[test]
fn a_task_settled_while_its_machine_is_down_leaves_the_card_at_once() {
    let mut world = World::new(&[]);
    let item = session_json("far", "Far", MOVED, json!({ "parentSessionId": BOT }));
    let row = json!({
        "key": "far-1", "kind": "waiting", "checking": false, "since": 1, "need": "Pick one", "pr": null,
        "item": item, "machine": "Studio", "offline": true,
    });
    let cards = json!([{
        "botId": world.app.store.bots[0].id, "chatId": BOT, "tasks": 1, "fixes": [], "judged": [], "rows": [row],
    }]);
    world.answers("bot_stalls", Ok(cards.clone()));
    world.event("live_state", &json!({ "stalls": cards }));
    world.look();
    assert_eq!(drawn(&world), ["far"]);
    let held = json!([{ "machine": "m1", "sessionId": "far", "archived": true }]);
    world.event("held_flags_changed", &json!({ "held": held, "landed": [] }));
    world.look();
    assert!(drawn(&world).is_empty());
}
