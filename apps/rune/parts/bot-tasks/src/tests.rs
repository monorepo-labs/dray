//! The tab and the cards driven as the reader drives them, and what the server is asked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::json;
use ui_base::servers::fixture::server;
use ui_base::store::fixture::{event_json, session_json};
use ui_base::{Reply, Wire, fixture};

use super::*;

const BOT: &str = "bot-chat";

type Asked = Arc<Mutex<Vec<(String, Value)>>>;

/// Stands for the parts this one hands an action to.
struct Ears;

#[derive(Default)]
struct Heard(Vec<Action>);

impl Part for Ears {
    fn id(&self) -> &'static str {
        "ears"
    }

    fn draw(&self, place: Place, _: &App) -> Option<El> {
        match place {
            Place::AskBeside(ask) => Some(rune::el().key(format!("drawn/{}", ask.id)).size(100.0, 40.0)),
            _ => None,
        }
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        app.part_mut::<Heard>().0.push(action.clone());
        matches!(action, Action::OpenTask { .. } | Action::Open(_) | Action::OpenUrl(_))
    }
}

/// A bot's chat with `tasks` under it: an id, what its index entry adds, and its mark.
fn app(tasks: &[(&str, Value, Value)]) -> (App, Asked) {
    let mut app = App::with_parts(&[&BotTasks, &ui_prs::PrData, &Ears]);
    fixture::world(&mut app);
    let row = |id: &str, more: Value| {
        let mut own = json!({ "projectPath": fixture::DRAY, "cwd": fixture::DRAY });
        own.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        session_json(id, id, "2026-01-01T11:00:00Z", own)
    };
    let mut rows = vec![row(BOT, json!({ "cwd": "/home/ada/.dray/bots/developer" }))];
    let mut marks = Vec::new();
    for (id, more, pr) in tasks {
        let mut more = more.clone();
        more["parentSessionId"] = json!(more["parentSessionId"].as_str().unwrap_or(BOT));
        more["worktreeName"] = json!(id);
        rows.push(row(id, more));
        if pr.is_object() {
            let mut mark = serde_json::to_value(pr::fixture(7, pr.clone())).unwrap();
            mark["headRefName"] = json!(format!("worktree-{id}"));
            marks.push(mark);
        }
    }
    app.store.land_sessions(json!(rows));
    let asked = answers(&mut app, &[("pr_marks", Ok(json!(marks)))]);
    let paths = vec![fixture::DRAY.to_string()];
    ui_prs::watch(
        &mut app,
        ui_prs::Watch {
            paths,
            ..Default::default()
        },
    );
    app.nav.session = Some(BOT.into());
    asked.lock().unwrap().clear();
    (app, asked)
}

/// Answers these over the ordinary ones, and keeps every ask bar the marks'.
fn answers(app: &mut App, over: &[(&str, Reply)]) -> Asked {
    let asked = Asked::default();
    let ok = [
        ("merge_pr", json!(null)),
        (
            "set_session_flags",
            session_json("t", "t", "2026-01-01T11:00:00Z", json!({ "archived": true })),
        ),
        (
            "worktree_disposition",
            json!({ "exists": true, "changedFiles": 0, "unpushedCommits": 0, "unchecked": false }),
        ),
        ("remove_session_worktree", json!(null)),
        ("delete_session", json!(null)),
        ("detach_session", json!(null)),
        ("fork_session", json!(null)),
        ("hold_session_settle", json!(null)),
        ("get_session_by_id", json!(null)),
    ];
    let mut replies: HashMap<String, Reply> = ok.map(|(cmd, v)| (cmd.to_string(), Ok(v))).into();
    replies.extend(over.iter().map(|(cmd, r)| (cmd.to_string(), r.clone())));
    let answer = |(cmd, reply): (String, Reply)| {
        let (log, name) = (asked.clone(), cmd.clone());
        let answer = move |args: &Value| {
            if name != "pr_marks" {
                log.lock().unwrap().push((name.clone(), args.clone()));
            }
            reply.clone()
        };
        (cmd, Arc::new(answer) as ui_base::Answer)
    };
    app.fixture_wire(Wire::fixture(replies.into_iter().map(answer).collect()));
    asked
}

fn tab(app: &App, cx: &mut Cx<App>) -> El {
    // As the window has it: Return presses what the keyboard is on.
    cx.web_focus();
    let tasks = app.draw(Place::Panel(PanelTab::Tasks, BOT));
    col().w_full().h_full().children(tasks).children(app.take_layer())
}

fn composer(app: &App, _: &mut Cx<App>) -> El {
    let above = app.draw(Place::AboveComposer(Some(BOT)));
    col().w_full().h_full().children(above).children(app.take_layer())
}

fn drive(app: App, view: fn(&App, &mut Cx<App>) -> El) -> Runtime<App> {
    let mut rt = Runtime::new(app, view, (420.0, 800.0), Env::new(true, 1.0));
    // The app's own tick, which passes on what the store has to say.
    rt.poll = ui_base::offscreen(App::with_parts(&[])).poll;
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.0);
}

fn named(rt: &Runtime<App>, role: &str, name: &str) -> bool {
    !rt.find_all_by_role(role, name).is_empty()
}

fn cmds(asked: &Asked) -> Vec<String> {
    asked.lock().unwrap().iter().map(|(cmd, _)| cmd.clone()).collect()
}

fn last(asked: &Asked) -> (String, Value) {
    asked.lock().unwrap().last().cloned().expect("something asked")
}

fn heard(rt: &Runtime<App>) -> Vec<Action> {
    rt.state.part::<Heard>().map_or(Vec::new(), |h| h.0.clone())
}

fn ready() -> [(&'static str, Value, Value); 1] {
    [("t", json!({}), json!({}))]
}

fn merge(rt: &mut Runtime<App>) {
    rt.click("merge/t#7/merge");
    rt.click("merge/t#7/confirm");
    rt.frame(0.0);
}

#[test]
fn a_click_opens_a_tab_and_a_chord_switches_to_the_task() {
    let (app, _) = app(&[("t", json!({}), json!(null))]);
    let mut rt = drive(app, tab);
    rt.click("task/t");
    assert!(matches!(&heard(&rt)[..], [Action::OpenTask { id, alone: false }] if id == "t"));
    rt.update(|_, tx| tx.focus("task/t", true));
    rt.frame(0.0);
    press(&mut rt, Key::Enter, Mods::default());
    assert!(matches!(heard(&rt).last(), Some(Action::OpenTask { alone: false, .. })));
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods {
        cmd: true,
        ..Mods::default()
    }));
    rt.click("task/t");
    assert!(matches!(heard(&rt).last(), Some(Action::OpenTask { alone: true, .. })));
}

/// A task with `n` subtasks, newest first, the `busy` one working.
fn many(n: usize, busy: Option<usize>) -> App {
    let ids: Vec<String> = (0..n).map(|i| format!("s{i}")).collect();
    let mut tasks = vec![("t", json!({}), json!(null))];
    tasks.extend(ids.iter().enumerate().map(|(i, id)| {
        let mut own = json!({ "parentSessionId": "t", "created": format!("2026-01-01T10:{:02}:00Z", 59 - i) });
        if busy == Some(i) {
            own["status"] = json!("in_progress");
        }
        (id.as_str(), own, json!(null))
    }));
    app(&tasks).0
}

fn listed(rt: &Runtime<App>, n: usize) -> Vec<usize> {
    let mut rows: Vec<_> = (0..n)
        .filter_map(|i| Some((rt.find(&format!("task/s{i}"))?.1, i)))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, i)| i).collect()
}

#[test]
fn many_subtasks_fold_behind_a_row_that_opens_and_shuts() {
    let mut rt = drive(many(40, Some(20)), tab);
    assert_eq!(listed(&rt, 40), [0, 1, 2]);
    rt.click_by_role("button", "Show all 40");
    // Rows ease to their places here, where the window lands them at once.
    rt.frame(0.0);
    rt.frame(1.0);
    assert_eq!(listed(&rt, 40), (0..40).collect::<Vec<_>>());
    assert!(!named(&rt, "button", "Show all 40"));
    rt.update(|_, tx| tx.scroll_into_view("task/t/subtasks"));
    rt.frame(0.0);
    rt.click_by_role("button", "Show less");
    rt.frame(0.0);
    rt.frame(1.0);
    assert_eq!(listed(&rt, 40), [0, 1, 2]);
    let (_, y) = rt.find("task/t/subtasks").expect("the row");
    assert!((0.0..800.0).contains(&y), "{y}");
    assert!(heard(&rt).is_empty());
}

#[test]
fn no_row_folds_three_subtasks() {
    let rt = drive(many(3, Some(2)), tab);
    assert_eq!(listed(&rt, 3), [0, 1, 2]);
    assert!(rt.find("task/t/subtasks").is_none());
}

#[test]
fn the_fold_wears_the_orb_only_for_work_it_hides() {
    let orbs = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|e| e.label.as_deref() == Some("Working"))
            .count()
    };
    for (busy, folded, open) in [(None, 0, 0), (Some(1), 1, 1), (Some(20), 1, 1)] {
        let mut rt = drive(many(40, busy), tab);
        assert_eq!((listed(&rt, 40), orbs(&rt)), (vec![0, 1, 2], folded), "{busy:?}");
        rt.click("task/t/subtasks");
        rt.frame(0.0);
        rt.frame(1.0);
        assert_eq!(orbs(&rt), open, "{busy:?}");
    }
}

#[test]
fn a_merge_is_asked_twice_then_settles_the_task() {
    let (app, asked) = app(&ready());
    let mut rt = drive(app, tab);
    rt.click("merge/t#7/merge");
    assert!(cmds(&asked).is_empty());
    rt.click("merge/t#7/cancel");
    assert!(named(&rt, "button", "Merge") && cmds(&asked).is_empty());
    merge(&mut rt);
    assert_eq!(cmds(&asked), ["merge_pr", "set_session_flags", "worktree_disposition"]);
    let sent = asked.lock().unwrap().clone();
    assert_eq!(
        sent[0].1,
        json!({ "cwd": fixture::DRAY, "number": 7, "method": "squash" })
    );
    let flags = &sent[1].1;
    assert_eq!((&flags["sessionId"], &flags["archived"]), (&json!("t"), &json!(true)));
    // Working the button never opened the row under it.
    assert!(!heard(&rt).iter().any(|a| matches!(a, Action::OpenTask { .. })));
}

#[test]
fn a_merge_asks_before_unsaved_work_goes_with_the_tree() {
    let holds = |files: u32, exists: bool| json!({ "exists": exists, "changedFiles": files, "unpushedCommits": 0, "unchecked": false });
    for (tree, asks) in [
        (Ok(holds(0, true)), false),
        (Ok(holds(2, true)), true),
        (Ok(holds(0, false)), false),
        (Err(json!("no git")), true),
    ] {
        let (mut app, _) = app(&ready());
        let asked = answers(&mut app, &[("worktree_disposition", tree.clone())]);
        let mut rt = drive(app, tab);
        merge(&mut rt);
        let said = heard(&rt);
        let mut deleted = said.iter().filter_map(|a| match a {
            Action::DeleteWorktree { session, ask, .. } => Some((session.as_str(), *ask)),
            _ => None,
        });
        assert_eq!(deleted.next(), Some(("t", asks)), "{tree:?}");
        assert!(!cmds(&asked).contains(&"remove_session_worktree".to_string()));
    }
}

#[test]
fn a_task_still_working_is_merged_and_left_running() {
    let (app, asked) = app(&[("t", json!({ "status": "in_progress" }), json!({}))]);
    let mut rt = drive(app, tab);
    merge(&mut rt);
    assert_eq!(cmds(&asked), ["merge_pr"]);
    assert!(!named(&rt, "button", "Settle"));
}

#[test]
fn a_refused_merge_says_so_and_settles_nothing() {
    let (mut app, _) = app(&ready());
    let asked = answers(&mut app, &[("merge_pr", Err(json!("Base branch was modified")))]);
    let mut rt = drive(app, tab);
    merge(&mut rt);
    assert_eq!(cmds(&asked), ["merge_pr"]);
    assert!(rt.find("merge/t#7/failed").is_some());
    assert!(named(&rt, "button", "Merge"));
}

#[test]
fn a_task_merged_elsewhere_offers_settle_on_hover() {
    let (app, _) = app(&[("t", json!({}), json!({ "state": "MERGED" }))]);
    let mut rt = drive(app, tab);
    let (x, y) = rt.find("task/t").expect("a row");
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.click("task/t/Settle");
    assert!(settled(&rt));
}

#[test]
fn the_menu_settles_a_task() {
    let (app, _) = app(&[("t", json!({}), json!(null))]);
    let mut rt = drive(app, tab);
    pick(&mut rt, "Settle");
    assert!(settled(&rt));
}

/// The whole app's settle was asked for: its sound, and the worktree after it.
fn settled(rt: &Runtime<App>) -> bool {
    matches!(heard(rt).last(), Some(Action::Settle(id)) if id == "t")
}

#[test]
fn a_refused_write_is_said_over_the_composer() {
    for name in ["Pin", "Detach from bot"] {
        let (mut app, _) = app(&[("t", json!({}), json!(null))]);
        let no = Err(json!("disk full"));
        answers(&mut app, &[("set_session_flags", no.clone()), ("detach_session", no)]);
        let mut rt = drive(app, tab);
        pick(&mut rt, name);
        assert_eq!(rt.state.store.error.as_deref(), Some("disk full"), "{name}");
    }
}

#[test]
fn deleting_the_task_on_screen_leaves_it() {
    let (mut app, _) = app(&ready());
    (app.nav.page, app.nav.session) = (Page::Task, Some("t".into()));
    menu::delete(&mut app, "t".into());
    assert_eq!((app.nav.page, app.nav.session), (Page::NewTask, None));
}

#[test]
fn enter_opens_a_row_and_space_does_not() {
    let (app, _) = app(&ready());
    let mut rt = drive(app, tab);
    let space = || Key::Text(" ".into());
    press(&mut rt, Key::Tab, Mods::default());
    press(&mut rt, space(), Mods::default());
    assert!(heard(&rt).is_empty());
    press(&mut rt, Key::Enter, Mods::default());
    assert!(matches!(&heard(&rt)[..], [Action::OpenTask { .. }]));
    // More is the next stop, and lights the row only once it is on it.
    assert!(state(&rt.state).focused.is_none());
    press(&mut rt, Key::Tab, Mods::default());
    assert_eq!(state(&rt.state).focused.as_deref(), Some("t"));
    press(&mut rt, space(), Mods::default());
    assert!(rt.state.menu(&menu::id("t")).is_some());
}

/// Puts the task on a machine nothing reaches.
fn on_studio(app: &mut App) {
    let studio = server("box", json!({ "name": "Studio", "status": "disconnected" }));
    app.machines.servers.list = vec![studio];
    app.wire().note_session("t", "box");
}

#[test]
fn a_machine_that_is_down_holds_merge_back_and_says_why() {
    let (mut app, asked) = app(&ready());
    on_studio(&mut app);
    let rt = drive(app, tab);
    assert!(rt.find("task/t/blocked").is_some());
    assert!(!named(&rt, "button", "Merge") && cmds(&asked).is_empty());
}

#[test]
fn its_repo_is_merged_by_name_once_this_machine_may() {
    let (mut app, _) = app(&ready());
    let may = Ok(json!({ "login": "ada", "canMerge": true }));
    let asked = answers(&mut app, &[("merge_access", may)]);
    on_studio(&mut app);
    BotTasks.pulls_read(&mut app, &mut Tx::default());
    let mut rt = drive(app, tab);
    merge(&mut rt);
    let sent = asked.lock().unwrap().clone();
    let [.., (cmd, args), (held, settle)] = &sent[..] else {
        panic!("{sent:?}")
    };
    assert_eq!(
        (cmd.as_str(), &args["cwd"]),
        ("merge_pr", &json!(ui_prs::slug_key("o/r")))
    );
    // It settles there once that machine is back.
    assert_eq!(held, "hold_session_settle");
    let want = json!({ "machine": "box", "sessionId": "t", "removeWorktree": true });
    assert!(
        want.as_object().unwrap().iter().all(|(k, v)| settle[k] == *v),
        "{settle}"
    );
}

/// Opens `t`'s menu and picks the row called `name`.
fn pick(rt: &mut Runtime<App>, name: &str) {
    rt.update(|app, _| menu::open(app, "t", ui_base::kit::At::Point(10.0, 10.0)));
    rt.frame(0.0);
    rt.click_by_role("menuitem", name);
}

#[test]
fn the_menu_flags_a_task() {
    for (item, name, want) in [
        (json!({}), "Pin", json!({ "pinned": true })),
        (json!({ "pinned": true }), "Unpin", json!({ "pinned": false })),
        // The two never hold at once.
        (json!({}), "Set aside", json!({ "aside": true, "pinned": false })),
        (
            json!({ "aside": true }),
            "Pin",
            json!({ "pinned": true, "aside": false }),
        ),
        (json!({ "aside": true }), "Bring back", json!({ "aside": false })),
    ] {
        let (app, asked) = app(&[("t", item, json!(null))]);
        let mut rt = drive(app, tab);
        pick(&mut rt, name);
        let mut want = want;
        want["sessionId"] = json!("t");
        let mut sent = asked.lock().unwrap()[0].clone();
        sent.1.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        assert_eq!(sent, ("set_session_flags".into(), want), "{name}");
        assert!(rt.state.menu.is_none());
    }
}

#[test]
fn delete_asks_first_and_forgets_it_was_asked() {
    let (app, asked) = app(&[("t", json!({}), json!(null))]);
    let mut rt = drive(app, tab);
    pick(&mut rt, "Delete");
    assert!(cmds(&asked).is_empty() && !named(&rt, "menuitem", "Pin"));
    rt.click_by_role("menuitem", "Cancel");
    assert!(rt.state.menu.is_none() && cmds(&asked).is_empty());
    pick(&mut rt, "Delete");
    rt.click_by_role("menuitem", "Delete");
    assert_eq!(last(&asked), ("delete_session".into(), json!({ "sessionId": "t" })));
}

#[test]
fn a_working_task_neither_forks_nor_settles() {
    let (app, _) = app(&[("t", json!({ "status": "in_progress" }), json!(null))]);
    let mut rt = drive(app, tab);
    rt.update(|app, _| menu::open(app, "t", ui_base::kit::At::Point(10.0, 10.0)));
    rt.frame(0.0);
    assert!(!named(&rt, "menuitem", "Settle"));
    let fork = rt.find_all_by_role("menuitem", "Fork").remove(0);
    assert!(fork.disabled);
}

#[test]
fn a_number_forks_as_soon_as_the_ways_to_are_up() {
    let (app, asked) = app(&[("t", json!({}), json!(null))]);
    let mut rt = drive(app, tab);
    rt.update(|app, _| {
        menu::open(app, "t", ui_base::kit::At::Point(10.0, 10.0));
    });
    rt.frame(0.0);
    press(&mut rt, Key::Text("2".into()), Mods::default());
    assert!(cmds(&asked).is_empty(), "the ways to fork were not up");
    rt.update(|app, _| app.menu.as_mut().unwrap().sub = Some("Fork".into()));
    rt.frame(0.0);
    press(&mut rt, Key::Text("2".into()), Mods::default());
    let (cmd, args) = last(&asked);
    assert_eq!(cmd, "fork_session");
    assert_eq!((&args["sessionId"], &args["worktree"]), (&json!("t"), &json!(false)));
    let to = args["forkId"].as_str().unwrap().to_string();
    assert!(matches!(heard(&rt).last(), Some(Action::Open(id)) if *id == to));
}

#[test]
fn an_agent_that_keeps_its_chats_by_folder_forks_in_place_alone() {
    let (app, _) = app(&[("t", json!({ "harness": "opencode" }), json!(null))]);
    let mut rt = drive(app, tab);
    rt.update(|app, _| {
        menu::open(app, "t", ui_base::kit::At::Point(10.0, 10.0));
        app.menu.as_mut().unwrap().sub = Some("Fork".into());
    });
    rt.frame(0.0);
    assert!(named(&rt, "menuitem", "Fork here"));
    assert!(!named(&rt, "menuitem", "Fork in new worktree"));
}

fn ask(session: &str) -> Value {
    event_json(
        session,
        &format!("ask-{session}"),
        9,
        json!({
            "type": "permission_requested", "requestId": session, "toolUseId": "t1", "toolName": "Bash",
            "input": {}, "options": [],
        }),
    )
}

/// Tasks `ids`, newest first, each waiting on a card.
fn waiting(ids: &[&str]) -> App {
    let tasks: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(n, id)| {
            let at = format!("2026-01-01T10:{:02}:00Z", 59 - n);
            (*id, json!({ "created": at }), json!(null))
        })
        .collect();
    let (mut app, _) = app(&tasks);
    ids.iter().for_each(|id| asks(&mut app, id));
    app
}

/// `id` asks, as the server says it, with its transcript already read.
fn asks(app: &mut App, id: &str) {
    let read = session_json(id, id, "2026-01-01T11:00:00Z", json!({ "events": [] }));
    app.store.land_transcript(id, Ok(read));
    hear(app, ask(id));
}

fn hear(app: &mut App, event: Value) {
    app.store.event("agent_event", &event);
    BotTasks.event("agent_event", &event, app, &mut Tx::default());
}

fn up(rt: &Runtime<App>, id: &str) -> bool {
    rt.find(&format!("drawn/ask-{id}")).is_some()
}

#[test]
fn a_task_heard_writing_still_has_its_secret_read() {
    let (mut app, asked) = app(&[("a", json!({}), json!(null))]);
    let block = json!({ "messageId": "m", "index": 0 });
    let writing = json!({ "type": "delta", "delta": "block_start", "block": block, "blockType": { "type": "text" } });
    hear(&mut app, event_json("a", "", 0, writing));
    let secret = json!({ "type": "secret_requested", "requestId": "r", "name": "KEY", "reason": "to test" });
    hear(&mut app, event_json("a", "secret", 1, secret));
    let reads = |cmd: &str| asked.lock().unwrap().iter().filter(|(c, _)| c == cmd).count();
    assert_eq!(reads("get_session_by_id"), 1);
}

#[test]
fn one_card_is_up_at_a_time_and_the_arrows_go_round() {
    let mut rt = drive(waiting(&["a", "b", "c"]), composer);
    let mut seen = Vec::new();
    for _ in 0..4 {
        seen.extend(["a", "b", "c"].into_iter().filter(|id| up(&rt, id)));
        rt.click("crew/next");
    }
    assert_eq!(seen, ["a", "b", "c", "a"]);
    rt.click("crew/prev");
    assert!(up(&rt, "a"));
    rt.click("crew/prev");
    assert!(up(&rt, "c"));
}

#[test]
fn a_newer_ask_moves_the_count_and_not_the_card() {
    let (mut app, _) = app(&[
        ("new", json!({ "created": "2026-01-01T10:59:00Z" }), json!(null)),
        ("old", json!({ "created": "2026-01-01T10:00:00Z" }), json!(null)),
    ]);
    asks(&mut app, "old");
    let mut rt = drive(app, composer);
    assert!(up(&rt, "old") && rt.find("crew/next").is_none());
    rt.update(|app, _| asks(app, "new"));
    rt.frame(0.0);
    assert!(up(&rt, "old") && rt.find("crew/next").is_some());
    let answered = json!({
        "type": "permission_decided", "requestId": "old", "toolUseId": "t1",
        "behavior": "allow", "label": "Allow once", "automatic": false,
    });
    rt.update(|app, _| hear(app, event_json("old", "said", 10, answered)));
    rt.frame(0.0);
    assert!(up(&rt, "new") && rt.find("crew/next").is_none());
}

#[test]
fn a_card_not_read_yet_says_so_and_opens_its_task() {
    let (mut app, _) = app(&[("t", json!({}), json!(null))]);
    // Only the log has a secret's card, and its read is on the way.
    let secret = json!({ "type": "secret_requested", "requestId": "r", "name": "KEY", "reason": "to test" });
    app.store.event("agent_event", &event_json("t", "secret", 1, secret));
    app.store.open("t");
    let mut rt = drive(app, composer);
    assert!(!up(&rt, "t"));
    rt.click("crew/open");
    assert!(matches!(heard(&rt).last(), Some(Action::Open(id)) if id == "t"));
}

/// A reconnect brings the asks as an event and the list they belong to as a reply.
#[test]
fn a_task_listed_after_it_asked_is_read() {
    let (mut app, _) = app(&[]);
    let asked = answers(&mut app, &[]);
    hear(&mut app, ask("t"));
    assert!(cmds(&asked).is_empty());
    let mut rows = serde_json::to_value(&app.store.sessions).unwrap();
    let late = json!({ "parentSessionId": BOT, "projectPath": fixture::DRAY, "cwd": fixture::DRAY });
    let late = session_json("t", "t", "2026-01-01T11:00:00Z", late);
    rows.as_array_mut().unwrap().push(late);
    let read = [
        ("list_session_index_items", Ok(rows)),
        ("get_session_by_id", Err(json!("no"))),
    ];
    let asked = answers(&mut app, &read);
    app.read(Read::Sessions);
    assert!(cmds(&asked).contains(&"get_session_by_id".into()), "{:?}", cmds(&asked));
    assert_eq!(state(&app).picked.as_deref(), Some("t"));
}

/// Nothing else need be heard first: with no other task at work, nothing would be.
#[test]
fn a_bot_opened_from_its_row_has_its_waiting_task_read() {
    let (mut app, _) = app(&[("t", json!({}), json!(null))]);
    let asked = answers(&mut app, &[]);
    app.nav.session = Some("elsewhere".into());
    hear(&mut app, ask("t"));
    assert!(cmds(&asked).is_empty(), "{:?}", cmds(&asked));
    app.nav.session = Some(BOT.into());
    assert!(BotTasks.frame(0.0, &mut app, &mut Tx::default()));
    assert!(cmds(&asked).contains(&"get_session_by_id".into()));
    assert!(!BotTasks.frame(0.0, &mut app, &mut Tx::default()));
}

#[test]
fn a_card_that_would_not_load_is_tried_again_as_the_asking_moves() {
    let (mut app, _) = app(&[("a", json!({}), json!(null)), ("b", json!({}), json!(null))]);
    let asked = answers(&mut app, &[("get_session_by_id", Err(json!("no")))]);
    let reads = || {
        asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, args)| args["sessionId"] == "a")
            .count()
    };
    hear(&mut app, ask("a"));
    assert_eq!(reads(), 1);
    // Its own failure is no reason to ask again.
    BotTasks.landed(&Read::Bots, &mut app, &mut Tx::default());
    assert_eq!(reads(), 1);
    hear(&mut app, ask("b"));
    assert_eq!(reads(), 2);
}

#[test]
fn a_finished_task_is_read_once_its_card_is_up() {
    let (mut app, _) = app(&[("t", json!({ "status": "completed" }), json!(null))]);
    let asked = answers(&mut app, &[("mark_session_read", Ok(json!(null)))]);
    app.nav.page = Page::Task;
    asks(&mut app, "t");
    assert_eq!(cmds(&asked), ["mark_session_read"]);
}

#[test]
fn a_locked_vault_is_drawn_over_the_card_it_holds_up() {
    let mut app = waiting(&["t"]);
    let locked = json!({ "type": "vault_unlock_requested", "requestId": "v", "names": ["TOKEN"] });
    hear(&mut app, event_json("t", "lock", 10, locked));
    let rt = drive(app, composer);
    let (_, lock) = rt.find("crew-vault/lock").expect("the vault's card");
    let (_, card) = rt.find("drawn/ask-t").expect("the card under it");
    assert!(lock < card);
}

#[test]
fn nothing_is_drawn_where_nobody_asks() {
    let (app, _) = app(&ready());
    assert!(app.draw(Place::AboveComposer(Some(BOT))).is_none());
    assert!(app.draw(Place::AboveComposer(None)).is_none());
}

#[test]
fn a_task_left_only_serving_shows_its_port_until_its_tasks_move() {
    let (mut app, _) = app(&[("t", json!({}), json!(null))]);
    let running = json!([{ "taskId": "1", "taskType": "local_bash", "description": "pnpm dev" }]);
    let tasks = |tasks: Value| {
        let moved = json!({ "type": "background_tasks_changed", "tasks": tasks });
        event_json("t", "bg", 3, moved)
    };
    hear(&mut app, tasks(running.clone()));
    assert!(app.store.crew_of(BOT)[0].background);
    let serving = json!({ "sessionId": "t", "ports": [5173, 5174] });
    app.store.event("session_serving", &serving);
    let row = &app.store.crew_of(BOT)[0];
    assert_eq!((&row.serving[..], row.background), (&[5173, 5174][..], false));
    hear(&mut app, tasks(running.clone()));
    assert!(app.store.crew_of(BOT)[0].serving.is_empty());
    let live = json!({ "tasks": [tasks(running)], "serving": [{ "sessionId": "t", "ports": [8080] }] });
    app.store.event("live_state", &live);
    assert_eq!(app.store.crew_of(BOT)[0].serving, [8080]);
}

#[test]
fn the_composer_counts_what_the_tab_groups() {
    let (app, _) = app(&[
        ("ready", json!({}), json!({})),
        ("busy", json!({ "status": "in_progress" }), json!(null)),
        (
            "ci",
            json!({}),
            json!({ "checksState": "RUNNING", "mergeStateStatus": "BLOCKED", "number": 8 }),
        ),
        ("idle", json!({}), json!(null)),
        ("aside", json!({ "aside": true }), json!(null)),
    ]);
    let want = Counts {
        working: 1,
        ready: 1,
        checks: 1,
        other: 1,
    };
    assert_eq!(counts(&app, BOT), want);
}
