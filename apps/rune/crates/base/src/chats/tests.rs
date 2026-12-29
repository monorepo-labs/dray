use std::sync::{Arc, Mutex};

use dray_core::store::SessionStatus;
use rune::{Env, Runtime};
use serde_json::{Value, json};
use ui_store::fixture::{event_json, session_json};
use ui_store::{Flags, Load, Prompt};

use super::*;
use crate::{Part, View, fixture};

struct Heard;

#[derive(Default)]
struct Log(Vec<Action>);

impl Part for Heard {
    fn id(&self) -> &'static str {
        "heard"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let news = matches!(action, Action::GiveBack(_) | Action::PromptSent(_));
        if news {
            app.part_mut::<Log>().0.push(action.clone());
        }
        news
    }
}

type Answer = (&'static str, fn() -> Value);
type Calls = Arc<Mutex<Vec<(String, Value)>>>;

/// The fixture world on a server that answers `answers`, and what it was asked.
fn start(answers: &'static [Answer]) -> (Runtime<App>, Calls) {
    let mut app = App::with_parts(&[&Heard]);
    fixture::world(&mut app);
    let calls = Calls::default();
    let log = calls.clone();
    let cmds = [
        "mark_session_read",
        "get_session_by_id",
        "send_msg",
        "set_session_flags",
    ];
    app.answer_with(&cmds, move |cmd, args| {
        log.lock().unwrap().push((cmd.into(), args.clone()));
        let found = answers.iter().find(|(name, _)| *name == cmd);
        found.map(|(_, answer)| answer()).ok_or(json!("no answer"))
    });
    let mut rt = Runtime::new(app, |_, _| rune::el(), (800.0, 600.0), Env::default());
    rt.poll = Some(|app, clock, tx| app.tick_chats(clock, tx));
    rt.frame(0.0);
    (rt, calls)
}

fn ends(app: &mut App, id: &str) {
    let done = json!({ "sessionId": id, "status": "completed" });
    app.chats(|store| store.event("session_status", &done));
}

fn read(calls: &Calls) -> Vec<String> {
    let calls = calls.lock().unwrap();
    let marks = calls.iter().filter(|(cmd, _)| cmd == "mark_session_read");
    marks
        .map(|(_, args)| args["sessionId"].as_str().unwrap().into())
        .collect()
}

#[test]
fn a_turn_ending_in_the_chat_being_read_is_read() {
    let (mut rt, calls) = start(&[]);
    rt.state.window_focus(true, &mut Tx::default());
    rt.state.open("working");
    ends(&mut rt.state, "working");
    assert_eq!(read(&calls), ["working"]);
}

#[test]
fn one_ending_behind_another_window_is_read_on_coming_back() {
    let (mut rt, calls) = start(&[]);
    rt.state.window_focus(true, &mut Tx::default());
    rt.state.open("working");
    rt.state.window_focus(false, &mut Tx::default());
    ends(&mut rt.state, "working");
    assert_eq!(rt.state.store.status_of("working"), SessionStatus::Completed);
    assert!(read(&calls).is_empty());
    rt.state.window_focus(true, &mut Tx::default());
    assert_eq!(read(&calls), ["working"]);
}

#[test]
fn a_mark_set_by_hand_outlives_leaving_the_window() {
    let (mut rt, calls) = start(&[]);
    rt.state.window_focus(true, &mut Tx::default());
    rt.state.open("idle");
    rt.state.chats(|store| store.mark_unread("idle"));
    calls.lock().unwrap().clear();
    rt.state.window_focus(false, &mut Tx::default());
    rt.state.window_focus(true, &mut Tx::default());
    assert!(read(&calls).is_empty());
}

#[test]
fn a_transcript_that_failed_to_load_is_read_again_when_opened_again() {
    let (mut rt, calls) = start(&[]);
    rt.state.open("idle");
    assert!(matches!(rt.state.store.chats["idle"].load, Load::Failed(_)));
    rt.state.open("done");
    rt.state.open("idle");
    let reads = calls.lock().unwrap();
    let reads = reads
        .iter()
        .filter(|(cmd, args)| cmd == "get_session_by_id" && args["sessionId"] == "idle");
    assert_eq!(reads.count(), 2);
}

#[test]
fn a_task_that_is_gone_leaves_no_page_with_nothing_on_it() {
    let (mut rt, _) = start(&[("get_session_by_id", || Value::Null)]);
    rt.state.open("idle");
    assert_eq!(
        (rt.state.nav.page, rt.state.nav.session.as_deref()),
        (Page::NewTask, None)
    );
    assert!(rt.state.store.error.is_some());
}

#[test]
fn what_the_store_says_reaches_the_parts_on_the_next_frame() {
    let (mut rt, _) = start(&[]);
    rt.state.open("idle");
    let prompt = Prompt {
        session: Some("idle".into()),
        text: "Go on".into(),
        ..Prompt::default()
    };
    rt.state.chats(|store| store.send(prompt));
    rt.frame(3.0);
    let said = std::mem::take(&mut rt.state.part_mut::<Log>().0);
    let [Action::GiveBack(back)] = &said[..] else {
        panic!("{said:?}");
    };
    assert_eq!(back.prompt.text, "Go on", "its send was refused");
}

#[test]
fn a_prompt_keeps_its_row_once_the_server_logs_it() {
    let (mut rt, _) = start(&[
        ("get_session_by_id", || {
            let mut open = session_json("idle", "Idle", "2026-01-01T00:00:00Z", Value::Null);
            open["events"] = json!([]);
            open
        }),
        ("send_msg", || json!({ "snapshot": null, "queued": null, "issues": [] })),
    ]);
    rt.state.open("idle");
    let prompt = Prompt {
        session: Some("idle".into()),
        text: "Go on".into(),
        ..Prompt::default()
    };
    rt.state.chats(|store| store.send(prompt));
    let key = |app: &App| {
        let transcript = app.transcript("idle").unwrap();
        let turn = transcript.turns.last().unwrap();
        (turn.key.clone(), turn.prompt.as_ref().unwrap().id.clone())
    };
    let (row, sent) = key(&rt.state);
    assert_eq!(row, sent);
    let logged = json!({ "type": "user_message", "text": "Go on" });
    let logged = event_json("idle", "real", 1, logged);
    rt.state.chats(|store| store.event("agent_event", &logged));
    assert_eq!(key(&rt.state), (row, "real".into()));
}

#[test]
fn a_timer_runs_once_its_wait_is_over_and_only_once() {
    let (mut rt, _) = start(&[]);
    rt.state.later(Duration::from_millis(100), |app| app.store.error = None);
    rt.state.store.error = Some("up".into());
    rt.frame(0.0);
    rt.frame(0.05);
    assert!(rt.state.store.error.is_some());
    rt.frame(0.06);
    assert!(rt.state.store.error.is_none());
    rt.state.store.error = Some("up".into());
    rt.frame(1.0);
    assert!(rt.state.store.error.is_some());
}

#[test]
fn a_cloud_copy_reads_back_and_a_name_that_is_no_file_is_refused() {
    let home = std::env::temp_dir().join(format!("dray-copies-{}", uuid::Uuid::new_v4()));
    let args = json!({ "server": "box-1", "sessionId": "s", "snapshot": { "title": "One" } });
    assert_eq!(cloud_copy(&home, "cloud_transcript", &args), Ok(Value::Null));
    assert_eq!(cloud_copy(&home, "save_cloud_transcript", &args), Ok(Value::Null));
    assert_eq!(cloud_copy(&home, "cloud_transcript", &args).unwrap()["title"], "One");
    for (server, session) in [("local", "s"), ("../up", "s"), ("box-1", "../s"), ("", "s")] {
        let args = json!({ "server": server, "sessionId": session, "snapshot": {} });
        assert!(
            cloud_copy(&home, "save_cloud_transcript", &args).is_err(),
            "{server} {session}"
        );
    }
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_task_left_for_a_new_one_stays_shut_behind_the_next_page() {
    let (mut rt, _) = start(&[]);
    rt.state.open("idle");
    for page in [Page::NewTask, Page::Settings] {
        rt.state.act(Action::Go(page), &mut Tx::default());
        rt.frame(0.1);
        assert_eq!(rt.state.store.selected(), None, "{page:?}");
    }
}

#[test]
fn settings_lie_over_the_open_task() {
    let (mut rt, _) = start(&[]);
    rt.state.open("idle");
    rt.state.act(Action::Go(Page::Settings), &mut Tx::default());
    rt.frame(0.1);
    assert_eq!(rt.state.store.selected(), Some("idle"));
}

#[test]
fn a_new_task_asked_for_on_the_new_task_page_starts_over() {
    let (mut rt, _) = start(&[]);
    rt.state.act(Action::Go(Page::NewTask), &mut Tx::default());
    rt.state.store.error = Some("left behind".into());
    rt.state.act(Action::Go(Page::NewTask), &mut Tx::default());
    assert_eq!(rt.state.store.error, None);
}

#[test]
fn a_selection_the_store_moves_keeps_the_view_each_row_was_left_on() {
    let mut app = App::bare();
    app.open("a");
    app.nav.view = View::Files;
    app.show_session(Some("b".into()));
    assert_eq!((app.nav.view, app.view_of("a")), (View::Chat, View::Files));
    app.show_session(Some("a".into()));
    assert_eq!(app.nav.view, View::Files);
}

#[test]
fn an_action_says_how_it_went_once_its_answer_is_in() {
    let (mut rt, _) = start(&[]);
    rt.state.chats_then(
        |store, then| store.set_flags("idle", Flags::pinned(true), then),
        |app, went, _| app.part_mut::<Log>().0.push(Action::Notice(format!("went {went}"))),
    );
    rt.frame(0.1);
    assert_eq!(rt.state.part_mut::<Log>().0, [Action::Notice("went false".into())]);
    assert!(rt.state.store.error.is_some());
    assert!(rt.state.follows.is_empty());
}

#[test]
fn a_task_left_for_a_new_one_keeps_its_mark_under_settings() {
    let (mut rt, calls) = start(&[]);
    rt.state.window_focus(true, &mut Tx::default());
    rt.state.open("working");
    rt.state.act(Action::Go(Page::NewTask), &mut Tx::default());
    rt.state.act(Action::Go(Page::Settings), &mut Tx::default());
    ends(&mut rt.state, "working");
    rt.state.see_open();
    rt.frame(0.1);
    assert!(read(&calls).is_empty(), "nobody saw it finish");
    assert_eq!(rt.state.store.status_of("working"), SessionStatus::Completed);
}

#[test]
fn a_mark_set_from_a_phone_stays_while_another_task_moves() {
    let (mut rt, calls) = start(&[]);
    rt.state.window_focus(true, &mut Tx::default());
    rt.state.open("idle");
    let marked = session_json("idle", "Idle", "2026-01-01T00:00:00Z", json!({ "status": "completed" }));
    rt.state.chats(|store| store.event("session_changed", &marked));
    ends(&mut rt.state, "working");
    rt.frame(0.1);
    assert!(read(&calls).is_empty());
    assert_eq!(rt.state.store.status_of("idle"), SessionStatus::Completed);
}
