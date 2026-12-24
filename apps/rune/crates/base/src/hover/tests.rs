use std::sync::{Arc, Mutex};

use rune::{Env, Runtime, col, el};
use serde_json::json;

use super::*;
use crate::fixture;

type Reads = Arc<Mutex<Vec<String>>>;

/// Three rows down the window: `idle` at 10, `done` at 40, and `site` at 70,
/// which wants the modifier.
fn start() -> (Runtime<App>, Reads) {
    let mut app = App::with_parts(&[]);
    fixture::world(&mut app);
    let reads = Reads::default();
    let log = reads.clone();
    app.answer_with(&["get_session_by_id"], move |_, args| {
        log.lock().unwrap().push(args["sessionId"].as_str().unwrap().into());
        Err(json!("offline"))
    });
    let rows = |_: &App, _: &mut rune::Cx<App>| {
        let row = |id: &'static str, with_mod| {
            prefetches(el().key(id).size(200.0, 20.0).on_press(|_: &mut App| {}), id, with_mod)
        };
        col()
            .gap(10.0)
            .child(row("idle", false))
            .child(row("done", false))
            .child(row("site", true))
    };
    let mut rt = Runtime::new(app, rows, (200.0, 200.0), Env::new(true, 1.0));
    rt.poll = Some(|app, clock, tx| app.tick_chats(clock, tx));
    rt.frame(0.0);
    (rt, reads)
}

fn read(reads: &Reads) -> Vec<String> {
    std::mem::take(&mut *reads.lock().unwrap())
}

#[test]
fn resting_on_a_row_reads_it_and_passing_over_does_not() {
    let (mut rt, reads) = start();
    rt.pointer_move(20.0, 10.0);
    rt.frame(0.0);
    rt.frame(0.05);
    rt.pointer_move(20.0, 40.0);
    rt.frame(0.0);
    rt.frame(0.06);
    assert!(read(&reads).is_empty(), "the first was only passed over");
    rt.frame(0.05);
    assert_eq!(read(&reads), ["done"]);
    rt.frame(0.05);
    assert!(read(&reads).is_empty());
}

#[test]
fn a_row_that_wants_the_modifier_waits_for_it_in_either_order() {
    let (mut rt, reads) = start();
    rt.pointer_move(20.0, 70.0);
    rt.frame(0.0);
    rt.frame(0.5);
    assert!(read(&reads).is_empty());
    rt.state.hover_mods(true);
    rt.frame(0.05);
    rt.state.hover_mods(false);
    rt.frame(0.5);
    assert!(read(&reads).is_empty(), "let go before it started");
    rt.state.hover_mods(true);
    rt.frame(0.0);
    rt.frame(0.2);
    assert_eq!(read(&reads), ["site"]);
}
