//! The strip over a task's composer.

use rune::Runtime;
use ui_base::{App, Value, json};

use super::*;
use crate::testing::{BOT, World, drive, heard, hold};

fn under(rows: usize) -> World {
    let ids: Vec<String> = (0..rows).map(|n| format!("s{n}")).collect();
    let mut tasks: Vec<(&str, Value, Value)> = vec![("task", json!({}), json!(null))];
    tasks.extend(
        ids.iter()
            .map(|id| (id.as_str(), json!({ "parentSessionId": "task" }), json!(null))),
    );
    let mut world = World::new(&tasks);
    world.app.nav.session = Some("task".into());
    world.look();
    world
}

fn rows(rt: &Runtime<App>) -> usize {
    (0..9).filter(|n| rt.find(&format!("subtask/s{n}")).is_some()).count()
}

#[test]
fn a_task_lists_its_own_and_a_bots_chat_does_not() {
    let mut world = under(2);
    assert!(draw(&world.app, "task").is_some());
    assert!(draw(&world.app, "s0").is_none());
    world.app.nav.session = Some(BOT.into());
    world.look();
    assert!(draw(&world.app, BOT).is_none());
}

#[test]
fn a_subtasks_own_are_left_out_and_a_settled_one_is_gone() {
    let mut world = under(2);
    world.change("s1", json!({ "parentSessionId": "s0" }));
    world.look();
    assert_eq!(rows(&drive(world)), 1);
    let mut world = under(2);
    world.change("s1", json!({ "archived": true }));
    world.look();
    assert_eq!(rows(&drive(world)), 1);
}

#[test]
fn only_one_at_work_and_asking_nothing_reads_as_working() {
    let mut world = under(1);
    let working = |w: &World| state(&w.app).subtasks.rows[0].working;
    assert!(!working(&world));
    world.change("s0", json!({ "status": "in_progress" }));
    world.event("session_status", &json!({ "sessionId": "s0", "status": "in_progress" }));
    world.look();
    assert!(working(&world));
}

#[test]
fn past_five_the_rest_wait_and_a_press_opens_one() {
    let mut rt = drive(under(7));
    assert_eq!(rows(&rt), 5);
    rt.click("subtasks/more");
    rt.frame(0.0);
    assert_eq!(rows(&rt), 7);
    rt.click("subtask/s1");
    hold(&mut rt, true);
    rt.click("subtask/s1");
    let to = |alone| {
        let id = "s1".to_string();
        Action::OpenTask { id, alone }
    };
    let opened: Vec<_> = heard(&rt.state)
        .into_iter()
        .filter(|a| matches!(a, Action::OpenTask { .. }))
        .collect();
    assert_eq!(opened, [to(false), to(true)]);
}
