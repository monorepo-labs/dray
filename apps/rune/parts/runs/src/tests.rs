#[path = "../fixtures/logs.rs"]
mod logs;

use std::sync::{Arc, Mutex};

use logs::Log;
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::{Page, Value, fixture, json};

use super::*;

fn app() -> App {
    let mut app = App::with_parts(&[&Runs]);
    fixture::world(&mut app);
    app.nav.page = Page::Task;
    app.nav.session = Some("working".into());
    app
}

fn press(app: &mut App, session: &str, run: &str) {
    let action = Action::OpenRun {
        session: session.into(),
        run: run.into(),
    };
    app.act(action, &mut Tx::default());
}

/// What a run's tab says, each row by who speaks.
fn talk(app: &App, run: &str) -> Vec<String> {
    let t = app.transcript("working").unwrap();
    let report = t.result(run).map(|r| r.text.as_str());
    let talk = Conversation::of(t.run(run).unwrap(), report, None);
    let words = talk.events.iter().map(|e| match &e.payload {
        P::UserMessage { text, .. } => format!("asked: {text}"),
        P::AssistantText { text, .. } => format!("said: {text}"),
        P::ToolCallStarted { name, .. } => format!("ran: {name}"),
        other => format!("{other:?}"),
    });
    words.collect()
}

#[test]
fn a_subagent_opens_a_tab_and_a_shell_opens_the_panel() {
    let mut app = app();
    logs::mixed(&mut app);
    press(&mut app, "working", "c1");
    assert_eq!(app.nav.view, View::Run);
    assert_eq!(
        app.runs.lit("working").unwrap().title,
        "Find every place the effort ladder is read"
    );
    assert_eq!((app.nav.panel, &app.runs.expanded), (None, &None));

    app.nav.view = View::Chat;
    press(&mut app, "working", "s1");
    assert_eq!(app.nav.view, View::Chat);
    assert_eq!(app.nav.panel, Some(PanelTab::More));
    assert_eq!(app.runs.expanded.as_deref(), Some("s1"));
}

#[test]
fn closing_the_tab_on_screen_leaves_the_chat() {
    let mut app = app();
    logs::mixed(&mut app);
    press(&mut app, "working", "c1");
    press(&mut app, "working", "c2");
    app.close_run("working", "c1");
    assert_eq!(app.nav.view, View::Run, "the other one is lit");
    app.close_run("working", "c2");
    assert_eq!(app.nav.view, View::Chat);
}

#[test]
fn an_fx_child_opens_only_once_it_has_ended() {
    let mut app = app();
    logs::fx(&mut app);
    press(&mut app, "working", "f1");
    assert_eq!((app.nav.view, app.nav.panel), (View::Chat, None));
    press(&mut app, "working", "f2");
    assert_eq!(app.nav.view, View::Run);
}

#[test]
fn a_bots_shell_opens_its_tasks_tab_and_its_more_tab_lists_no_runs() {
    let mut app = app();
    Log::new("bot-chat", "claude_code")
        .shell("s1", "Bash", "Serve the docs", "pnpm docs")
        .land(&mut app, &["task-s1"]);
    press(&mut app, "bot-chat", "s1");
    assert_eq!(app.nav.panel, Some(PanelTab::Tasks));
    assert!(app.draw(Place::More(More::Runs, "bot-chat")).is_none());
}

#[test]
fn a_session_with_no_runs_draws_no_section() {
    let mut app = app();
    assert!(
        app.draw(Place::More(More::Runs, "working")).is_none(),
        "nothing read yet"
    );
    Log::new("working", "claude_code").say(None, "hi").land(&mut app, &[]);
    assert!(app.draw(Place::More(More::Runs, "working")).is_none());
}

#[test]
fn only_a_task_the_harness_still_holds_can_be_stopped() {
    let mut app = app();
    logs::mixed(&mut app);
    let stoppable = |app: &App, run: &str| {
        let t = app.transcript("working").unwrap();
        list::stoppable(app, "working", t.run(run).unwrap()).map(str::to_string)
    };
    assert_eq!(
        stoppable(&app, "c1").as_deref(),
        Some("task-c1"),
        "the task, not the call"
    );
    assert_eq!(stoppable(&app, "c3"), None, "it ended");
    let mut app = self::app();
    logs::fx(&mut app);
    assert_eq!(stoppable(&app, "f1"), None, "fx names no task");
}

#[test]
fn stop_names_the_session_and_the_task() {
    let mut app = app();
    logs::mixed(&mut app);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    app.answer_with(&["stop_task"], move |_, args| {
        seen.lock().unwrap().push(args.clone());
        Ok(json!(null))
    });
    list::stop(&mut app, "working", "task-c1");
    assert_eq!(
        *asked.lock().unwrap(),
        [json!({ "sessionId": "working", "taskId": "task-c1" })]
    );
}

#[test]
fn the_brief_is_drawn_until_the_childs_own_log_holds_it() {
    let mut app = app();
    let mut log = Log::new("working", "claude_code");
    log.agent("a", "Look", "Search the repo").say(Some("a"), "Found it");
    log.land(&mut app, &["task-a"]);
    assert_eq!(talk(&app, "a"), ["asked: Search the repo", "said: Found it"]);

    app.store.chats.clear();
    let mut log = Log::new("working", "claude_code");
    log.agent("a", "Look", "Search the repo")
        .add(Some("a"), json!({ "type": "user_message", "text": "Search the repo" }))
        .say(Some("a"), "Found it");
    log.land(&mut app, &["task-a"]);
    assert_eq!(talk(&app, "a"), ["asked: Search the repo", "said: Found it"]);
}

#[test]
fn a_handback_reads_as_the_reply_it_is_and_its_result_goes() {
    let mut app = app();
    let mut log = Log::new("working", "claude_code");
    log.agent("a", "Look", "Go")
        .call(Some("a"), "b", "Bash", "shell", json!({ "command": "ls" }))
        .call(
            Some("a"),
            "h",
            "SubagentHandback",
            "other",
            json!({ "message": "Three places" }),
        )
        .answer(Some("a"), "h", "delivered")
        .call(Some("a"), "h2", "SubagentHandback", "other", json!({}));
    log.land(&mut app, &["task-a"]);
    let said = ["asked: Go", "ran: Bash", "said: Three places", "ran: SubagentHandback"];
    assert_eq!(talk(&app, "a"), said);
}

#[test]
fn an_opencode_report_is_the_answer_once_the_child_ends() {
    let mut app = app();
    let mut log = Log::new("working", "opencode");
    log.agent("a", "Count", "Count them");
    log.land(&mut app, &["task-a"]);
    assert_eq!(talk(&app, "a"), ["asked: Count them"]);
    app.store.chats.clear();
    log.answer(None, "a", "There are 41").end("a").land(&mut app, &[]);
    assert_eq!(talk(&app, "a"), ["asked: Count them", "said: There are 41"]);
}

#[test]
fn an_fx_child_reads_from_what_fx_saved_and_never_the_parents_log() {
    let mut app = app();
    logs::fx(&mut app);
    let t = app.transcript("working").unwrap();
    let run = t.run("f2").unwrap();
    let before = Conversation::of(run, Some("It matches."), None);
    assert_eq!(before.agent.as_deref(), Some("reviewer"));
    assert_eq!(before.events.len(), 1, "the brief alone until the read lands");
    let saved = Log::new("working", "fx").say(None, "It matches.").events();
    let saved: Vec<_> = serde_json::from_value::<Vec<ui_base::dray_core::events::AgentEvent>>(saved)
        .unwrap()
        .into_iter()
        .map(std::sync::Arc::new)
        .collect();
    assert_eq!(Conversation::of(run, None, Some(&saved)).events.len(), 2);
}

/// What a press on `on` and Ctrl+A select, with `shown` on screen.
fn all_of(mut app: App, on: &str, shown: fn(&App) -> rune::El) -> Option<String> {
    app.stage((800.0, 600.0), shown);
    let mut rt = ui_base::offscreen(app);
    let wait = |rt: &mut rune::Runtime<App>| (0..10).for_each(|_| drop(rt.frame(0.1)));
    wait(&mut rt);
    let words = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(on));
    let [x, y, _, h] = words.expect("it is drawn").rect;
    let (x, y) = (x + 4.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    wait(&mut rt);
    let mods = rune::Mods {
        cmd: true,
        ctrl: cfg!(not(target_os = "macos")),
        ..Default::default()
    };
    let key = rune::Key::Command('a');
    rt.key(rune::KeyEvent { key, mods });
    wait(&mut rt);
    rt.selected_text()
}

#[test]
fn a_runs_talk_is_one_selection_in_its_tab_and_in_the_panel() {
    let ran = || {
        let mut app = app();
        let mut log = Log::new("working", "claude_code");
        log.agent("a", "Look", "Search the repo").say(Some("a"), "One.\n\nTwo.");
        log.land(&mut app, &["task-a"]);
        // The window reads the chat it opens on.
        let mut item = serde_json::to_value(app.store.session("working")).expect("an entry");
        (item["events"], item["olderBefore"]) = (log.events(), Value::Null);
        app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
        app
    };
    let mut tab = ran();
    press(&mut tab, "working", "a");
    let said = all_of(tab, "Two.", |app| view::draw(app, "working"));
    assert_eq!(said.as_deref(), Some("Search the repo\nOne.\n\nTwo."));

    // A task in a bot's row of tabs has none of its own, so its runs open in place.
    let mut panel = ran();
    panel.nav.row = Some("bot-chat".into());
    panel.runs.expanded = Some("a".into());
    let said = all_of(panel, "Two.", |app| list::draw(app, "working").expect("a section"));
    assert_eq!(said.as_deref(), Some("Search the repo\nOne.\n\nTwo."));
}
