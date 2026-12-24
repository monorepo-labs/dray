//! What a send does step by step, and what each key does in the box.

use std::sync::{Arc, Mutex};

use rune::{Key, KeyEvent, Mods, TextEdit, Tx};
use ui_base::dray_core::attachments::Attachment;
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::dray_core::store::SessionStatus;
use ui_base::kit::{Dialog, Input};
use ui_base::store::fixture::event_json;
use ui_base::store::{Errand, GiveBack, Load, Prompt, Ran, Store};
use ui_base::{Action, App, Cover, Page, Part, Place, Reply, Start, Value, fixture, json, snapshot};

use crate::state::{self, state, text};
use crate::{Composer, errands, fit, keys, send};

/// Stands where the new-task page and the notices do, and keeps what it heard.
struct Around;

#[derive(Default)]
struct Heard {
    said: Vec<String>,
    /// Texts put in a composer, and in whose.
    wrote: Vec<(Option<String>, String)>,
    blocked: bool,
    covered: bool,
    marks: bool,
    held: Option<String>,
    /// Takes every key typed in the box, as dictation and an open menu do.
    listens: bool,
    /// A dialog with a field is up.
    asks: Option<TextEdit>,
}

impl Part for Around {
    fn id(&self) -> &'static str {
        "around"
    }

    fn draw(&self, place: Place, app: &App) -> Option<rune::El> {
        let heard = app.part::<Heard>()?;
        if let (Place::Overlay, Some(words)) = (&place, &heard.asks) {
            let field = Input::new("asked/name", words, "Name").build(app.look(), |field| {
                field
                    .autofocus()
                    .on_edit_opt(|app: &mut App| app.part_mut::<Heard>().asks.as_mut())
            });
            let close = |app: &mut App, _: &mut Tx| app.part_mut::<Heard>().asks = None;
            app.float(|layer| {
                Dialog::new("asked", "Name it")
                    .child(field)
                    .build(app.look(), layer, close)
            });
        }
        Some(heard).filter(|h| h.marks)?;
        let (what, of) = match place {
            Place::ComposerMenu(of) => ("menu", of),
            Place::ComposerSend(of) => ("microphone", of),
            _ => return None,
        };
        Some(rune::el().key(format!("{what}-of-{}", of.unwrap_or("new"))))
    }

    fn typing_key(&self, _: Option<&str>, _: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
        app.part::<Heard>().is_some_and(|h| h.listens)
    }

    fn key_last(&self, key: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
        let bare = key.key == Key::Escape && key.mods == Mods::NONE;
        if bare {
            app.part_mut::<Heard>().said.push("escape, and nobody had it".into());
        }
        bare
    }

    fn blocks_send(&self, _: Option<&str>, app: &App) -> bool {
        app.part::<Heard>().is_some_and(|h| h.blocked)
    }

    fn cover(&self, app: &App) -> Option<Cover> {
        app.part::<Heard>().filter(|h| h.covered).map(|_| Cover::Over)
    }

    fn holds_send(&self, _: Option<&str>, app: &App) -> Option<String> {
        app.part::<Heard>()?.held.clone()
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        let typed = text(app, &None).to_string();
        let Heard { said, wrote, .. } = app.part_mut::<Heard>();
        match action {
            Action::Compose { session, text, .. } => wrote.push((session.clone(), text.clone())),
            Action::Sending(_) => said.push(format!("sending, with {typed:?} in the box")),
            Action::PromptSent(Prompt { id: Some(_), .. }) => said.push("made".into()),
            Action::GiveBack(GiveBack { prompt, .. }) if prompt.id.is_some() => {
                said.push("not made".into());
                // As the page does, for a reader still on it.
                state::write(app, &None, prompt.text.clone(), tx);
            }
            _ => {}
        }
        false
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
    start_in(&mut app, Some(fixture::DRAY));
    if let Some(id) = session {
        app.store.open(id).load = Load::Ready;
    }
    app.chats(|_| ());
    state::sync(&mut app, &mut Tx::default());
    (app, asked)
}

fn start_in(app: &mut App, project: Option<&str>) {
    app.store.project = project.map(String::from);
}

fn sent(_: &str, _: &Value) -> Reply {
    Ok(json!({ "snapshot": null, "queued": null, "issues": [] }))
}

fn write(app: &mut App, said: &str) {
    let key = state::current(app).expect("a composer");
    state::write(app, &key, said.into(), &mut Tx::default());
}

fn submit(app: &mut App) -> bool {
    let went = send::submit(app, &mut Tx::default());
    told(app);
    went
}

/// What the store has to say is passed on after an event or a frame.
fn told(app: &mut App) {
    app.server_event("nothing", Value::Null, &mut Tx::default());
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
    app.store.error.as_deref()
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
}

#[test]
fn a_queued_one_leaves_its_row_to_the_queue_and_comes_back_on_escape() {
    let (mut app, asked) = app(Some("working"), |cmd, _| match cmd {
        "send_msg" => Ok(
            json!({ "snapshot": null, "queued": { "id": "q1", "sessionId": "working", "text": "And the docs", "attachmentPaths": [] }, "issues": [] }),
        ),
        "cancel_queued" => {
            Ok(json!({ "id": "q1", "sessionId": "working", "text": "And the docs", "attachmentPaths": [] }))
        }
        _ => Ok(Value::Null),
    });
    write(&mut app, "And the docs");
    submit(&mut app);
    assert_eq!(prompts(&app.store, "working"), [""; 0]);
    let queue = json!({ "sessionId": "working", "queued": [{ "id": "q1", "sessionId": "working", "text": "And the docs", "attachmentPaths": [] }] });
    app.server_event("queue_changed", queue, &mut Tx::default());

    write(&mut app, "typed since");
    let escape = KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    };
    assert!(keys::elsewhere(&mut app, &escape, &mut Tx::default()));
    told(&mut app);
    assert_eq!(here(&app), "typed since\nAnd the docs");
    assert!(!app.store.queued.contains_key("working"));
    assert_eq!(calls(&asked, "cancel_queued").len(), 1);
    // With none waiting it is nobody's, and never the running turn's.
    assert!(!keys::elsewhere(&mut app, &escape, &mut Tx::default()));
    assert!(calls(&asked, "interrupt_session").is_empty());
}

/// A document's order: the menu or the recording, the queue, then the page behind.
#[test]
fn an_escape_the_box_has_no_use_for_goes_on_to_the_page() {
    let (mut app, asked) = app(Some("working"), |cmd, _| match cmd {
        "cancel_queued" => Ok(json!({ "id": "q1", "sessionId": "working", "text": "x", "attachmentPaths": [] })),
        _ => Ok(Value::Null),
    });
    let queue = json!({ "sessionId": "working", "queued": [{ "id": "q1", "sessionId": "working", "text": "x", "attachmentPaths": [] }] });
    app.server_event("queue_changed", queue, &mut Tx::default());
    let escape = |app: &mut App, mods| {
        let key = KeyEvent { key: Key::Escape, mods };
        let taken = keys::typed(app, &key, &mut Tx::default());
        told(app);
        (
            taken,
            calls(&asked, "cancel_queued").len(),
            app.part::<Heard>().unwrap().said.len(),
        )
    };
    app.part_mut::<Heard>().listens = true;
    assert_eq!(escape(&mut app, Mods::NONE), (true, 0, 0));
    app.part_mut::<Heard>().listens = false;
    assert_eq!(escape(&mut app, Mods::NONE), (true, 1, 0));
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    assert_eq!(escape(&mut app, shift), (false, 1, 0));
    assert_eq!(escape(&mut app, Mods::NONE), (true, 1, 1));
    assert!(
        calls(&asked, "interrupt_session").is_empty(),
        "never the running turn's"
    );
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
    start_in(&mut app, None);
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
    start_in(&mut app, Some("/:no-project"));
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

fn shot(name: &str) -> Attachment {
    let shot = json!({ "path": format!("/{name}"), "name": name, "isImage": true, "size": 1, "mimeType": "image/png", "preview": null });
    serde_json::from_value(shot).unwrap()
}

fn back(session: Option<&str>, text: &str, to: Option<&str>, append: bool) -> GiveBack {
    let prompt = Prompt {
        session: session.map(String::from),
        text: text.into(),
        attachments: vec![shot(text)],
        ..Prompt::default()
    };
    let to = to.map(String::from);
    GiveBack {
        prompt,
        to,
        append,
        taken: false,
    }
}

fn pinned(app: &App, key: Option<&str>) -> Vec<String> {
    ui_attachments::files(app, key).into_iter().map(|f| f.name).collect()
}

#[test]
fn what_comes_back_never_writes_over_what_was_typed_since() {
    let (mut app, _) = app(Some("idle"), sent);
    let tx = &mut Tx::default();
    write(&mut app, "typed since");
    app.act(Action::GiveBack(back(Some("idle"), "a", Some("idle"), false)), tx);
    assert_eq!(here(&app), "typed since", "only an empty box takes the words");
    assert_eq!(pinned(&app, Some("idle")), ["a"], "and the files come back either way");

    // One queued behind a start that failed goes to the new task's box.
    state::write(&mut app, &None, "half a thought".into(), tx);
    app.act(Action::GiveBack(back(Some("gone"), "b", None, true)), tx);
    assert_eq!(text(&app, &None), "half a thought\n\nb");
    assert_eq!(pinned(&app, None), ["b"]);
    assert_eq!(here(&app), "typed since");
}

#[test]
fn a_follow_up_that_failed_waits_in_its_own_chat_wherever_the_reader_went() {
    let (mut app, _) = app(Some("idle"), |cmd, _| match cmd {
        "send_msg" => Err(json!("lost the connection to This Mac")),
        _ => Ok(Value::Null),
    });
    ui_attachments::restore(&mut app, Some("idle"), vec![shot("plan")], &mut Tx::default());
    write(&mut app, "go on");
    assert!(send::submit(&mut app, &mut Tx::default()));
    assert_eq!((here(&app), pinned(&app, Some("idle"))), ("", vec![]));
    write(&mut app, "typed since");
    app.store.open("done").load = Load::Ready;
    app.nav.session = Some("done".into());
    app.chats(|_| ());
    state::sync(&mut app, &mut Tx::default());
    told(&mut app);
    assert_eq!(
        (here(&app), error(&app)),
        ("", None),
        "the task gone to is left as it was"
    );
    assert_eq!(text(&app, &idle()), "typed since\ngo on");
    assert_eq!(pinned(&app, Some("idle")), ["plan"]);
}

#[test]
fn a_handoff_that_failed_stays_out_of_the_box() {
    let (mut app, _) = app(Some("idle"), |cmd, _| match cmd {
        "send_msg" => Err(json!("no")),
        _ => Ok(Value::Null),
    });
    for there in ["half a thought", ""] {
        write(&mut app, there);
        app.act(Action::SendPrompt("Commit your changes".into()), &mut Tx::default());
        told(&mut app);
        assert_eq!((here(&app), error(&app)), (there, Some("no")));
    }
}

#[test]
fn what_comes_back_leaves_the_caret_where_the_reader_types() {
    let (mut app, _) = app(Some("idle"), sent);
    let caret = |app: &mut App| state::editor(app, &idle()).unwrap().caret();
    let tx = &mut Tx::default();
    write(&mut app, "typed since");
    app.act(Action::GiveBack(back(Some("idle"), "a", Some("idle"), true)), tx);
    assert!(here(&app).starts_with("typed since\n"));
    assert_eq!(caret(&mut app), "typed since".len());

    // Files alone bring no line of their own.
    write(&mut app, "typed since");
    let mut files = back(Some("idle"), "b", Some("idle"), true);
    files.prompt.text.clear();
    app.act(Action::GiveBack(files), tx);
    assert_eq!(here(&app), "typed since");
    assert!(pinned(&app, Some("idle")).contains(&"b".into()));

    // One the reader took back is theirs to go on with.
    let mut taken = back(Some("idle"), "c", Some("idle"), true);
    taken.taken = true;
    app.act(Action::GiveBack(taken), tx);
    assert_eq!(caret(&mut app), here(&app).len());
}

#[test]
fn a_draft_that_would_not_start_gets_its_files_back() {
    let (mut app, _) = app(None, sent);
    let mut of = back(None, "a", None, false);
    (of.prompt.id, of.prompt.draft) = (Some("new".into()), Some("d1".into()));
    app.act(Action::GiveBack(of), &mut Tx::default());
    assert_eq!(pinned(&app, Some("draft:d1")), ["a"]);
    assert_eq!(pinned(&app, None), [""; 0]);
}

#[test]
fn a_refused_reply_is_a_reply_again() {
    let (mut app, _) = app(Some("idle"), sent);
    let mut of = back(Some("idle"), "a", Some("idle"), false);
    let to = json!({ "eventId": "e1", "text": "the words", "role": "assistant" });
    of.prompt.reply_to = serde_json::from_value(to).ok();
    assert!(of.prompt.reply_to.is_some());
    app.act(Action::GiveBack(of), &mut Tx::default());
    assert!(ui_base::reply(&app, "idle").is_some());
}

#[test]
fn a_prompt_with_no_files_for_a_machine_that_is_up_goes_at_once() {
    let (mut app, _) = app(Some("idle"), sent);
    let errand = Errand::Wake {
        session: "idle".into(),
        server: "box".into(),
        row: "row".into(),
        prompt: Prompt::default(),
    };
    app.act(Action::Errand(7, errand), &mut Tx::default());
    // Nobody waits on it here, and an answer nobody waits on is no harm.
    app.chats(|store| store.ran(7, Ok(Ran::Done)));
    assert!(app.cloud.held_through_resume().is_empty());
}

/// `idle` on a sandbox that is stopped, or never comes back up.
fn asleep(app: &mut App) {
    let of = json!([{ "id": "box", "status": "disconnected", "boat": { "phase": "stopped" } }]);
    app.cloud.set_servers(serde_json::from_value(of).expect("a server"));
    let item = app.store.sessions.iter_mut().find(|i| i.session_id == "idle");
    item.expect("a task").cwd = "dray://box/repo".into();
}

fn kept(app: &App) -> Vec<String> {
    let held = app.cloud.held_through_resume().into_iter();
    held.map(|h| h.message).collect()
}

#[test]
fn every_prompt_for_a_sleeping_machine_is_kept_from_enter_till_it_ends() {
    let (mut app, _) = app(Some("idle"), sent);
    asleep(&mut app);
    for said in ["one", "two"] {
        send::prompt(&mut app, said.into(), &mut Tx::default());
    }
    assert_eq!(kept(&app), ["one", "two"], "the one in line too");
    let one = Prompt {
        held: app.cloud.held_through_resume().first().map(|h| h.id.clone()),
        ..Prompt::default()
    };
    app.act(Action::PromptSent(one), &mut Tx::default());
    assert_eq!(kept(&app), ["two"]);
}

/// The Tauri app's file keeps its copy, so each app may offer the same words:
/// neither may send them by itself.
#[test]
fn a_prompt_held_by_the_app_before_is_offered_once_and_never_sent() {
    let (mut app, asked) = app(Some("idle"), sent);
    asleep(&mut app);
    app.cloud.hold_through_resume(Some("idle"), "one");
    app.cloud.hold_through_resume(None, "two");
    for _ in 0..2 {
        state::hold_back(&mut app);
        told(&mut app);
    }
    assert_eq!(state::text(&app, &Some("idle".into())), "one");
    assert_eq!(state::text(&app, &None), "two");
    assert!(kept(&app).is_empty());
    assert!(asked.lock().unwrap().iter().all(|(cmd, _)| cmd != "send_msg"));
}

/// A bot that moves takes its half-written words along, by what it heard of them.
#[test]
fn words_that_land_in_a_box_off_screen_are_told() {
    let (mut app, _) = app(None, sent);
    app.cloud.hold_through_resume(Some("idle"), "Go on");
    state::hold_back(&mut app);
    let key = Some("idle".to_string());
    state::pasted(&mut app, &key, "!".into(), &mut Tx::default());
    assert_eq!(text(&app, &key), "Go on!");
    let wrote = &app.part::<Heard>().unwrap().wrote;
    assert_eq!(wrote[..], [(key.clone(), "Go on".into()), (key, "Go on!".into())]);
}

#[test]
fn a_prompt_for_a_machine_that_is_up_is_not_kept() {
    let (mut app, _) = app(Some("idle"), sent);
    send::prompt(&mut app, "one".into(), &mut Tx::default());
    assert_eq!(kept(&app), [""; 0]);
}

#[test]
fn a_send_that_failed_behind_the_reader_lets_its_words_go() {
    let (mut app, _) = app(Some("idle"), |cmd, args| match cmd {
        "send_msg" => Err(json!("gone")),
        _ => sent(cmd, args),
    });
    let prompt = Prompt {
        session: Some("idle".into()),
        text: "Go on".into(),
        held: Some(app.cloud.hold_through_resume(Some("idle"), "Go on")),
        ..Prompt::default()
    };
    app.chats(|store| {
        store.send(prompt);
        store.select("working");
    });
    told(&mut app);
    assert_eq!(kept(&app), [""; 0]);
}

#[test]
fn a_clone_that_fails_has_the_clouds_own_notice() {
    let (mut app, _) = app(None, sent);
    app.act(Action::NotPlaced("no disk".into()), &mut Tx::default());
    assert_eq!(app.cloud.cloud_failure().unwrap().message, "no disk");
    assert_eq!(error(&app), None);
    errands::let_go(&app, &Prompt::default());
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
fn a_box_that_comes_up_behind_a_dialog_waits_for_the_keyboard() {
    let (app, _) = app(Some("idle"), sent);
    let mut on = Window::new(app);
    on.0.update(|app, _| app.part_mut::<Heard>().asks = Some(TextEdit::new("")));
    on.0.frame(0.1);
    on.0.update(|app, tx| app.act(Action::Go(Page::NewTask), tx));
    for _ in 0..3 {
        on.0.frame(0.1);
    }
    let behind = |on: &mut Window| state(&mut on.0.state).shown.as_ref().unwrap().editor.focused();
    assert!(!behind(&mut on), "it asked over the dialog's field");
    on.typed("Zed");
    let name = on.0.state.part::<Heard>().unwrap().asks.as_ref();
    assert_eq!(name.expect("still up").text.as_str(), "Zed");
    assert_eq!(here(&on.0.state), "");
    on.key(Key::Escape, false);
    on.0.frame(0.2);
    assert!(behind(&mut on));
    on.typed("fix");
    assert_eq!(here(&on.0.state), "fix", "its turn, once the dialog is gone");
}

#[test]
fn an_open_drafts_menu_and_microphone_are_its_own() {
    let (mut app, _) = app(None, sent);
    app.nav.page = Page::NewTask;
    app.part_mut::<Heard>().marks = true;
    app.part_mut::<Start>().draft = Some("d".into());
    let on = Window::new(app);
    let drawn: Vec<_> = on.0.elements().into_iter().filter_map(|e| e.key).collect();
    for key in ["menu-of-draft:d", "microphone-of-draft:d"] {
        assert!(drawn.iter().any(|k| k == key), "{key}");
    }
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
fn a_server_coming_back_replaces_its_own_guesses_alone() {
    let (mut app, _) = app(Some("idle"), sent);
    app.store.servers.note("working", "box");
    let tx = &mut Tx::default();
    let state = |id: &str, text: &str| json!({ "suggestions": [{ "sessionId": id, "text": text }] });
    Composer.event_from("local", "live_state", &state("idle", "Here"), &mut app, tx);
    Composer.event_from("box", "live_state", &state("working", "There"), &mut app, tx);
    let guess = |app: &App, id: &str| crate::suggest::of(app, id).map(String::from);
    assert_eq!(guess(&app, "idle").as_deref(), Some("Here"));
    Composer.event_from("box", "prompt_suggestions_changed", &json!(false), &mut app, tx);
    Composer.event_from("box", "live_state", &json!({}), &mut app, tx);
    assert_eq!(
        guess(&app, "idle").as_deref(),
        Some("Here"),
        "the switch is this machine's"
    );
    assert_eq!(guess(&app, "working"), None);
}

#[test]
fn a_machine_is_told_this_ones_switch_as_it_connects() {
    use ui_base::servers::{SERVER_CONNECTED, fixture::server_json};
    let (mut app, _) = app(Some("idle"), sent);
    let tx = &mut Tx::default();
    app.server_event("servers_changed", json!([server_json("mini", json!({}))]), tx);
    let told = Arc::new(Mutex::new(Vec::new()));
    let hear = |app: &mut App, on: bool| {
        app.answers(&[("prompt_suggestions", json!(on))]);
        let told = told.clone();
        app.answer_elsewhere(move |server, cmd, args| {
            told.lock().unwrap().push(format!("{server} {cmd} {}", args["on"]));
            Ok(Value::Null)
        });
    };
    hear(&mut app, false);
    Composer.event_from("mini", SERVER_CONNECTED, &Value::Null, &mut app, tx);
    assert!(told.lock().unwrap().is_empty(), "nothing to say before it is read");
    crate::suggest::connected(&mut app);
    Composer.event_from("mini", SERVER_CONNECTED, &Value::Null, &mut app, tx);
    let line = "mini set_prompt_suggestions false";
    assert_eq!(*told.lock().unwrap(), [line, line]);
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
fn a_page_over_the_app_has_the_keys_till_it_goes() {
    let (app, _) = app(Some("idle"), sent);
    let mut on = Window::new(app);
    on.typed("ab");
    on.0.state.part_mut::<Heard>().covered = true;
    on.0.frame(0.5);
    on.typed("cd");
    assert_eq!(here(&on.0.state), "ab");
    on.0.state.part_mut::<Heard>().covered = false;
    on.0.frame(1.0);
    on.typed("ef");
    assert_eq!(here(&on.0.state), "abef");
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
