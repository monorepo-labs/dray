//! The row as a reader works it: picks, closes, reopens, a bot's tasks and picks.

#[path = "../fixtures/holder.rs"]
mod holder;

use holder::{Holder, Kept, terminal};
use rune::{El, Key, KeyEvent, Mods, Tx, col, el};
use ui_base::kit::At;
use ui_base::store::fixture::session_json;
use ui_base::{
    Action, App, DigitRow, Page, Part, Place, Shortcut, TerminalPlace, Turn, Value, View, fixture, json, offscreen,
    pressed,
};

use crate::row::{Row, Rows, items, own_view, project_title, row, rows, turns};
use crate::tasks::PickKind;
use crate::{Tabs, acts, keys, new_task, rename, strip, terminals};

fn on(session: &str) -> App {
    let mut app = App::with_parts(&[&Tabs, &Holder]);
    fixture::world(&mut app);
    app.nav.page = Page::Task;
    app.nav.session = Some(session.into());
    app
}

/// Chat, Diff, two pages, a file and a terminal, on Chat.
fn mixed() -> App {
    let mut app = on("idle");
    holder::fill(&mut app, "idle");
    terminal(&mut app, "idle");
    rows(&app).remember("idle", |m| m.changes = true);
    drawn(&app);
    app
}

fn bot() -> App {
    let mut app = on("bot-chat");
    app.store.land_sessions(holder::bot_sessions());
    app
}

/// A transcript with nothing said in it, as the server reads it.
fn read(id: &str) -> Value {
    session_json(id, id, "2026-01-01T08:00:00Z", json!({ "events": [] }))
}

fn shown(app: &App) -> Row {
    row(app).expect("a session is on screen")
}

fn drawn(app: &App) -> Vec<String> {
    items(app, &shown(app)).into_iter().map(|i| i.key).collect()
}

fn lit(app: &App) -> Option<String> {
    items(app, &shown(app)).into_iter().find(|i| i.active).map(|i| i.key)
}

fn tx() -> Tx {
    Tx::default()
}

fn press(app: &mut App, key: &str) {
    acts::press(app, key, &mut tx());
}

fn close(app: &mut App, key: &str) {
    acts::close(app, key, &mut tx());
}

fn chord(app: &mut App, c: char, shift: bool) -> bool {
    let key = KeyEvent {
        key: Key::Command(c),
        mods: Mods {
            cmd: true,
            shift,
            ..Mods::default()
        },
    };
    keys::key(&key, app, &mut tx())
}

fn digit(app: &mut App, slot: usize) -> bool {
    Tabs.digit(DigitRow::TabPick, slot, app, &mut tx())
}

#[test]
fn a_fresh_row_is_the_chat_alone() {
    let app = on("idle");
    assert_eq!(drawn(&app), ["chat"]);
    assert_eq!(lit(&app).as_deref(), Some("chat"));
}

#[test]
fn a_view_reached_some_other_way_gets_its_tab_and_keeps_it() {
    let mut app = on("idle");
    app.act(Action::Show(View::Changes), &mut tx());
    assert_eq!(drawn(&app), ["chat", "changes"]);
    app.act(Action::Show(View::Chat), &mut tx());
    assert_eq!(drawn(&app), ["chat", "changes"]);
}

#[test]
fn an_open_file_takes_the_files_tabs_place_and_the_last_gives_it_back() {
    let mut app = on("idle");
    acts::add_view(&mut app, PickKind::Files, &mut tx());
    assert_eq!(drawn(&app), ["chat", "files"]);
    app.store.files.open("idle", "/a", None);
    assert_eq!(drawn(&app), ["chat", "file:/a"]);
    close(&mut app, "file:/a");
    assert_eq!(drawn(&app), ["chat", "files"]);
    assert_eq!(lit(&app).as_deref(), Some("files"));
}

#[test]
fn closing_the_lit_tab_moves_to_its_left_then_its_right() {
    let mut app = mixed();
    let order = drawn(&app);
    press(&mut app, "blank:0");
    close(&mut app, "blank:0");
    let left = &order[order.iter().position(|k| k == "blank:0").unwrap() - 1];
    assert_eq!(lit(&app).as_ref(), Some(left));
    // With nothing to its left, the one on its right.
    rows(&app).remember("idle", |m| m.order.rotate_left(1));
    assert_eq!(drawn(&app)[0], "changes");
    press(&mut app, "changes");
    let right = drawn(&app)[1].clone();
    close(&mut app, "changes");
    assert_eq!(lit(&app), Some(right));
}

#[test]
fn closing_a_tab_that_is_not_lit_leaves_the_reader_where_they_are() {
    let mut app = mixed();
    close(&mut app, "terminal");
    assert_eq!(lit(&app).as_deref(), Some("chat"));
    assert!(!drawn(&app).contains(&"terminal".into()));
}

#[test]
fn reopening_puts_a_tab_back_in_its_slot_unlit() {
    let mut app = mixed();
    let order = drawn(&app);
    close(&mut app, "page:1");
    close(&mut app, "changes");
    acts::reopen(&mut app, &mut tx());
    acts::reopen(&mut app, &mut tx());
    // A page comes back parked in a blank.
    let back: Vec<_> = order
        .iter()
        .map(|k| if k == "page:1" { "blank:9".into() } else { k.clone() })
        .collect();
    assert_eq!(drawn(&app), back);
    assert_eq!(lit(&app).as_deref(), Some("chat"));
    acts::reopen(&mut app, &mut tx());
    assert_eq!(drawn(&app), back);
}

#[test]
fn chords_step_wrap_and_pick_by_position() {
    let mut app = mixed();
    let order = drawn(&app);
    assert!(chord(&mut app, '{', true));
    assert_eq!(lit(&app).as_ref(), order.last());
    assert!(chord(&mut app, '}', true));
    assert_eq!(lit(&app).as_deref(), Some("chat"));
    assert!(digit(&mut app, 1));
    assert_eq!(lit(&app), Some(order[1].clone()));
    assert!(digit(&mut app, 8));
    assert_eq!(lit(&app).as_ref(), order.last());
    // Past the row's end: taken, and nothing moves.
    assert!(digit(&mut app, 7));
    assert_eq!(lit(&app).as_ref(), order.last());
}

#[test]
fn the_close_chord_is_left_alone_on_chat() {
    let mut app = mixed();
    assert!(!chord(&mut app, 'w', false));
    press(&mut app, "terminal");
    assert!(chord(&mut app, 'w', false));
    assert!(!drawn(&app).contains(&"terminal".into()));
}

#[test]
fn a_dropped_tab_keeps_its_new_slot() {
    let mut app = mixed();
    let mut order = drawn(&app);
    let to = order.len() - 1;
    crate::drag::drags(order.clone()).commit(&mut app, &mut tx(), 0, to);
    order.rotate_left(1);
    assert_eq!(drawn(&app), order);
    // The move is written already, so the next one is not held up.
    crate::drag::drags(order.clone()).commit(&mut app, &mut tx(), 0, to);
    order.rotate_left(1);
    assert_eq!(drawn(&app), order);
}

#[test]
fn a_second_click_renames_and_saves_what_changed() {
    let mut app = mixed();
    app.answers(&[("rename_session", json!(null))]);
    press(&mut app, "chat");
    assert!(rows(&app).rename.is_none());
    press(&mut app, "chat");
    let title = rows(&app)
        .rename
        .as_ref()
        .expect("the second click opens it")
        .edit
        .text
        .clone();
    assert_eq!(title, app.store.session("idle").unwrap().title);
    rename::finish(&mut app, true);
    assert!(rows(&app).rename.is_none());
}

#[test]
fn a_title_of_two_lines_is_drawn_on_one_and_left_as_it_is_kept() {
    let mut app = mixed();
    let kept = "Fix  the login\nand its test";
    app.chats(|s| {
        let item = s.sessions.iter_mut().find(|i| i.session_id == "idle").unwrap();
        item.title = kept.into();
    });
    let labels: Vec<_> = items(&app, &shown(&app)).into_iter().map(|i| i.label).collect();
    assert!(
        labels.iter().any(|l| l.ends_with("/ Fix the login and its test")),
        "{labels:?}"
    );
    press(&mut app, "chat");
    press(&mut app, "chat");
    assert_eq!(
        rows(&app).rename.as_ref().expect("it is open").edit.text,
        "Fix  the loginand its test"
    );
    assert!(!rename::finish(&mut app, true), "nothing was typed");
}

/// `if (!e.metaKey) e.stopPropagation()`, which off a Mac is every chord.
#[test]
fn a_title_being_edited_keeps_the_chords_it_is_typed_under() {
    let mut app = mixed();
    let new_page = KeyEvent {
        key: Key::Command('t'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert!(!Tabs.key_first(&new_page, &mut app, &mut tx()));
    press(&mut app, "chat");
    press(&mut app, "chat");
    let kept = Tabs.key_first(&new_page, &mut app, &mut tx());
    assert_eq!(kept, cfg!(not(target_os = "macos")));
}

/// The field with a button before it, and the app's chords behind both.
struct Titled;
impl Part for Titled {
    fn id(&self) -> &'static str {
        "titled"
    }
    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let before = el().key("before").size(20.0, 20.0).role("button").focusable(true);
        matches!(place, Place::Frame).then(|| col().child(before).children(rename::renaming(app, "idle")))
    }
    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let next = pressed(app, Shortcut::ModelNext, key, tx);
        app.nav.panel_foot += f32::from(next);
        next
    }
}

#[test]
fn shift_tab_leaves_the_title_and_never_changes_the_model() {
    let mut app = App::with_parts(&[&Tabs, &Holder, &Titled]);
    fixture::world(&mut app);
    app.nav.page = Page::Task;
    app.nav.session = Some("idle".into());
    let mut rt = offscreen(app);
    let back = |rt: &mut rune::Runtime<App>| {
        let mods = Mods {
            shift: true,
            ..Mods::default()
        };
        rt.key(KeyEvent { key: Key::Tab, mods });
        rt.frame(0.0);
        rt.frame(0.0);
    };
    rt.frame(0.0);
    rt.update(|app, tx| assert!(rename::start(app, "idle", tx)));
    rt.frame(0.0);
    rt.frame(0.0);
    back(&mut rt);
    assert!(rows(&rt.state).rename.is_none(), "it is left");
    assert_eq!(rt.state.nav.panel_foot, 0.0, "the model stays");
    back(&mut rt);
    assert_eq!(rt.state.nav.panel_foot, 1.0, "the chord is the app's again");
}

#[test]
fn a_title_is_saved_on_blur_and_dropped_with_its_tab() {
    let edited = || {
        let mut app = mixed();
        app.answers(&[("rename_session", json!(null))]);
        press(&mut app, "chat");
        press(&mut app, "chat");
        app.part_mut::<Rows>().rename.as_mut().unwrap().edit = rune::TextEdit::new("Renamed");
        app
    };
    assert!(rename::leave(&mut edited()));
    let mut app = edited();
    press(&mut app, "changes");
    assert!(!rename::leave(&mut app));
}

#[test]
fn a_double_click_that_picks_the_chat_does_not_rename() {
    let mut app = mixed();
    app.nav.view = View::Changes;
    press(&mut app, "chat");
    press(&mut app, "chat");
    assert!(rows(&app).rename.is_none());
}

#[test]
fn a_bots_chat_is_not_renamed_here() {
    let mut app = bot();
    press(&mut app, "chat");
    press(&mut app, "chat");
    assert!(rows(&app).rename.is_none());
}

#[test]
fn a_bots_task_opens_as_a_tab_and_keeps_the_bots_row() {
    let mut app = bot();
    app.act(
        Action::OpenTask {
            id: "task-a".into(),
            alone: false,
        },
        &mut tx(),
    );
    assert_eq!(app.nav.session.as_deref(), Some("task-a"));
    assert_eq!(shown(&app).id, "bot-chat");
    assert_eq!(lit(&app).as_deref(), Some("task:task-a"));
    press(&mut app, "chat");
    assert_eq!(app.nav.session.as_deref(), Some("bot-chat"));
    assert_eq!(lit(&app).as_deref(), Some("chat"));
    assert_eq!(drawn(&app), ["chat", "task:task-a"]);
}

/// As React's row does: a link in a task's chat opens over the task, one in the
/// bot's own chat gets a tab, and the machine it is on has no say.
#[test]
fn a_tasks_file_opens_over_it_and_the_bots_own_as_a_tab_on_any_machine() {
    for cwd in ["/home/ada/dray", "dray://mini/home/ada/dray"] {
        let mut app = bot();
        let mut sessions = holder::bot_sessions();
        sessions[1]["cwd"] = json!(cwd);
        sessions[1]["projectPath"] = json!(cwd);
        app.store.land_sessions(sessions);
        let clip = format!("{cwd}/run.mp4");
        let (id, alone) = ("task-a".to_string(), false);
        app.act(Action::OpenTask { id, alone }, &mut tx());
        app.store.files.open("task-a", &clip, None);
        app.nav.view = View::Files;
        assert_eq!(drawn(&app), ["chat", "task:task-a"], "{cwd}");
        assert_eq!(lit(&app).as_deref(), Some("task:task-a"), "{cwd}");
        press(&mut app, "chat");
        app.store.files.open("bot-chat", &clip, None);
        app.nav.view = View::Files;
        let tab = format!("file:{clip}");
        assert!(drawn(&app).contains(&tab), "{cwd}");
        assert_eq!(lit(&app), Some(tab), "{cwd}");
    }
}

#[test]
fn a_task_opened_alone_has_a_row_of_its_own() {
    let mut app = bot();
    app.act(
        Action::OpenTask {
            id: "task-a".into(),
            alone: true,
        },
        &mut tx(),
    );
    assert_eq!(
        shown(&app),
        Row {
            id: "task-a".into(),
            strip: None
        }
    );
}

#[test]
fn a_settled_task_is_climbed_up_to_its_bot() {
    let mut app = bot();
    let settled = session_json(
        "old",
        "Old work",
        "2026-01-01T08:00:00Z",
        json!({
            "archived": true, "parentSessionId": "bot-chat",
        }),
    );
    let mut read = settled.clone();
    read["events"] = json!([]);
    app.answers(&[
        ("session_index_item", settled),
        ("get_session_by_id", read),
        ("mark_session_read", json!(null)),
    ]);
    app.act(
        Action::OpenTask {
            id: "old".into(),
            alone: false,
        },
        &mut tx(),
    );
    assert_eq!(drawn(&app), ["chat", "task:old"]);
    let titles: Vec<_> = items(&app, &shown(&app)).into_iter().map(|i| i.label).collect();
    assert_eq!(titles[1], "Old work");
}

#[test]
fn a_bots_diff_opens_on_its_newest_task_and_files_on_its_own_folder() {
    let mut app = bot();
    acts::add_view(&mut app, PickKind::Changes, &mut tx());
    acts::add_view(&mut app, PickKind::Files, &mut tx());
    acts::add_view(&mut app, PickKind::Files, &mut tx());
    let labels: Vec<_> = items(&app, &shown(&app)).into_iter().map(|i| i.label).collect();
    assert_eq!(
        labels,
        ["Developer", "Port the settings page", "Developer", "Developer"]
    );
    assert_eq!(app.nav.view, View::Pick);
}

#[test]
fn an_unsaved_file_has_its_dot_on_its_tab() {
    let mut app = on("idle");
    app.store.files.open("idle", "/a.md", None);
    let store = ui_docs::files_key("idle");
    ui_docs::sync_doc(&mut app, &store, "/a.md", "one");
    let dot = |app: App| {
        let view = |app: &App, _: &mut rune::Cx<App>| {
            let tab = crate::files::tabs(app, "idle").remove(0);
            col().size(40.0, 40.0).items_start().child(tab.icon)
        };
        let mut rt = rune::Runtime::new(app, view, (40.0, 40.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let dot = rt
            .elements()
            .into_iter()
            .find(|e| e.label.as_deref() == Some("Unsaved"));
        (dot.map(|e| e.rect), rt.state)
    };
    let (clean, mut app) = dot(app);
    assert_eq!(clean, None);
    let draft = ui_docs::edit(&mut app, &store, "/a.md");
    draft.expect("read").replace_text("two");
    assert_eq!(
        dot(app).0,
        Some([10.0, -2.0, 6.0, 6.0]),
        "on the icon's top right corner"
    );
}

#[test]
fn a_picks_files_are_tabs_of_the_row_and_reopen_only_while_it_shows_them() {
    let mut app = bot();
    let key = acts::add_view(&mut app, PickKind::Files, &mut tx()).unwrap();
    let id = key.strip_prefix("pick:").unwrap().to_string();
    // The bot's own folder is read off its chat's entry.
    app.store.files.open(&format!("pick:{id}:bot-chat"), "/a:b", None);
    let file = format!("pickfile:{id}:/a:b");
    assert_eq!(drawn(&app), ["chat".to_string(), file.clone()]);
    assert_eq!(lit(&app).as_ref(), Some(&file));
    close(&mut app, &file);
    assert_eq!(drawn(&app), ["chat".to_string(), key.clone()]);
    acts::reopen(&mut app, &mut tx());
    assert_eq!(drawn(&app), ["chat".to_string(), file.clone()]);
    // Unsaved edits hold it, so there is nothing to bring back.
    app.part_mut::<Kept>().holds = true;
    close(&mut app, &file);
    acts::reopen(&mut app, &mut tx());
    assert_eq!(drawn(&app), ["chat".to_string(), file.clone()]);
    app.part_mut::<Kept>().holds = false;
    close(&mut app, &file);
    crate::tasks::repick(&mut app.part_mut::<Rows>().picks, "bot", &id, "task-a");
    acts::reopen(&mut app, &mut tx());
    assert_eq!(drawn(&app), ["chat".to_string(), key]);
}

#[test]
fn settling_a_task_closes_its_tab_and_files_and_leaves_its_diff() {
    let mut app = bot();
    app.act(
        Action::OpenTask {
            id: "task-b".into(),
            alone: false,
        },
        &mut tx(),
    );
    press(&mut app, "chat");
    acts::add_view(&mut app, PickKind::Changes, &mut tx());
    let files = acts::add_view(&mut app, PickKind::Files, &mut tx()).unwrap();
    crate::tasks::repick(
        &mut app.part_mut::<Rows>().picks,
        "bot",
        files.trim_start_matches("pick:"),
        "task-b",
    );
    Tabs.event(
        "session_changed",
        &json!({ "sessionId": "task-b", "archived": true }),
        &mut app,
        &mut tx(),
    );
    assert_eq!(drawn(&app).len(), 2);
    assert_eq!(items(&app, &shown(&app))[1].label, "Port the settings page");
    Tabs.event(
        "session_deleted",
        &json!({ "sessionId": "task-b" }),
        &mut app,
        &mut tx(),
    );
    assert_eq!(drawn(&app), ["chat"]);
    // The pick it was on has closed, so the row is back on Chat.
    assert_eq!(own_view(&app, &shown(&app)), Some(View::Chat));
}

/// Lands a log in `idle` where each call spawned a subagent of the same name.
fn spawned(app: &mut App, runs: &[&str]) {
    let event = |seq: usize, by: Option<&str>, payload: Value| {
        json!({
            "id": format!("run-{seq}"), "sessionId": "idle", "harness": "claude_code", "seq": 1000 + seq,
            "ts": "2026-01-01T09:20:00Z", "turnId": null,
            "subagent": by.map(|id| json!({ "id": id, "label": "Explore" })), "payload": payload,
        })
    };
    app.store.land_transcript("idle", Ok(read("idle")));
    for (i, id) in runs.iter().enumerate() {
        let started = json!({
            "type": "subagent_started", "agentId": format!("task-{id}"), "label": "Explore",
            "description": id, "prompt": null,
        });
        app.store.event("agent_event", &event(i * 2, Some(id), started));
        let answered = json!({
            "type": "tool_call_completed", "callId": id,
            "result": { "text": "Launched", "isError": false, "structured": null, "exitCode": null, "durationMs": null },
        });
        app.store.event("agent_event", &event(i * 2 + 1, None, answered));
    }
}

#[test]
fn a_background_subagent_works_for_as_long_as_its_task_lives() {
    let mut app = on("idle");
    spawned(&mut app, &["t1"]);
    // Its call has answered, which is only the launch.
    let tasks = json!([{ "taskId": "task-t1", "taskType": "local_agent", "description": "t1" }]);
    let live = |app: &mut App, tasks: Value| {
        let tasks = serde_json::from_value(tasks).expect("tasks");
        app.store.tasks.insert("idle".into(), tasks);
    };
    live(&mut app, tasks);
    assert!(crate::row::run_working(&app, "idle", "t1"));
    live(&mut app, json!([]));
    assert!(!crate::row::run_working(&app, "idle", "t1"), "its child is gone");
}

/// What the `runs` part does with `Action::OpenRun`.
fn open_run(app: &mut App, run: &str) {
    let read = app.transcript("idle").unwrap();
    app.runs.open("idle", read.run(run).unwrap());
    app.act(Action::Show(View::Run), &mut tx());
}

#[test]
fn a_reopened_subagent_is_the_one_shown_among_them() {
    let mut app = on("idle");
    spawned(&mut app, &["t1", "t2"]);
    for run in ["t1", "t2"] {
        open_run(&mut app, run);
    }
    press(&mut app, "subagent:t1");
    close(&mut app, "subagent:t2");
    acts::reopen(&mut app, &mut tx());
    assert_eq!(lit(&app).as_deref(), Some("subagent:t2"));
}

/// `right-panel` reads it: a bot's whole row shares one panel.
#[test]
fn a_task_lit_in_a_bots_row_says_whose_row_it_is() {
    let mut app = bot();
    app.act(
        Action::OpenTask {
            id: "task-a".into(),
            alone: false,
        },
        &mut tx(),
    );
    acts::tick(&mut app, &mut tx());
    assert_eq!(app.nav.row.as_deref(), Some("bot-chat"));
    app.act(Action::Go(Page::Issues), &mut tx());
    acts::tick(&mut app, &mut tx());
    assert_eq!(app.nav.row.as_deref(), Some("bot-chat"), "a page only covers it");
    app.act(Action::Go(Page::Task), &mut tx());
    press(&mut app, "chat");
    acts::tick(&mut app, &mut tx());
    assert_eq!(app.nav.row, None);
}

#[test]
fn a_tab_held_back_is_not_a_tab_closed() {
    let mut app = mixed();
    app.part_mut::<Kept>().holds = true;
    close(&mut app, "file:/a/ViewTabs.tsx");
    app.part_mut::<Kept>().holds = false;
    let before = drawn(&app);
    assert!(before.contains(&"file:/a/ViewTabs.tsx".to_string()));
    acts::reopen(&mut app, &mut tx());
    assert_eq!(drawn(&app), before);
}

#[test]
fn a_subagent_opens_as_a_tab_in_its_own_sessions_row() {
    let mut app = on("idle");
    spawned(&mut app, &["t1"]);
    open_run(&mut app, "t1");
    assert_eq!(lit(&app).as_deref(), Some("subagent:t1"));
    close(&mut app, "subagent:t1");
    assert_eq!(lit(&app).as_deref(), Some("chat"));
    acts::reopen(&mut app, &mut tx());
    assert_eq!(drawn(&app), ["chat", "subagent:t1"]);
    assert_eq!(lit(&app).as_deref(), Some("chat"));
}

#[test]
fn coming_back_to_a_session_finds_the_subagent_it_was_on() {
    let mut app = on("idle");
    spawned(&mut app, &["t1"]);
    open_run(&mut app, "t1");
    app.act(Action::Open("working".into()), &mut tx());
    assert_eq!(app.nav.view, View::Chat);
    app.act(Action::Go(Page::NewTask), &mut tx());
    app.act(Action::Open("idle".into()), &mut tx());
    assert_eq!(lit(&app).as_deref(), Some("subagent:t1"));
    Tabs.event("session_deleted", &json!({ "sessionId": "idle" }), &mut app, &mut tx());
    assert!(app.runs.tabs("idle").is_empty());
}

/// Switching agent gives a bot's chat a new session (`botBrowser`).
#[test]
fn a_bots_pages_stay_with_it_through_an_agent_switch() {
    let mut app = bot();
    let mut chats = holder::bot_sessions();
    let mut newer = chats[0].clone();
    newer["sessionId"] = json!("bot-chat-2");
    newer["created"] = json!("2026-01-01T11:59:00Z");
    chats.as_array_mut().unwrap().push(newer);
    app.store.land_sessions(chats);
    app.act(Action::Open("bot-chat-2".into()), &mut tx());
    acts::new_page(&mut app, &mut tx());
    assert_eq!(app.part::<Kept>().unwrap().rows["bot-chat"].len(), 1);
    assert_eq!(lit(&app).as_deref(), Some("blank:7"));
    // Closed from the row on screen, so that is where it comes back.
    close(&mut app, "blank:7");
    acts::reopen(&mut app, &mut tx());
    assert_eq!(drawn(&app), ["chat", "blank:9"]);
}

#[test]
fn a_terminal_opens_on_every_machine_reached_from_here() {
    let app = on("idle");
    assert_eq!(crate::row::machines(&app), ["local"]);
    holder::machines(&app);
    let mut servers = app.cloud.servers();
    servers[1].cloud = true;
    app.cloud.set_servers(servers);
    assert_eq!(crate::row::machines(&app), ["local", "mini"]);
}

#[test]
fn a_closed_pick_lets_go_of_its_files() {
    let mut app = bot();
    app.act(
        Action::OpenTask {
            id: "task-b".into(),
            alone: false,
        },
        &mut tx(),
    );
    press(&mut app, "chat");
    let mut pick = || {
        let key = acts::add_view(&mut app, PickKind::Files, &mut tx()).unwrap();
        key.trim_start_matches("pick:").to_string()
    };
    let (kept, shut) = (pick(), pick());
    let key = |id: &str, session: &str| format!("pick:{id}:{session}");
    for (id, session) in [(&kept, "bot-chat"), (&kept, "task-b"), (&shut, "bot-chat")] {
        app.store.files.open(&key(id, session), "/a", None);
    }
    crate::tasks::repick(&mut app.part_mut::<Rows>().picks, "bot", &shut, "task-a");
    close(&mut app, &format!("pick:{shut}"));
    let open = |app: &App, id: &str, session: &str| app.store.files.of(&key(id, session)).open.len();
    assert_eq!((open(&app, &shut, "bot-chat"), open(&app, &kept, "task-b")), (0, 1));
    Tabs.event(
        "session_changed",
        &json!({ "sessionId": "task-b", "archived": true }),
        &mut app,
        &mut tx(),
    );
    assert_eq!((open(&app, &kept, "task-b"), open(&app, &kept, "bot-chat")), (0, 1));
}

#[test]
fn a_tab_that_closed_itself_comes_back_too() {
    let mut app = mixed();
    let shell = ui_base::TermAct::Close("idle".into(), "terminal".into());
    app.act(Action::Terminal(shell), &mut tx());
    assert!(!drawn(&app).contains(&"terminal".into()));
    acts::reopen(&mut app, &mut tx());
    assert!(drawn(&app).contains(&"terminal".into()));
}

#[test]
fn the_picker_heads_only_its_own_picks_list() {
    let mut app = bot();
    let key = acts::add_view(&mut app, PickKind::Files, &mut tx()).unwrap();
    assert!(crate::pick::head(&app, &format!("{key}:bot-chat")).is_some());
    assert!(crate::pick::head(&app, "pick:gone:bot-chat").is_none());
    assert!(crate::pick::head(&app, "bot-chat").is_none());
}

#[test]
fn the_row_is_settled_once_for_each_thing_that_moves_it() {
    let mut app = mixed();
    assert!(acts::tick(&mut app, &mut tx()));
    assert!(!acts::tick(&mut app, &mut tx()));
    press(&mut app, "changes");
    assert!(acts::tick(&mut app, &mut tx()));
    assert!(!acts::tick(&mut app, &mut tx()));
}

#[test]
fn the_new_tab_page_becomes_a_view_in_its_own_slot() {
    let mut app = on("idle");
    acts::new_page(&mut app, &mut tx());
    terminal(&mut app, "idle");
    assert_eq!(drawn(&app), ["chat", "blank:7", "terminal"]);
    app.act(Action::Turn(Turn::Diff), &mut tx());
    assert_eq!(drawn(&app), ["chat", "changes", "terminal"]);
    assert_eq!(lit(&app).as_deref(), Some("changes"));
    // One the row already holds is lit instead of doubled.
    acts::new_page(&mut app, &mut tx());
    app.act(Action::Turn(Turn::Diff), &mut tx());
    assert_eq!(drawn(&app), ["chat", "changes", "terminal"]);
    acts::new_page(&mut app, &mut tx());
    let own = TerminalPlace::Own { server: "local".into() };
    app.act(Action::Turn(Turn::Terminal(own)), &mut tx());
    assert_eq!(drawn(&app), ["chat", "changes", "terminal", "terminal#2"]);
}

#[test]
fn a_bot_with_no_task_offers_no_diff() {
    let mut app = bot();
    assert_eq!(turns(&app).unwrap()[0], Turn::Diff);
    app.store.land_sessions(json!([holder::bot_sessions()[0]]));
    assert_eq!(turns(&app).unwrap()[0], Turn::Files);
    assert_eq!(acts::add_view(&mut app, PickKind::Changes, &mut tx()), None);
}

#[test]
fn a_new_bot_that_greets_has_no_new_task_row() {
    let mut app = bot();
    app.act(Action::Go(Page::NewTask), &mut tx());
    app.nav.new_bot = Some("bot".into());
    assert!(crate::strip::titlebar(&app).is_some());
    app.store.bots.iter_mut().for_each(|b| b.welcome = Some("Hi!".into()));
    assert!(crate::strip::titlebar(&app).is_none());
    assert!(!chord(&mut app, 't', false));
    assert_eq!(app.view_of("new-task"), View::Chat);
}

/// Files keys a pick by its session, to find the folder.
#[test]
fn a_bots_open_files_outlive_an_agent_switch() {
    let mut app = bot();
    let pick = acts::add_view(&mut app, PickKind::Files, &mut tx()).unwrap();
    acts::tick(&mut app, &mut tx());
    for path in ["/a", "/b"] {
        app.store.files.open(&format!("{pick}:bot-chat"), path, None);
    }
    let id = pick.trim_start_matches("pick:").to_string();
    close(&mut app, &format!("pickfile:{id}:/b"));
    let mut chats = holder::bot_sessions();
    let mut newer = chats[0].clone();
    newer["sessionId"] = json!("bot-chat-2");
    newer["created"] = json!("2026-01-01T11:59:00Z");
    chats.as_array_mut().unwrap().push(newer);
    app.store.land_sessions(chats);
    app.act(Action::Open("bot-chat-2".into()), &mut tx());
    acts::tick(&mut app, &mut tx());
    acts::reopen(&mut app, &mut tx());
    assert_eq!(app.store.files.of(&format!("{pick}:bot-chat-2")).open.len(), 1);
    assert!(app.store.files.of(&format!("{pick}:bot-chat")).open.is_empty());
}

#[test]
fn a_parent_off_the_list_is_asked_for_again_as_the_list_moves() {
    let mut app = on("review");
    app.store.land_sessions(holder::hidden_sessions());
    acts::settle(&mut app, &mut tx());
    let seen = |app: &App| rows(app).seen.contains_key("idle");
    assert!(seen(&app));
    let mut list = holder::hidden_sessions();
    list.as_array_mut().unwrap().retain(|s| s["sessionId"] != "idle");
    app.store.land_sessions(list);
    let gone = json!({ "sessionId": "idle", "archived": true, "worktreeRemoved": true });
    Tabs.event("session_changed", &gone, &mut app, &mut tx());
    let asked = rows(&app).asked.clone();
    acts::tick(&mut app, &mut tx());
    assert_ne!(rows(&app).asked, asked);
}

#[test]
fn a_browser_left_with_nothing_lit_moves_to_the_tab_beside_it() {
    let mut app = on("idle");
    app.part_mut::<Kept>().add("idle", "page:1", "One");
    drawn(&app);
    acts::add_view(&mut app, PickKind::Changes, &mut tx());
    press(&mut app, "page:1");
    assert_eq!(drawn(&app), ["chat", "page:1", "changes"]);
    assert_eq!(lit(&app).as_deref(), Some("page:1"));
    // Shut by the agent, not through the row.
    let kept = app.part_mut::<Kept>();
    kept.rows.get_mut("idle").unwrap().clear();
    kept.lit.clear();
    acts::settle(&mut app, &mut tx());
    assert_eq!(lit(&app).as_deref(), Some("chat"));
}

#[test]
fn the_new_task_row_closes_its_own_tabs_back_to_the_page() {
    let mut app = on("idle");
    app.nav.page = Page::NewTask;
    assert!(!chord(&mut app, 'w', false));
    assert!(chord(&mut app, 't', false));
    let lit = |app: &App| new_task::items(app).into_iter().find(|i| i.active).map(|i| i.key);
    assert_eq!(lit(&app).as_deref(), Some("blank:7"));
    assert!(chord(&mut app, 'w', false));
    assert_eq!(new_task::items(&app).len(), 1);
}

#[test]
fn the_last_page_closed_leaves_the_browser_though_an_empty_tab_is_left() {
    let mut app = on("idle");
    app.nav.page = Page::NewTask;
    assert!(chord(&mut app, 't', false));
    let kept = app.part_mut::<Kept>();
    kept.add(ui_base::NEW_TASK_ROW, "page:1", "A page");
    assert!(!new_task::tick(&mut app));
    let kept = app.part_mut::<Kept>();
    kept.rows
        .get_mut(ui_base::NEW_TASK_ROW)
        .unwrap()
        .retain(|o| o.key != "page:1");
    kept.lit.clear();
    assert!(new_task::tick(&mut app));
    assert_eq!(app.new_task_view(), View::Chat);
}

fn told(app: &mut App, name: &str, payload: Value) {
    Tabs.event(name, &payload, app, &mut tx());
}

#[test]
fn a_page_that_asks_is_back_on_screen_until_the_reader_answers() {
    let about = json!({ "sessionId": "idle", "tab": 1 });
    for leave in [false, true] {
        let mut app = mixed();
        app.part_mut::<Kept>().asks = true;
        press(&mut app, "page:1");
        close(&mut app, "page:1");
        let near = lit(&app);
        assert_ne!(near.as_deref(), Some("page:1"));
        told(&mut app, "browser_asks", about.clone());
        assert_eq!(lit(&app).as_deref(), Some("page:1"));
        if leave {
            app.part_mut::<Kept>().asks = false;
            let own = app.part_mut::<Kept>().rows.get_mut("idle").unwrap();
            own.retain(|o| o.key != "page:1");
            told(&mut app, "browser_tabs", json!({ "sessionId": "idle", "tabs": [] }));
            assert_eq!(lit(&app), near);
        } else {
            told(&mut app, "browser_kept", about.clone());
            told(&mut app, "browser_tabs", json!({ "sessionId": "idle", "tabs": [] }));
            assert_eq!(lit(&app).as_deref(), Some("page:1"));
        }
        acts::reopen(&mut app, &mut tx());
        let back = drawn(&app).contains(&"blank:9".to_string());
        assert_eq!(back, leave, "only a page that went comes back");
    }
}

#[test]
fn a_page_an_agent_closes_asks_without_moving_the_reader() {
    let mut app = mixed();
    press(&mut app, "chat");
    told(&mut app, "browser_asks", json!({ "sessionId": "idle", "tab": 1 }));
    assert_eq!(lit(&app).as_deref(), Some("chat"));
    // Closing it too shows the question, and leaves nothing to reopen.
    for _ in 0..2 {
        close(&mut app, "page:1");
        assert_eq!(lit(&app).as_deref(), Some("page:1"));
    }
    told(&mut app, "browser_kept", json!({ "sessionId": "idle", "tab": 1 }));
    acts::reopen(&mut app, &mut tx());
    assert!(!drawn(&app).contains(&"blank:9".to_string()));
}

#[test]
fn a_new_tasks_page_that_asks_is_shown_and_not_closed_again() {
    let mut app = on("idle");
    app.nav.page = Page::NewTask;
    holder::fill(&mut app, "new-task");
    app.set_view("new-task", View::Browser);
    let browser = app.part_mut::<ui_base::NewTaskBrowser>().id().to_string();
    told(&mut app, "browser_asks", json!({ "sessionId": browser, "tab": 1 }));
    assert!(new_task::close_lit(&mut app, &mut tx()));
    let lit = new_task::items(&app).into_iter().find(|i| i.active).map(|i| i.key);
    assert_eq!(lit.as_deref(), Some("page:1"));
    told(&mut app, "browser_kept", json!({ "sessionId": browser, "tab": 1 }));
    new_task::close_lit(&mut app, &mut tx());
    assert!(!new_task::items(&app).iter().any(|i| i.key == "page:1"));
}

#[test]
fn a_page_kept_after_the_reader_moved_on_is_not_reopened() {
    let about = json!({ "sessionId": "idle", "tab": 1 });
    let mut app = mixed();
    app.part_mut::<Kept>().asks = true;
    close(&mut app, "page:1");
    app.nav.session = Some("working".into());
    told(&mut app, "browser_asks", about.clone());
    told(&mut app, "browser_kept", about);
    app.nav.session = Some("idle".into());
    acts::reopen(&mut app, &mut tx());
    assert!(!drawn(&app).contains(&"blank:9".to_string()));
}

#[test]
fn a_splits_page_stays_in_it_until_it_goes() {
    let about = json!({ "sessionId": "idle", "tab": 1 });
    let together = |app: &App| !ui_splits::of(app).unwrap().panes.groups("idle").is_empty();
    for leave in [false, true] {
        let mut app = mixed();
        press(&mut app, "page:1");
        let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
        panes.add("idle", "page:1", "changes", ui_splits::panes::Side::Right);
        acts::tick(&mut app, &mut tx());
        app.part_mut::<Kept>().asks = true;
        for _ in 0..2 {
            assert!(acts::close_member(&mut app, "page:1", &mut tx()));
            told(&mut app, "browser_asks", about.clone());
            assert!(together(&app));
            assert_eq!(lit(&app).as_deref(), Some("page:1"));
        }
        if leave {
            let own = app.part_mut::<Kept>().rows.get_mut("idle").unwrap();
            own.retain(|o| o.key != "page:1");
            told(&mut app, "browser_tabs", json!({ "sessionId": "idle", "tabs": [] }));
            assert_eq!(lit(&app).as_deref(), Some("changes"));
        } else {
            told(&mut app, "browser_kept", about.clone());
        }
        assert_eq!(together(&app), !leave);
        acts::reopen(&mut app, &mut tx());
        assert_eq!(drawn(&app).contains(&"blank:9".to_string()), leave);
    }
    // One that asks nothing goes at once.
    let mut app = mixed();
    press(&mut app, "page:1");
    let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
    panes.add("idle", "page:1", "changes", ui_splits::panes::Side::Right);
    acts::tick(&mut app, &mut tx());
    acts::close_member(&mut app, "page:1", &mut tx());
    assert!(!together(&app));
    assert_eq!(lit(&app).as_deref(), Some("changes"));
}

#[test]
fn a_new_task_terminal_puts_the_page_away_until_it_is_left_or_closed() {
    let mut app = on("idle");
    app.nav.page = Page::NewTask;
    let lit = |app: &App| new_task::items(app).into_iter().find(|i| i.active).map(|i| i.key);
    let open = |app: &mut App| {
        let home = TerminalPlace::Machine { server: "vps".into() };
        terminals::open(app, "new-task", &home, &mut tx())
    };
    assert_eq!(open(&mut app), "terminal:home:vps");
    assert_eq!(lit(&app).as_deref(), Some("terminal:home:vps"));
    // Its part draws while one is lit, so the browser has to put it out.
    new_task::new_page(&mut app, &mut tx());
    assert_eq!(lit(&app).as_deref(), Some("blank:7"));
    assert_eq!(app.store.terminals.lit("new-task"), None);
    open(&mut app);
    assert!(chord(&mut app, 'w', false));
    assert_eq!(lit(&app).as_deref(), Some("new-task"));
}

#[test]
fn a_terminal_comes_back_unlit_under_its_own_number() {
    let mut app = on("idle");
    let own = TerminalPlace::Own { server: "local".into() };
    for _ in 0..2 {
        acts::new_terminal(&mut app, &own, &mut tx());
    }
    assert_eq!(drawn(&app), ["chat", "terminal", "terminal#2"]);
    close(&mut app, "terminal#2");
    assert_eq!(lit(&app).as_deref(), Some("terminal"));
    acts::reopen(&mut app, &mut tx());
    assert_eq!(drawn(&app), ["chat", "terminal", "terminal#2"]);
    assert_eq!(lit(&app).as_deref(), Some("terminal"));
}

#[test]
fn a_terminal_names_the_machine_and_task_it_is_not_the_rows_own_for() {
    let mut app = bot();
    app.act(
        Action::OpenTask {
            id: "task-a".into(),
            alone: false,
        },
        &mut tx(),
    );
    let of = |app: &App, key: &str| {
        let item = items(app, &row(app).unwrap())
            .into_iter()
            .find(|i| i.key == key)
            .unwrap();
        (item.label, item.machine)
    };
    let title = app.store.session("task-a").unwrap().title.clone();
    let task = TerminalPlace::Task {
        server: "local".into(),
        session: "task-a".into(),
        title: title.clone(),
        working: false,
    };
    let key = acts::new_terminal(&mut app, &task, &mut tx()).unwrap();
    assert_eq!(key, "terminal:task:task-a");
    assert_eq!(of(&app, &key), (format!("Terminal · {title}"), None));
    let far = TerminalPlace::Machine { server: "vps".into() };
    let key = acts::new_terminal(&mut app, &far, &mut tx()).unwrap();
    assert_eq!(of(&app, &key), ("Terminal".into(), Some("vps".into())));
}

#[test]
fn the_sheet_squares_its_corner_under_a_lit_first_tab() {
    let mut app = mixed();
    assert_eq!(strip::sheet_corner(&app), Some(0.0));
    press(&mut app, "changes");
    assert_eq!(strip::sheet_corner(&app), None);
    press(&mut app, "chat");
    app.prefs.set("ade.sidebarCollapsed", true);
    assert_eq!(strip::sheet_corner(&app), None);
}

#[test]
fn only_a_page_has_a_right_click_menu() {
    let mut app = mixed();
    acts::open_tab_menu(&mut app, "terminal", (1.0, 2.0));
    assert!(app.menu.is_none());
    acts::open_tab_menu(&mut app, "page:1", (1.0, 2.0));
    assert_eq!(app.menu.as_ref().map(|m| m.at.clone()), Some(At::Point(1.0, 2.0)));
}

/// `scratch.ts`'s rule for a task with no project.
#[test]
fn a_scratch_folder_reads_as_no_project() {
    assert_eq!(project_title("/home/ada/dray/"), "dray");
    assert_eq!(
        project_title("/home/ada/.dray/scratch/2026-01-01-fix-it-0a1b2c"),
        "No project"
    );
    assert_eq!(
        project_title("/home/ada/scratch/2026-01-01-fix-it-0a1b2z"),
        "2026-01-01-fix-it-0a1b2z"
    );
    assert_eq!(project_title("C:\\code\\dray"), "dray");
}

/// `mixed`, its Diff split out beside the chat.
fn grouped() -> App {
    let mut app = mixed();
    let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
    panes.add("idle", "chat", "changes", ui_splits::panes::Side::Right);
    acts::tick(&mut app, &mut tx());
    app
}

#[test]
fn a_split_group_is_one_tab_that_only_a_member_closes() {
    let whole = drawn(&mixed());
    let mut app = grouped();
    let left: Vec<String> = whole.iter().filter(|k| *k != "changes").cloned().collect();
    assert_eq!(drawn(&app), left);
    let held = items(&app, &shown(&app)).swap_remove(0);
    let members: Vec<_> = held.group.unwrap().into_iter().map(|m| m.key).collect();
    assert_eq!(members, ["chat", "changes"]);
    // As a middle click would.
    close(&mut app, "chat");
    assert_eq!(drawn(&app), left);
    // The chat has no cross; Diff's takes it off the row.
    assert!(!acts::close_member(&mut app, "chat", &mut tx()));
    assert!(acts::close_member(&mut app, "changes", &mut tx()));
    assert_eq!(drawn(&app), left);
    assert!(items(&app, &shown(&app)).iter().all(|i| i.group.is_none()));
}

#[test]
fn a_member_reached_some_other_way_leaves_its_group() {
    let mut app = grouped();
    app.nav.view = View::Changes;
    acts::tick(&mut app, &mut tx());
    assert!(drawn(&app).contains(&"changes".to_string()));
    assert_eq!(lit(&app).as_deref(), Some("changes"));
}

#[test]
fn a_hint_does_not_outlive_the_tab_it_was_for() {
    let mut app = grouped();
    let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
    let (row, key) = ("idle".into(), "page:gone".into());
    let side = ui_splits::panes::Side::Right;
    panes.hint = Some(ui_splits::panes::Hint {
        row,
        key,
        label: None,
        side,
    });
    assert!(!acts::held_over(&mut app, "page:gone", None));
    assert_eq!(ui_splits::of(&app).unwrap().panes.hint, None);
}

#[test]
fn a_splits_unsaved_file_stays_in_it_until_the_close_goes_ahead() {
    const FILE: &str = "file:/a/ViewTabs.tsx";
    let split = |lead: &str, other: &str| {
        let mut app = mixed();
        press(&mut app, lead);
        let panes = &mut app.part_mut::<ui_splits::Splits>().panes;
        panes.add("idle", lead, other, ui_splits::panes::Side::Right);
        acts::tick(&mut app, &mut tx());
        app
    };
    let together = |app: &App| !ui_splits::of(app).unwrap().panes.groups("idle").is_empty();
    let mut app = split("chat", FILE);
    app.part_mut::<Kept>().holds = true;
    assert!(acts::close_member(&mut app, FILE, &mut tx()));
    assert!(together(&app));
    app.part_mut::<Kept>().holds = false;
    assert!(acts::close_member(&mut app, FILE, &mut tx()));
    assert!(!together(&app));
    // The lead hands the main view on, and no sooner.
    let mut app = split(FILE, "changes");
    app.part_mut::<Kept>().holds = true;
    acts::close_member(&mut app, FILE, &mut tx());
    assert_eq!(lit(&app).as_deref(), Some(FILE));
    app.part_mut::<Kept>().holds = false;
    acts::close_member(&mut app, FILE, &mut tx());
    assert_eq!(lit(&app).as_deref(), Some("changes"));
    // Kept after all, then closed for good once its split is gone.
    let mut app = split(FILE, "changes");
    app.part_mut::<Kept>().holds = true;
    acts::close_member(&mut app, FILE, &mut tx());
    app.part_mut::<ui_splits::Splits>().panes.remove("idle", "changes");
    press(&mut app, "chat");
    app.part_mut::<Kept>().holds = false;
    acts::gone(&mut app, "idle", FILE, &mut tx());
    assert_eq!(lit(&app).as_deref(), Some("chat"));
}
