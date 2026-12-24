//! What a send does step by step, and what each key does in the box.

use std::sync::{Arc, Mutex};

use rune::{Key, KeyEvent, Mods, Tx};
use ui_base::dray_core::attachments::Attachment;
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::store::SessionStatus;
use ui_base::store::fixture::event_json;
use ui_base::store::{Load, Store};
use ui_base::{Action, App, Page, Part, Place, Reply, Start, Value, fixture, json, snapshot};

use crate::state::{self, state, text};
use crate::{Composer, context, fit, keys, send};

/// Stands where the new-task page and the notices do, and keeps what it heard.
struct Around;

#[derive(Default)]
struct Heard {
    said: Vec<String>,
    blocked: bool,
    held: Option<String>,
}

impl Part for Around {
    fn id(&self) -> &'static str {
        "around"
    }

    fn blocks_send(&self, _: Option<&str>, app: &App) -> bool {
        app.part::<Heard>().is_some_and(|h| h.blocked)
    }

    fn holds_send(&self, _: Option<&str>, app: &App) -> Option<String> {
        app.part::<Heard>()?.held.clone()
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        let typed = text(app, &None).to_string();
        let said = &mut app.part_mut::<Heard>().said;
        match action {
            Action::Sending(_) => said.push(format!("sending, with {typed:?} in the box")),
            Action::SendEnded(_, true) => said.push("made".into()),
            Action::SendEnded(_, false) => {
                said.push("not made".into());
                // As the page does, for a reader still on it.
                app.nav.page = Page::NewTask;
                app.nav.session = None;
                state::write(app, &None, "Fix the login".into(), tx);
            }
            _ => return false,
        }
        true
    }
}

type Asked = Arc<Mutex<Vec<(String, Value)>>>;

const CMDS: &[&str] = &[
    "send_msg",
    "get_session_by_id",
    "cancel_queued",
    "interrupt_session",
    "switch_agent",
    "session_index_item",
    "new_scratch_dir",
    "note_typing",
    "list_slash_commands",
];

/// The app on `session`, or the new-task page, with a server that answers `with`.
fn app(session: Option<&str>, with: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static) -> (App, Asked) {
    let mut app = App::with_parts(&[&Around, &Composer]);
    let asked = Asked::default();
    let heard = asked.clone();
    app.answer_with(CMDS, move |cmd, args| {
        heard.lock().unwrap().push((cmd.into(), args.clone()));
        with(cmd, args)
    });
    fixture::world(&mut app);
    app.nav.session = session.map(String::from);
    app.nav.page = if session.is_some() { Page::Task } else { Page::NewTask };
    app.part_mut::<Start>().project = Some(fixture::DRAY.into());
    if let Some(id) = session {
        app.store.open(id).load = Load::Ready;
    }
    state::sync(&mut app, &mut Tx::default());
    (app, asked)
}

fn sent(_: &str, _: &Value) -> Reply {
    Ok(json!({ "snapshot": null, "queued": null, "issues": [] }))
}

fn write(app: &mut App, said: &str) {
    let key = state::current(app).expect("a composer");
    state::write(app, &key, said.into(), &mut Tx::default());
}

fn submit(app: &mut App) -> bool {
    send::submit(app, &mut Tx::default())
}

fn calls(asked: &Asked, cmd: &str) -> Vec<Value> {
    let asked = asked.lock().unwrap();
    asked.iter().filter(|(c, _)| c == cmd).map(|(_, a)| a.clone()).collect()
}

fn prompts(store: &Store, id: &str) -> Vec<String> {
    let events = store.chats.get(id).into_iter().flat_map(|c| &c.events);
    let said = events.filter_map(|e| match &e.payload {
        P::UserMessage { text, .. } => Some(text.clone()),
        _ => None,
    });
    said.collect()
}

fn here(app: &App) -> &str {
    text(app, &state::current(app).expect("a composer"))
}

fn error(app: &App) -> Option<&str> {
    state::of(app)?.error.as_deref()
}

fn idle() -> Option<String> {
    Some("idle".into())
}

#[test]
fn a_follow_up_is_drawn_and_reads_as_working_at_once() {
    let (mut app, asked) = app(Some("idle"), |cmd, _| match cmd {
        "send_msg" => snapshot::WAITING,
        _ => Ok(Value::Null),
    });
    write(&mut app, "  Now the docs \n");
    assert!(submit(&mut app));
    assert_eq!(prompts(&app.store, "idle"), ["Now the docs"]);
    assert_eq!(app.store.status_of("idle"), SessionStatus::InProgress);
    assert_eq!(here(&app), "");
    let args = &calls(&asked, "send_msg")[0];
    let want = json!({
        "sessionId": "idle", "prompt": "Now the docs", "attachmentPaths": [], "harness": "claude_code",
        "cwd": fixture::DRAY, "branch": null, "useWorktree": false, "worktreeName": null, "baseRef": null,
        "isNewSession": false, "firstPickShown": true,
    });
    for (key, value) in want.as_object().unwrap() {
        assert_eq!(&args[key], value, "{key}");
    }
    assert!(args.get("fromDraft").is_none() && args.get("replyTo").is_none());

    // The server's own copy takes that row over, under its key.
    let key = app.transcript("idle").unwrap().turns[0].key.clone();
    let real = event_json(
        "idle",
        "real",
        0,
        json!({ "type": "user_message", "text": "Now the docs", "images": [], "issues": [], "queued": false }),
    );
    app.server_event("agent_event", real, &mut Tx::default());
    assert_eq!(prompts(&app.store, "idle"), ["Now the docs"]);
    assert_eq!(app.transcript("idle").unwrap().turns[0].key, key);
}

#[test]
fn a_refused_one_comes_back_with_its_reason() {
    let (mut app, _) = app(Some("idle"), |cmd, _| match cmd {
        "send_msg" => Err(json!("claude: not logged in")),
        _ => Ok(Value::Null),
    });
    write(&mut app, "Now the docs");
    submit(&mut app);
    assert_eq!(here(&app), "Now the docs");
    assert_eq!(error(&app), Some("claude: not logged in"));
    assert_eq!(prompts(&app.store, "idle"), [""; 0]);
    assert_eq!(app.store.status_of("idle"), SessionStatus::Idle);
    // It is the reader's last action alone that is reported.
    app.nav.session = Some("done".into());
    state::sync(&mut app, &mut Tx::default());
    assert_eq!(error(&app), None);
}

#[test]
fn a_turn_the_server_runs_goes_on_past_a_refused_send() {
    let (mut app, _) = app(Some("working"), |cmd, _| match cmd {
        "send_msg" => Err(json!("no")),
        _ => Ok(Value::Null),
    });
    write(&mut app, "And the docs");
    submit(&mut app);
    assert_eq!(app.store.status_of("working"), SessionStatus::InProgress);
}

#[test]
fn a_queued_one_leaves_its_row_to_the_queue_and_comes_back_on_escape() {
    let (mut app, asked) = app(Some("working"), |cmd, _| match cmd {
        "send_msg" => Ok(json!({ "snapshot": null, "queued": { "id": "q1", "text": "And the docs" }, "issues": [] })),
        "cancel_queued" => Ok(json!({ "id": "q1", "text": "And the docs" })),
        _ => Ok(Value::Null),
    });
    write(&mut app, "And the docs");
    submit(&mut app);
    assert_eq!(prompts(&app.store, "working"), [""; 0]);
    let queue = json!({ "sessionId": "working", "queued": [{ "id": "q1", "text": "And the docs" }] });
    app.server_event("queue_changed", queue, &mut Tx::default());

    write(&mut app, "typed since");
    let escape = KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    };
    assert!(keys::elsewhere(&mut app, &escape, &mut Tx::default()));
    assert_eq!(here(&app), "typed since\nAnd the docs");
    assert!(!app.store.queued.contains_key("working"));
    assert_eq!(calls(&asked, "cancel_queued").len(), 1);
    // With none waiting it is nobody's, and never the running turn's.
    assert!(!keys::elsewhere(&mut app, &escape, &mut Tx::default()));
    assert!(calls(&asked, "interrupt_session").is_empty());
}

#[test]
fn a_new_task_opens_before_its_server_has_made_it() {
    let (mut app, asked) = app(None, |cmd, _| match cmd {
        "send_msg" => snapshot::WAITING,
        _ => Ok(Value::Null),
    });
    app.part_mut::<Start>().worktree = true;
    app.part_mut::<Start>().branch = Some("main".into());
    app.part_mut::<Start>().base = Some("origin/release".into());
    write(&mut app, "Fix the login\nand its test");
    submit(&mut app);
    // The page reads its prompt off the box, so it hears before that clears.
    let said = &app.part::<Heard>().unwrap().said;
    assert_eq!(said, &["sending, with \"Fix the login\\nand its test\" in the box"]);
    let id = app.nav.session.clone().expect("it is open");
    assert_eq!(app.store.session(&id).unwrap().title, "Fix the login and its test");
    assert_eq!(app.store.status_of(&id), SessionStatus::InProgress);
    assert_eq!(prompts(&app.store, &id), ["Fix the login\nand its test"]);
    assert_eq!(text(&app, &None), "");

    let args = &calls(&asked, "send_msg")[0];
    assert_eq!(args["isNewSession"], true);
    assert_eq!(args["useWorktree"], true);
    assert_eq!(args["baseRef"], "origin/release");
    // Named beside a worktree it would be recorded as the branch it runs on.
    assert_eq!(args["branch"], Value::Null);
}

#[test]
fn a_new_task_that_fails_leaves_no_row_and_goes_back_to_its_page() {
    let (mut app, _) = app(None, |cmd, _| match cmd {
        "send_msg" => Err(json!("no such branch")),
        _ => Ok(Value::Null),
    });
    let rows = app.store.sessions.len();
    write(&mut app, "Fix the login");
    submit(&mut app);
    assert_eq!(app.part::<Heard>().unwrap().said.last().unwrap(), "not made");
    assert_eq!(app.store.sessions.len(), rows);
    assert_eq!(app.nav.page, Page::NewTask);
    assert_eq!(here(&app), "Fix the login");
    assert_eq!(error(&app), Some("no such branch"));
}

#[test]
fn a_new_task_needs_a_project() {
    let (mut app, asked) = app(None, sent);
    app.part_mut::<Start>().project = None;
    write(&mut app, "Fix the login");
    assert!(!submit(&mut app));
    assert_eq!(error(&app), Some("Attach a project first."));
    assert_eq!(here(&app), "Fix the login");
    assert!(calls(&asked, "send_msg").is_empty());
}

#[test]
fn no_project_runs_in_a_folder_of_its_own() {
    let (mut app, asked) = app(None, |cmd, _| match cmd {
        "new_scratch_dir" => Ok(json!("/home/ada/.dray/scratch/x")),
        "send_msg" => sent(cmd, &Value::Null),
        _ => Ok(Value::Null),
    });
    app.part_mut::<Start>().project = Some("/:no-project".into());
    app.part_mut::<Start>().worktree = true;
    write(&mut app, "Compare three databases");
    submit(&mut app);
    assert_eq!(
        calls(&asked, "new_scratch_dir")[0],
        json!({ "hint": "Compare three databases" })
    );
    let args = &calls(&asked, "send_msg")[0];
    assert_eq!(args["cwd"], "/home/ada/.dray/scratch/x");
    assert_eq!(args["useWorktree"], false);
    assert_eq!(app.part::<Heard>().unwrap().said.last().unwrap(), "made");
}

#[test]
fn sends_to_one_session_go_one_at_a_time() {
    let (mut app, asked) = app(Some("idle"), |cmd, _| match cmd {
        "send_msg" => snapshot::WAITING,
        _ => Ok(Value::Null),
    });
    for said in ["one", "two"] {
        write(&mut app, said);
        submit(&mut app);
    }
    assert_eq!(prompts(&app.store, "idle"), ["one", "two"]);
    assert_eq!(calls(&asked, "send_msg").len(), 1);
}

#[test]
fn the_same_words_after_a_lost_answer_ask_first() {
    let landed = Arc::new(Mutex::new(false));
    let there = landed.clone();
    let (mut app, asked) = app(Some("idle"), move |cmd, _| match cmd {
        "send_msg" => Err(json!("lost the connection to vps")),
        "get_session_by_id" => {
            let said =
                json!({ "type": "user_message", "text": "Now the docs", "images": [], "issues": [], "queued": false });
            let events = if *there.lock().unwrap() {
                vec![event_json("idle", "real", 0, said)]
            } else {
                Vec::new()
            };
            Ok(json!({ "events": events }))
        }
        _ => Ok(Value::Null),
    });
    write(&mut app, "Now the docs");
    submit(&mut app);
    assert_eq!(here(&app), "Now the docs");
    assert!(calls(&asked, "get_session_by_id").is_empty());
    // It never landed, so it goes again.
    submit(&mut app);
    assert_eq!(calls(&asked, "send_msg").len(), 2);
    // This time it had.
    *landed.lock().unwrap() = true;
    submit(&mut app);
    assert_eq!(calls(&asked, "send_msg").len(), 2);
    assert_eq!((here(&app), error(&app)), ("", None));
}

#[test]
fn another_agent_takes_a_task_over_ahead_of_the_send() {
    let (mut app, asked) = app(Some("idle"), |cmd, _| match cmd {
        "switch_agent" => Err(json!("unknown command switch_agent")),
        _ => sent(cmd, &Value::Null),
    });
    app.store.picked.insert("idle".into(), Harness::Codex);
    write(&mut app, "Carry on");
    submit(&mut app);
    assert_eq!(calls(&asked, "switch_agent")[0]["harness"], "codex");
    assert!(calls(&asked, "send_msg").is_empty());
    assert!(error(&app).unwrap().ends_with("needs an update"));

    app.store.picked.insert("working".into(), Harness::Codex);
    app.nav.session = Some("working".into());
    state::sync(&mut app, &mut Tx::default());
    write(&mut app, "Carry on");
    assert!(!submit(&mut app));
    assert_eq!(
        error(&app),
        Some("Wait for this turn to finish before switching to Codex.")
    );
    assert_eq!(here(&app), "Carry on");
}

#[test]
fn what_stands_in_the_way_of_a_send() {
    let (mut app, _) = app(Some("idle"), sent);
    assert!(!send::can_send(&app, &idle()));
    write(&mut app, "   ");
    assert!(!send::can_send(&app, &idle()));
    write(&mut app, "Go");
    assert!(send::can_send(&app, &idle()));
    app.part_mut::<Heard>().blocked = true;
    assert!(!send::can_send(&app, &idle()));
    app.part_mut::<Heard>().blocked = false;
    app.part_mut::<Heard>().held = Some("Updating Codex. Send once it finishes.".into());
    assert!(!send::can_send(&app, &idle()));
    app.part_mut::<Heard>().held = None;
    // A screenshot on its own is a real prompt.
    write(&mut app, "");
    let shot = json!({ "path": "/a.png", "name": "a.png", "isImage": true, "size": 1, "mimeType": "image/png", "preview": null });
    let shot: Attachment = serde_json::from_value(shot).unwrap();
    ui_attachments::restore(&mut app, Some("idle"), vec![shot], &mut Tx::default());
    assert!(send::can_send(&app, &idle()));
}

#[test]
fn a_handoff_leaves_the_box_alone() {
    let (mut app, asked) = app(Some("idle"), sent);
    write(&mut app, "half a thought");
    app.act(Action::SendPrompt("Open a pull request".into()), &mut Tx::default());
    assert_eq!(calls(&asked, "send_msg")[0]["prompt"], "Open a pull request");
    assert_eq!(here(&app), "half a thought");
}

#[test]
fn a_draft_is_kept_over_a_move_and_its_caret_goes_to_the_end() {
    let (mut app, _) = app(Some("idle"), sent);
    write(&mut app, "half a thought");
    app.nav.session = Some("done".into());
    state::sync(&mut app, &mut Tx::default());
    assert_eq!(here(&app), "");
    app.nav.session = Some("idle".into());
    state::sync(&mut app, &mut Tx::default());
    let editor = state::editor(&mut app, &idle()).unwrap();
    assert_eq!((editor.value(), editor.caret()), ("half a thought", 14));
    assert!(!editor.undo(), "its undo is not the last session's");
}

#[test]
fn the_controls_drop_under_a_text_that_wraps_and_come_back_with_room_to_spare() {
    let (mut app, _) = app(Some("idle"), sent);
    fit::measured(&mut app, Some(400.0), Some(28.0));
    write(&mut app, "short");
    assert!(!fit::stacked(&app));
    write(&mut app, "short\nbut two lines");
    assert!(fit::stacked(&app));
    write(&mut app, "short");
    assert!(!fit::stacked(&app));
    write(&mut app, &"wide ".repeat(30));
    assert!(fit::stacked(&app));
    write(&mut app, "");
    assert!(!fit::stacked(&app));
}

#[test]
fn context_is_read_off_the_newest_turn_and_the_newest_compaction() {
    let (mut app, _) = app(Some("idle"), sent);
    let say = |app: &mut App, id: &str, seq, payload| {
        app.server_event("agent_event", event_json("idle", id, seq, payload), &mut Tx::default());
    };
    let turn = |used| {
        json!({ "type": "turn_completed", "status": "success", "usage": {
            "inputTokens": 0, "outputTokens": 0, "cacheReadTokens": 0, "cacheCreationTokens": 0,
            "contextWindow": { "usedTokens": used, "maxTokens": 200_000 },
        } })
    };
    assert_eq!(context::usage(&app, "idle"), None);
    say(&mut app, "a", 1, turn(41_102));
    let read = context::usage(&app, "idle").unwrap();
    assert_eq!((read.used, read.max), (41_102, 200_000));
    say(
        &mut app,
        "b",
        2,
        json!({ "type": "context_compacted", "trigger": "auto", "preTokens": 41_102, "postTokens": 9_000 }),
    );
    assert_eq!(context::usage(&app, "idle").unwrap().used, 9_000);
}

/// The window, to press real keys in.
struct Window(rune::Runtime<App>, f64);

impl Window {
    fn new(mut app: App) -> Window {
        app.stage((800.0, 220.0), |app| {
            app.draw(Place::Composer(app.nav.session.as_deref()))
                .expect("a composer")
        });
        // Its box is on screen for the first time, and is given the keyboard then.
        state(&mut app).shown = None;
        let mut rt = snapshot::headless(app);
        for i in 0..3 {
            rt.frame(f64::from(i) / 60.0);
        }
        Window(rt, 0.1)
    }

    fn key(&mut self, key: Key, shift: bool) {
        let mods = Mods { shift, ..Mods::NONE };
        self.0.key(KeyEvent { key, mods });
        self.1 += 1.0 / 60.0;
        self.0.frame(self.1);
    }

    fn typed(&mut self, words: &str) {
        for c in words.chars() {
            self.key(Key::Text(c.into()), false);
        }
    }
}

#[test]
fn return_sends_and_with_shift_carries_a_list_on() {
    let (app, asked) = app(Some("idle"), sent);
    let mut on = Window::new(app);
    on.typed("- one");
    on.key(Key::Enter, true);
    on.typed("two");
    assert_eq!(here(&on.0.state), "- one\n- two");
    on.key(Key::Enter, false);
    assert_eq!(calls(&asked, "send_msg")[0]["prompt"], "- one\n- two");
    assert_eq!(here(&on.0.state), "");
    // Said now and then, not on every key.
    assert_eq!(calls(&asked, "note_typing").len(), 1);
}

#[test]
fn tab_takes_the_agents_guess() {
    let (mut app, _) = app(Some("idle"), sent);
    let guess = json!({ "sessionId": "idle", "text": "Run the tests" });
    app.server_event("prompt_suggestion", guess.clone(), &mut Tx::default());
    let mut on = Window::new(app);
    on.key(Key::Tab, false);
    assert_eq!(here(&on.0.state), "Run the tests");
    // A turn that starts retires it.
    let app = &mut on.0.state;
    write(app, "");
    assert_eq!(keys::ghost(app, &idle()), Some("Run the tests"));
    app.server_event(
        "session_status",
        json!({ "sessionId": "idle", "status": "in_progress" }),
        &mut Tx::default(),
    );
    assert_eq!(keys::ghost(app, &idle()), None);
}

#[test]
fn a_letter_typed_elsewhere_lands_in_the_box() {
    let (mut app, _) = app(Some("idle"), sent);
    write(&mut app, "ab");
    let c = |c: &str| KeyEvent {
        key: Key::Text(c.into()),
        mods: Mods::NONE,
    };
    assert!(keys::elsewhere(&mut app, &c("c"), &mut Tx::default()));
    assert_eq!(here(&app), "abc");
    // Space presses whatever is focused, and a menu or Settings has the keys.
    assert!(!keys::elsewhere(&mut app, &c(" "), &mut Tx::default()));
    app.nav.settings = Some("general");
    assert!(!keys::elsewhere(&mut app, &c("d"), &mut Tx::default()));
}

#[test]
fn keys_that_share_a_frame_land_in_order() {
    let words = "Look at @src/lib/a.ts and tell me";
    for run in 2..6 {
        let (app, _) = app(Some("idle"), sent);
        let mut on = Window::new(app);
        for burst in words.chars().collect::<Vec<_>>().chunks(run) {
            for c in burst {
                on.0.key(KeyEvent {
                    key: Key::Text((*c).into()),
                    mods: Mods::NONE,
                });
            }
            on.1 += 1.0 / 60.0;
            on.0.frame(on.1);
        }
        assert_eq!(here(&on.0.state), words, "{run} keys to a frame");
    }
}
