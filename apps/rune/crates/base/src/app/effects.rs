//! What the store asks for, carried out: read marks, and where an error goes.

use ui_store::Flags;
use ui_store::fixture::session_json;
use ui_wire::Answer;

use super::*;

/// Every write the app made, and what it said out loud.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }

    fn put(&self, line: String) {
        self.0.lock().unwrap().push(line);
    }
}

/// Files every notice under the app's own parts, as the notices job will.
struct Ears;

impl Part for Ears {
    fn id(&self) -> &'static str {
        "ears"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let Action::Notice(why) = action else { return false };
        app.part_mut::<Log>().put(format!("said {why}"));
        true
    }
}

/// Holds sessions `a` and `b`, with a server that answers only as `more` says.
fn app(more: &[(&str, Result<Value, &str>)]) -> (App, Log) {
    let log = Log::default();
    let mut app = App::with_parts(&[&Ears]);
    *app.part_mut::<Log>() = log.clone();
    let at = "2026-01-01T00:00:00Z";
    app.store
        .land_sessions(json!(["a", "b"].map(|id| session_json(id, id, at, json!({})))));
    let mut answers: HashMap<String, Answer> = HashMap::new();
    for (cmd, reply) in more {
        let (cmd, reply, log) = (cmd.to_string(), reply.clone().map_err(Value::from), log.clone());
        let name = cmd.clone();
        let answer = move |args: &Value| {
            log.put(format!("{name} {}", args["sessionId"].as_str().unwrap_or_default()));
            reply.clone()
        };
        answers.insert(cmd, Arc::new(answer));
    }
    app.fixture_wire(Wire::fixture(answers));
    for id in ["a", "b"] {
        app.store.open(id);
    }
    app.window_focus(true, &mut Tx::default());
    (app, log)
}

fn status(app: &mut App, id: &str, status: &str) {
    let payload = json!({ "sessionId": id, "status": status, "modified": null });
    let name = "session_status".to_string();
    app.signal(Signal::Event { name, payload }, &mut Tx::default());
}

#[test]
fn a_turn_ending_in_front_of_the_reader_is_read_and_no_other_event_reads_it() {
    let (mut app, log) = app(&[("mark_session_read", Ok(Value::Null))]);
    app.open("a");
    status(&mut app, "a", "completed");
    assert_eq!(log.take(), ["mark_session_read a"]);

    // Marked unread from a phone, then another task moves.
    let at = "2026-01-01T00:00:00Z";
    let payload = session_json("a", "a", at, json!({ "status": "completed" }));
    let name = "session_changed".to_string();
    app.signal(Signal::Event { name, payload }, &mut Tx::default());
    status(&mut app, "b", "in_progress");
    status(&mut app, "b", "completed");
    assert!(log.take().is_empty());

    app.window_focus(false, &mut Tx::default());
    status(&mut app, "a", "completed");
    assert!(log.take().is_empty(), "nobody is looking");
    app.window_focus(true, &mut Tx::default());
    app.see_open();
    assert_eq!(log.take(), ["mark_session_read a"]);

    app.nav.page = Page::Settings;
    status(&mut app, "a", "completed");
    assert_eq!(log.take(), ["mark_session_read a"], "settings lie over it");
    app.act(Action::Go(Page::NewTask), &mut Tx::default());
    status(&mut app, "a", "completed");
    assert!(log.take().is_empty(), "left for the new task");
}

#[test]
fn a_read_mark_that_fails_says_nothing() {
    let (mut app, log) = app(&[("mark_session_read", Err("away"))]);
    app.open("a");
    status(&mut app, "a", "completed");
    assert_eq!(log.take(), ["mark_session_read a"]);
}

#[test]
fn an_error_follows_the_reader_nowhere_but_over_the_pages() {
    let ask = |app: &mut App| {
        let place = app.moves;
        move |app: &mut App| {
            app.carry(
                vec![Effect::FailHere("no".into())],
                place,
                &Landed::default(),
                &mut Tx::default(),
            )
        }
    };
    let (mut app, log) = app(&[]);
    app.open("a");
    let fail = ask(&mut app);
    app.nav.page = Page::Settings;
    fail(&mut app);
    assert_eq!(log.take(), ["said no"]);

    app.open("a");
    let fail = ask(&mut app);
    app.open("b");
    app.open("a");
    fail(&mut app);
    assert!(log.take().is_empty(), "back, but they had left");

    let fail = ask(&mut app);
    app.act(Action::Go(Page::NewTask), &mut Tx::default());
    fail(&mut app);
    assert!(log.take().is_empty());
}

#[test]
fn a_refused_settle_says_why_and_that_it_did_not_land() {
    let (mut app, log) = app(&[("set_session_flags", Err("busy"))]);
    app.open("a");
    let settle = app.store.set_flags("a", Flags::settled(true));
    let heard = log.clone();
    app.run_then(
        settle,
        move |_, landed, _| heard.put(format!("landed {landed}")),
        &mut Tx::default(),
    );
    assert_eq!(log.take(), ["set_session_flags a", "said busy", "landed false"]);
}

#[test]
fn a_task_left_for_the_new_task_keeps_its_mark_under_settings() {
    let (mut app, log) = app(&[("mark_session_read", Ok(Value::Null))]);
    app.open("a");
    app.act(Action::Go(Page::NewTask), &mut Tx::default());
    assert_eq!(app.nav.session, None);
    app.act(Action::Go(Page::Settings), &mut Tx::default());
    status(&mut app, "a", "completed");
    app.see_open();
    assert!(log.take().is_empty(), "nobody saw it finish");
}

#[test]
fn a_draft_save_answers_whoever_asked_behind_another_write() {
    let (mut app, log) = app(&[("save_draft", Ok(Value::Null))]);
    let draft = |id: &str| serde_json::from_value(json!({ "id": id, "prompt": id })).expect("a draft");
    // The first is still out, so the second waits its turn.
    let first = app.store.save_draft(draft("one"));
    let second = app.store.save_draft(draft("two"));
    for (name, save) in [("two", second), ("one", first)] {
        let heard = log.clone();
        app.run_then(
            save,
            move |_, landed, _| heard.put(format!("{name} {landed}")),
            &mut Tx::default(),
        );
    }
    assert_eq!(log.take(), ["save_draft ", "one true", "save_draft ", "two true"]);
}
