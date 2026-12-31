//! The panel's state against answers it is given: what React keeps in its hooks.

use rune::{TextEdit, Tx};
use ui_base::dray_core::store::SubagentList;
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, Page, PanelTab, Value, fixture, json};

use crate::runs::{self, Runs};
use crate::state::{self, State};

const CHAT: &str = "bot-chat";

fn routine(id: &str, paused: bool) -> Value {
    json!({
        "id": id, "botId": "bot", "name": id, "prompt": "Do it", "schedule": { "everyMinutes": 60, "days": [] },
        "paused": paused, "created": "2025-12-13T10:00:00Z", "nextRun": null, "lastResult": null,
    })
}

fn library(names: &[&str]) -> Value {
    let item =
        |n: &&str| json!({ "id": n, "kind": "file", "target": format!("/x/{n}.png"), "added": "2025-12-01T00:00:00Z" });
    json!({ "docs": [], "items": names.iter().map(item).collect::<Vec<_>>(), "pinned": [] })
}

fn page(runs: &[(&str, Option<&str>)], next: bool) -> Value {
    let run = |(id, ended): &(&str, Option<&str>)| {
        json!({
            "id": id, "sessionId": CHAT, "taskId": format!("task-{id}"), "label": null, "description": id,
            "startedAt": "2025-12-30T10:00:00Z", "endedAt": ended,
        })
    };
    let next = next.then(|| json!({ "session": 0, "before": 9, "ends": [] }));
    json!({ "runs": runs.iter().map(run).collect::<Vec<_>>(), "next": next })
}

fn app(answers: &[(&str, Value)]) -> App {
    let mut app = App::with_parts(&[&crate::BotPanel]);
    fixture::world(&mut app);
    app.answers(answers);
    app
}

fn open(app: &mut App, id: &str) {
    app.act(Action::Open(id.into()), &mut Tx::default());
    state::look(app);
}

fn ids(app: &App) -> Vec<String> {
    state::state(app).ranked().iter().map(|r| r.id.clone()).collect()
}

/// Files `payload` in the chat, from inside the run `by` where one is named.
fn file(app: &mut App, seq: u64, by: Option<&str>, payload: Value) {
    let mut event = event_json(CHAT, &format!("e{seq}"), seq, payload);
    event["subagent"] = by.map_or(Value::Null, |id| json!({ "id": id, "label": null }));
    app.store.event("agent_event", &event);
}

fn spawn(app: &mut App, seq: u64, id: &str, tool: &str) {
    let call = json!({
        "type": "tool_call_started", "callId": id, "name": tool, "toolType": "other", "rawInput": null, "title": null,
        "input": { "command": "sleep 9", "prompt": "Go" },
    });
    file(app, seq, None, call);
    let started = json!({
        "type": "subagent_started", "agentId": format!("task-{id}"), "label": "x", "description": id, "prompt": null,
    });
    file(app, seq + 1, Some(id), started);
}

fn hold(app: &mut App, tasks: &[&str]) {
    let task = |t: &&str| json!({ "taskId": t, "taskType": "local_agent", "description": "" });
    let tasks: Vec<_> = tasks.iter().map(task).collect();
    file(
        app,
        900,
        None,
        json!({ "type": "background_tasks_changed", "tasks": tasks }),
    );
}

#[test]
fn a_paused_routine_keeps_its_place_until_the_section_is_drawn_again() {
    let mut app = app(&[
        (
            "list_routines",
            json!([routine("a", true), routine("b", false), routine("c", false)]),
        ),
        ("list_library", library(&[])),
    ]);
    open(&mut app, CHAT);
    assert_eq!(ids(&app), ["b", "c", "a"]);
    let later = json!([
        routine("a", false),
        routine("b", true),
        routine("c", false),
        routine("d", false)
    ]);
    app.answers(&[("set_routine_paused", Value::Null), ("list_routines", later)]);
    state::pause(&mut app, "b", true);
    assert_eq!(ids(&app), ["b", "c", "a", "d"]);
    state::open_routine(&mut app, Some("a"));
    state::open_routine(&mut app, None);
    assert_eq!(ids(&app), ["a", "c", "d", "b"]);
}

#[test]
fn a_draft_follows_the_server_until_it_is_typed_in() {
    let mut app = app(&[
        ("list_routines", json!([routine("a", false)])),
        ("list_library", library(&[])),
    ]);
    open(&mut app, CHAT);
    state::open_routine(&mut app, Some("a"));
    let renamed = |name: &str| {
        let mut r = routine("a", false);
        r["name"] = name.into();
        r["prompt"] = "Do more".into();
        [("list_routines", json!([r])), ("list_library", library(&[]))]
    };
    app.answers(&renamed("one"));
    state::read_all(&mut app);
    let texts = |app: &App| {
        let d = state::state(app).details.as_ref().expect("open");
        (d.name.edit.text.to_string(), d.prompt.edit.text.to_string())
    };
    assert_eq!(texts(&app), ("one".into(), "Do more".into()));
    let details = app.part_mut::<State>().details.as_mut().expect("open");
    details.name.edit = TextEdit::new("mine");
    state::look(&mut app);
    app.answers(&renamed("two"));
    state::read_all(&mut app);
    assert_eq!(texts(&app).0, "mine");
    state::discard(app.part_mut::<State>());
    assert_eq!(texts(&app).0, "two");
}

#[test]
fn a_row_in_the_chat_opens_its_routine_while_there_is_one() {
    let list = |r: Value| [("list_routines", r), ("list_library", library(&[]))];
    let mut app = app(&list(json!([routine("a", false), routine("b", false)])));
    open(&mut app, CHAT);
    state::look(&mut app);
    assert_eq!(app.routines, ["a", "b"]);
    app.act(Action::Panel(None), &mut Tx::default());
    app.act(Action::OpenRoutine("b".into()), &mut Tx::default());
    let opened = |app: &App| state::state(app).open_routine().map(|r| r.id.clone());
    assert_eq!(opened(&app).as_deref(), Some("b"));
    assert_eq!(app.nav.panel, Some(PanelTab::More));

    app.part_mut::<State>().details.as_mut().expect("open").name.edit = TextEdit::new("mine");
    app.act(Action::OpenRoutine("b".into()), &mut Tx::default());
    let details = state::state(&app).details.as_ref().expect("open");
    assert_eq!(details.name.edit.text.to_string(), "mine");

    app.answers(&list(json!([routine("a", false)])));
    state::read_all(&mut app);
    state::look(&mut app);
    assert_eq!(app.routines, ["a"]);
    open(&mut app, "plain");
    assert!(app.routines.is_empty());
}

/// Both fields stay open to typing while a save is on its way.
#[test]
fn what_is_typed_while_a_save_is_on_its_way_stays() {
    let listed = |r: Value| [("list_routines", json!([r])), ("list_library", library(&[]))];
    let mut app = app(&listed(routine("a", false)));
    open(&mut app, CHAT);
    state::open_routine(&mut app, Some("a"));
    let write = |app: &mut App, name: &str, prompt: &str| {
        let d = app.part_mut::<State>().details.as_mut().expect("open");
        d.name.edit = TextEdit::new(name);
        d.prompt.edit = TextEdit::new(prompt);
        state::look(app);
    };
    let texts = |app: &App| {
        let d = state::state(app).details.as_ref().expect("open");
        (d.name.edit.text.to_string(), d.prompt.edit.text.to_string(), d.saving)
    };
    let mut kept = routine("a", false);
    kept["name"] = "one".into();
    kept["prompt"] = "Do more".into();

    write(&mut app, " one", "Do more");
    app.replies(&[("update_routine", ui_base::snapshot::WAITING)]);
    state::save(&mut app);
    write(&mut app, " one", "Do more, then rest");
    app.answers(&listed(kept.clone()));
    state::read_all(&mut app);
    state::saved(app.part_mut::<State>(), "a", " one", "Do more", true);
    assert_eq!(texts(&app), ("one".into(), "Do more, then rest".into(), false));

    // Refused, it leaves both as they are.
    state::saved(app.part_mut::<State>(), "a", "one", "Do more, then rest", false);
    assert_eq!(texts(&app).1, "Do more, then rest");
    state::discard(app.part_mut::<State>());
    assert_eq!(texts(&app).1, "Do more");
}

#[test]
fn a_failed_change_says_why_and_the_list_is_read_again() {
    let mut app = app(&[
        ("list_routines", json!([routine("a", false)])),
        ("list_library", library(&["x"])),
    ]);
    open(&mut app, CHAT);
    state::pause(&mut app, "a", true);
    let said = state::state(&app).routines_error.clone().expect("an error");
    assert!(said.starts_with("Couldn't pause it: "), "{said}");
    state::pin(&mut app, "item:x", true);
    assert!(
        state::state(&app)
            .library_error
            .as_ref()
            .is_some_and(|e| e.starts_with("Couldn't pin it: "))
    );
    // The next one that lands clears it.
    app.answers(&[("set_routine_paused", Value::Null), ("list_routines", json!([]))]);
    state::pause(&mut app, "a", true);
    assert_eq!(state::state(&app).routines_error, None);
    assert!(ids(&app).is_empty());
}

#[test]
fn leaving_the_bot_empties_the_panel() {
    let mut app = app(&[
        ("list_routines", json!([routine("a", false)])),
        ("list_library", library(&["x"])),
    ]);
    open(&mut app, CHAT);
    app.part_mut::<State>().shelf.query = Some(TextEdit::new("x"));
    open(&mut app, "idle");
    assert!(state::of(&app, "idle").is_none());
    assert!(state::state(&app).routines.is_empty() && state::state(&app).library.items.is_empty());
    open(&mut app, CHAT);
    assert_eq!(state::state(&app).library.items.len(), 1);
    assert!(state::state(&app).shelf.query.is_none());
}

#[test]
fn a_logged_run_is_going_only_while_its_child_holds_the_task() {
    let older = page(
        &[("held", None), ("lost", None), ("over", Some("2025-12-30T11:00:00Z"))],
        true,
    );
    let mut app = app(&[("list_subagents", older)]);
    open(&mut app, CHAT);
    hold(&mut app, &["task-held"]);
    let s = runs::sections(&app, CHAT);
    let ids = |l: &[ui_base::turns::Run]| l.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&s.running), ["held"]);
    assert_eq!(ids(&s.finished), ["lost", "over"]);
    assert!(s.more);
    // One the log never closed is stamped with its start.
    assert_eq!(s.finished[0].last_at.as_deref(), Some("2025-12-30T10:00:00Z"));
}

#[test]
fn a_loaded_run_is_listed_once_and_shells_only_while_they_run() {
    let mut app = app(&[("list_subagents", page(&[("agent", None), ("old", None)], false))]);
    open(&mut app, CHAT);
    app.store.land_transcript(CHAT, Ok(chat(&app)));
    spawn(&mut app, 1, "agent", "Agent");
    spawn(&mut app, 3, "shell", "Bash");
    hold(&mut app, &["task-agent", "task-shell"]);
    let s = runs::sections(&app, CHAT);
    assert_eq!((s.running.len(), s.finished.len(), s.shells.len()), (1, 1, 1));
    assert_eq!((s.running[0].id.as_str(), s.finished[0].id.as_str()), ("agent", "old"));
    hold(&mut app, &[]);
    file(&mut app, 901, Some("shell"), ended("shell"));
    assert!(runs::sections(&app, CHAT).shells.is_empty());
    // The one the reader has open stays.
    app.runs.expanded = Some("shell".into());
    assert_eq!(runs::sections(&app, CHAT).shells.len(), 1);
}

fn ended(id: &str) -> Value {
    json!({ "type": "subagent_completed", "agentId": format!("task-{id}"), "status": "completed", "summary": null, "usage": null })
}

fn chat(app: &App) -> Value {
    let mut chat = serde_json::to_value(app.store.session(CHAT)).expect("an entry");
    chat["events"] = json!([]);
    chat["olderBefore"] = Value::Null;
    chat
}

#[test]
fn a_later_page_drops_what_is_listed_and_a_failed_one_keeps_the_cursor() {
    let mut app = app(&[("list_subagents", page(&[("a", None), ("b", None)], true))]);
    open(&mut app, CHAT);
    app.answers(&[]);
    runs::more(&mut app);
    let older = |app: &App| {
        let list: &SubagentList = app.part::<Runs>().and_then(|r| r.older.as_ref()).expect("a page");
        (
            list.runs.iter().map(|r| r.id.clone()).collect::<Vec<_>>(),
            list.next.is_some(),
        )
    };
    assert_eq!(older(&app), (vec!["a".into(), "b".into()], true));
    assert!(!app.part::<Runs>().expect("held").loading);
    app.answers(&[("list_subagents", page(&[("b", None), ("c", None)], false))]);
    runs::more(&mut app);
    assert_eq!(older(&app), (vec!["a".into(), "b".into(), "c".into()], false));
}

#[test]
fn a_draft_typed_back_as_it_was_is_still_the_readers() {
    let mut app = app(&[
        ("list_routines", json!([routine("a", false)])),
        ("list_library", library(&[])),
    ]);
    open(&mut app, CHAT);
    state::open_routine(&mut app, Some("a"));
    let was = state::state(&app)
        .details
        .as_ref()
        .expect("open")
        .name
        .edit
        .text
        .to_string();
    for text in ["mine", &was] {
        let details = app.part_mut::<State>().details.as_mut().expect("open");
        details.name.edit = TextEdit::new(text);
        state::look(&mut app);
    }
    let mut renamed = routine("a", false);
    renamed["name"] = "new".into();
    app.answers(&[("list_routines", json!([renamed])), ("list_library", library(&[]))]);
    state::read_all(&mut app);
    let details = state::state(&app).details.as_ref().expect("open");
    assert_eq!(details.name.edit.text.to_string(), was);
}

#[test]
fn a_page_in_the_panels_place_drops_what_it_remembered() {
    for (page, kept) in [
        (Page::Issues, false),
        (Page::Pulls, false),
        (Page::NewTask, false),
        (Page::Settings, true),
        (Page::NewBot, true),
    ] {
        let mut app = app(&[
            ("list_routines", json!([routine("a", false)])),
            ("list_library", library(&["x"])),
        ]);
        open(&mut app, CHAT);
        state::open_routine(&mut app, Some("a"));
        app.part_mut::<Runs>().open = true;
        app.nav.page = page;
        state::look(&mut app);
        app.nav.page = Page::Task;
        state::look(&mut app);
        let state = state::state(&app);
        assert_eq!(state.open_routine().is_some(), kept, "{page:?}");
        assert_eq!(state.details.is_some(), kept, "{page:?}");
        assert_eq!(state.routines.len(), 1, "{page:?}");
        let runs = app.part::<Runs>().expect("held");
        assert_eq!(runs.open, kept, "{page:?}");
    }
}

fn notes(added: &str) -> Value {
    json!({ "docs": [], "pinned": [], "items": [{ "id": "a", "kind": "file", "target": "/x/a.md", "added": added }] })
}

/// `LibraryDoc` keeps its text in the docs store.
#[test]
fn a_library_doc_keeps_a_draft_over_a_later_read_and_says_the_file_moved() {
    let answers = |added: &str, text: &str| {
        [
            ("list_routines", json!([])),
            ("list_library", notes(added)),
            ("read_doc", text.into()),
        ]
    };
    let mut app = app(&answers("2025-12-01T00:00:00Z", "one"));
    open(&mut app, CHAT);
    state::open_doc(&mut app, CHAT, Some("item:a"));
    let store = ui_docs::library_key(CHAT);
    let doc = |app: &App| ui_docs::find(app, &store, "/x/a.md").cloned().expect("read");
    assert_eq!(doc(&app).ready().unwrap().draft(), "one");
    *ui_docs::edit(&mut app, &store, "/x/a.md").unwrap() = TextEdit::new("mine");
    // The bot writes it, and the Library sees it move.
    app.answers(&answers("2025-12-02T00:00:00Z", "two"));
    state::read_library(&mut app);
    assert_eq!(doc(&app).ready().unwrap().draft(), "mine");
    assert!(doc(&app).stale());
    assert!(ui_docs::docs(&app, CHAT).is_empty(), "no chip in the Docs tab");
}

#[test]
fn markdown_opened_with_the_chord_goes_to_files() {
    let mut app = app(&[
        ("list_routines", json!([])),
        ("list_library", notes("2025-12-01T00:00:00Z")),
    ]);
    open(&mut app, CHAT);
    app.nav.page = Page::Task;
    let mut rt = ui_base::rune::Runtime::new(
        app,
        |app: &App, _: &mut ui_base::rune::Cx<App>| {
            ui_base::rune::col().children(crate::library_view::section(app, CHAT))
        },
        (400.0, 400.0),
        ui_base::rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let cmd = ui_base::rune::Mods {
        cmd: true,
        ..Default::default()
    };
    rt.physical_input(ui_base::rune::PhysicalInput::Modifiers(cmd));
    rt.click("library/item:a");
    assert_eq!(rt.state.nav.view, ui_base::View::Files);
    assert!(state::state(&rt.state).open_doc(CHAT).is_none());
}
