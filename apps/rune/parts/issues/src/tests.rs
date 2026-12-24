//! What the page and its pane do under the pointer and the keys, which React has
//! no tests for, through the real window with a server made of closures.

use std::sync::{Arc, Mutex};

use dray_core::issues::{Issue, IssueTracker};
use rune::{El, Key, KeyEvent, Mods, Runtime, Tx};
use ui_base::{Action, App, Page, Part, Place, Reply, Value, dray_core, fixture, json, offscreen};
use ui_issues::{data, tracker_of_id};

use crate::page::{ask, state};
use crate::start::compose;
use crate::{Issues, is_pull};

/// Stands in for the shell: the page, with its details beside it. It keeps
/// what the form was last asked for.
struct Shell;

#[derive(Default)]
struct Form(Option<(IssueTracker, Option<String>)>);

/// The Escapes nothing on screen had a use for.
#[derive(Default)]
struct Left(usize);

impl Part for Shell {
    fn id(&self) -> &'static str {
        "shell"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let Action::NewIssue(on) = action else { return false };
        app.part_mut::<Form>().0 = on.clone();
        true
    }

    fn key_last(&self, _: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
        app.part_mut::<Left>().0 += 1;
        true
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Frame = place else { return None };
        let detail = app.draw(Place::Detail(Page::Issues));
        let page = app.draw(Place::Page(app.nav.page)).unwrap_or_else(rune::el);
        let page = rune::col().grow(1.0).min_w(0.0).child(page);
        let page = match app.prefs.get("test.short") {
            Some(_) => page.h(260.0),
            None => page.h_full(),
        };
        Some(
            rune::row()
                .w_full()
                .h_full()
                .child(page)
                .children(detail.map(|e| rune::col().h_full().w(400.0).child(e))),
        )
    }
}

static PARTS: &[&dyn Part] = &[&Shell, &ui_issues::IssueData, &Issues];
const COMMANDS: &[&str] = &[
    "get_integrations",
    "list_issues_page",
    "list_issue_filters",
    "list_models",
    "list_session_index_items",
    "get_issue",
    "update_issue",
    "send_issue_to_bot",
    "send_msg",
    "get_session_by_id",
    "clone_github_repo",
];

#[derive(Default)]
struct Calls {
    got: Vec<(String, Value)>,
    refused: Vec<&'static str>,
}

/// Every call the server got, and the commands it refuses.
#[derive(Clone, Default)]
struct Server(Arc<Mutex<Calls>>);

impl Server {
    fn refuse(&self, cmd: &'static str) {
        self.0.lock().unwrap().refused.push(cmd);
    }

    /// What `cmd` was last called with.
    fn got(&self, cmd: &str) -> Value {
        let held = self.0.lock().unwrap();
        let mut calls = held.got.iter().rev();
        calls.find(|(c, _)| c == cmd).map_or(Value::Null, |(_, v)| v.clone())
    }

    fn times(&self, cmd: &str) -> usize {
        self.0.lock().unwrap().got.iter().filter(|(c, _)| c == cmd).count()
    }
}

fn launch(tracker: &str) -> (Runtime<App>, Server) {
    launch_with(tracker, |_| {})
}

/// The page open on `tracker`, over the fixture's sessions, bot and issues.
fn launch_with(tracker: &str, change: impl FnOnce(&mut App)) -> (Runtime<App>, Server) {
    let all: Value = serde_json::from_str(include_str!("../fixtures/issues.json")).unwrap();
    let server = Server::default();
    let mut app = App::with_parts(PARTS);
    fixture::world(&mut app);
    app.store.projects[1].remote = Some("github.com/ada/site".into());
    let half = server.clone();
    app.answer_with(COMMANDS, move |cmd, args| {
        let mut held = half.0.lock().unwrap();
        held.got.push((cmd.into(), args.clone()));
        if held.refused.contains(&cmd) {
            return Reply::Err(json!("git said no"));
        }
        let of = |v: &Value| v.as_str().unwrap_or_default().to_string();
        Ok(match cmd {
            "get_integrations" => all["integrations"]["linear"].clone(),
            "list_issues_page" => {
                let settled = args["query"]["settled"] == true;
                let rows = &all["rows"][of(&args["query"]["tracker"])][if settled { "settled" } else { "open" }];
                json!({ "issues": rows, "next": null })
            }
            "list_issue_filters" => all["filters"][of(&args["tracker"])].clone(),
            "list_models" => json!([
                { "id": "sonnet", "label": "Sonnet 5", "arg": "sonnet", "efforts": ["low", "high"], "defaultEffort": "high" },
            ]),
            "list_session_index_items" => json!([]),
            "clone_github_repo" => json!([
                { "path": "/home/ada/dray/engine", "name": "engine", "remote": "github.com/ada/engine", "lastSelected": "" },
            ]),
            "send_msg" => json!({}),
            _ => Value::Null,
        })
    });
    app.prefs.set("ade.issueTracker", tracker);
    app.nav.page = Page::Issues;
    change(&mut app);
    ui_issues::IssueData.connected(&mut app);
    let mut window = offscreen(app);
    for _ in 0..3 {
        window.frame(0.0);
    }
    (window, server)
}

fn press(window: &mut Runtime<App>, key: Key) {
    chord(window, key, Mods::default());
}

fn chord(window: &mut Runtime<App>, key: Key, mods: Mods) {
    window.key(KeyEvent { key, mods });
    window.frame(0.0);
    window.frame(0.0);
}

fn command() -> Mods {
    Mods {
        cmd: true,
        ctrl: cfg!(not(target_os = "macos")),
        ..Mods::default()
    }
}

fn types(window: &mut Runtime<App>, words: &str) {
    for c in words.chars() {
        press(window, Key::Text(c.to_string()));
    }
}

fn click(window: &mut Runtime<App>, key: &str) {
    window.click(key);
    window.frame(0.0);
}

fn says(window: &Runtime<App>, words: &str) -> bool {
    window
        .elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn cursor(window: &Runtime<App>) -> Option<&str> {
    state(&window.state).cursor.as_ref().map(|i| i.identifier.as_str())
}

fn picked(window: &Runtime<App>) -> Option<&str> {
    data(&window.state).picked().map(|i| i.identifier.as_str())
}

const DRA_168: &str = "issues/list/Open/DRA-168";

#[test]
fn the_arrows_walk_the_rows_and_return_opens_one() {
    let (mut window, _) = launch("linear");
    press(&mut window, Key::Down);
    assert_eq!((cursor(&window), picked(&window)), (Some("DRA-173"), None));
    press(&mut window, Key::Down);
    assert_eq!(cursor(&window), Some("DRA-168"));
    press(&mut window, Key::Enter);
    assert_eq!(picked(&window), Some("DRA-168"));
    // An open pane follows the selection.
    press(&mut window, Key::Down);
    assert_eq!(picked(&window), Some("DRA-181"));
    for _ in 0..9 {
        press(&mut window, Key::Down);
    }
    assert_eq!(picked(&window), Some("DRA-64"), "it stops at the last");
}

#[test]
fn the_panel_shuts_the_issue_and_the_key_reopens_it() {
    let (mut window, _) = launch("linear");
    click(&mut window, DRA_168);
    assert_eq!(picked(&window), Some("DRA-168"));
    window.update(|app, tx| app.act(Action::Panel(None), tx));
    assert_eq!((picked(&window), cursor(&window)), (None, Some("DRA-168")));
    chord(&mut window, Key::Text("e".into()), command());
    assert_eq!(picked(&window), Some("DRA-168"));
    chord(&mut window, Key::Text("e".into()), command());
    assert_eq!(picked(&window), None);
}

#[test]
fn escape_drops_the_search_and_keeps_the_caret() {
    let (mut window, _) = launch("linear");
    click(&mut window, "issues/search");
    types(&mut window, "nav");
    let asked = |w: &Runtime<App>| data(&w.state).page().unwrap().query().text.clone();
    assert_eq!(asked(&window).as_deref(), Some("nav"));
    press(&mut window, Key::Escape);
    assert_eq!(asked(&window), None);
    types(&mut window, "x");
    assert_eq!(asked(&window).as_deref(), Some("x"), "the caret stayed");
}

/// With nothing to drop it goes on to the window, after a tooltip that is up.
#[test]
fn an_escape_in_an_empty_search_goes_on_once_no_tooltip_is_up() {
    let (mut window, _) = launch("linear");
    click(&mut window, "issues/search");
    let left = |w: &Runtime<App>| w.state.part::<Left>().map_or(0, |l| l.0);
    let tip = |w: &Runtime<App>| w.elements().iter().any(|e| !e.exiting && e.role == "tooltip");
    let refresh = window
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("issues/refresh"));
    let [x, y, w, h] = refresh.unwrap().rect;
    window.pointer_move(x + w / 2.0, y + h / 2.0);
    window.frame(0.0);
    window.frame(0.0);
    assert!(tip(&window));
    press(&mut window, Key::Escape);
    assert_eq!((tip(&window), left(&window)), (false, 0));
    press(&mut window, Key::Escape);
    assert_eq!(left(&window), 1);
    types(&mut window, "x");
    let asked = data(&window.state).page().unwrap().query().text.clone();
    assert_eq!(asked.as_deref(), Some("x"), "the caret stayed");
}

#[test]
fn the_form_opens_on_the_list_and_what_it_files_is_picked() {
    let (mut window, _) = launch("github");
    window.update(|app, _| ask(app, |q| q.team_id = Some("monorepo-labs/dray".into())));
    window.frame(0.0);
    click(&mut window, "issues/new");
    let form = |w: &Runtime<App>| w.state.part::<Form>().and_then(|f| f.0.clone());
    let place = Some("monorepo-labs/dray".to_string());
    assert_eq!(form(&window), Some((IssueTracker::Github, place)));
    let filed: Value = serde_json::from_str(include_str!("../fixtures/issues.json")).unwrap();
    let filed: Issue = serde_json::from_value(filed["rows"]["linear"]["open"][0].clone()).unwrap();
    window.update(|app, tx| app.act(Action::IssueFiled(Box::new(filed)), tx));
    window.frame(0.0);
    assert_eq!(picked(&window), Some("DRA-173"));
    let page = data(&window.state).page().unwrap();
    assert_eq!(page.tracker(), IssueTracker::Linear);
    window.update(|app, tx| app.act(Action::Go(Page::NewTask), tx));
    window.frame(0.0);
    assert_eq!(form(&window), None, "leaving the page takes the form down");
}

#[test]
fn another_tracker_starts_its_own_search() {
    let (mut window, _) = launch("linear");
    click(&mut window, "issues/search");
    types(&mut window, "nav");
    window.update(|app, _| ui_issues::set_issue_tracker(app, tracker_of_id("github")));
    window.frame(0.0);
    window.frame(0.0);
    assert!(says(&window, "#248"));
    assert_eq!(state(&window.state).search.text, "");
}

#[test]
fn a_finished_group_is_read_as_it_opens() {
    let (mut window, server) = launch("linear");
    assert_eq!(server.got("list_issues_page")["query"]["settled"], false);
    click(&mut window, "issues/list/head/Settled/Completed");
    assert_eq!(server.got("list_issues_page")["query"]["settled"], true);
    assert_eq!(server.times("list_issues_page"), 2);
    click(&mut window, "issues/list/head/Open/Started");
    assert!(!says(&window, "DRA-168"), "folding one takes its rows");
    // Drawn again, it asks nothing new.
    click(&mut window, "issues/list/head/Settled/Completed");
    click(&mut window, "issues/list/head/Settled/Completed");
    assert_eq!(server.times("list_issues_page"), 2);
}

#[test]
fn a_digit_moves_the_status_from_the_row() {
    let (mut window, server) = launch("linear");
    click(&mut window, &format!("{DRA_168}/status"));
    press(&mut window, Key::Text("3".into()));
    assert_eq!(server.got("update_issue")["stateId"], "s2");
    assert_eq!(picked(&window), None, "the row under it was not pressed");
}

#[test]
fn github_opens_on_what_involves_the_reader_and_a_repository_narrows_it() {
    let (mut window, server) = launch("github");
    let asked = |s: &Server| s.got("list_issues_page")["query"].clone();
    assert_eq!(asked(&server)["scope"], "involved");
    click(&mut window, "issues/state/1");
    assert_eq!(asked(&server)["settled"], true);
    click(&mut window, "issues/repo");
    click(&mut window, "issues/repo/4");
    let query = asked(&server);
    assert_eq!(
        (&query["teamId"], &query["scope"]),
        (&json!("ada/site"), &json!("assigned"))
    );
}

#[test]
fn a_row_sends_its_issue_to_the_bot() {
    let (mut window, server) = launch("linear");
    window.update(|app, _| crate::start::quick_send(app, issue("DRA-168"), "bot"));
    let args = server.got("send_issue_to_bot");
    assert_eq!((&args["botId"], &args["note"]), (&json!("bot"), &Value::Null));
    assert_eq!(args["issue"]["identifier"], "DRA-168");
    window.frame(0.0);
    assert!(says(&window, "Sent to Developer"));
    assert_eq!(window.state.prefs.str("dray.issueSendBot"), Some("bot"));
}

#[test]
fn a_model_newer_than_the_list_held_is_kept() {
    let (mut window, server) = launch("linear");
    let model = |w: &Runtime<App>| ui_base::new_task::model_name(&composed(w).on.model);
    window.update(|app, _| compose(app, &issue("DRA-168")));
    window.frame(0.0);
    assert!(!crate::start::start(&window.state).models.is_empty());
    server.0.lock().unwrap().refused.push("list_models");
    window.update(|app, _| {
        let prefs = json!({ "harness": "claude_code", "modelByHarness": { "claude_code": "newer" } });
        app.prefs.set("ade.composerPrefs", prefs);
        compose(app, &issue("DRA-171"));
    });
    window.frame(0.0);
    assert_eq!(model(&window).as_deref(), Some("newer"));
}

#[test]
fn a_model_found_by_the_pickers_own_refresh_can_be_picked() {
    let (mut window, server) = launch("linear");
    window.update(|app, _| compose(app, &issue("DRA-168")));
    window.frame(0.0);
    let reads = server.times("list_models");
    server.refuse("list_models");
    window.update(|app, _| {
        let on = crate::start::start(app).composer.picks.clone().unwrap().on;
        let model = ui_base::dray_core::models::ModelId::new("newer");
        crate::start::pick_model(app, ui_base::ModelPick { model, ..on });
    });
    window.frame(0.0);
    assert_eq!(
        server.times("list_models"),
        reads + 1,
        "read again, never judged by the old list"
    );
    assert_eq!(composed(&window).on.model.as_str(), "newer");
}

fn composed(window: &Runtime<App>) -> ui_base::new_task::TaskPicks {
    crate::start::start(&window.state).composer.picks.clone().unwrap()
}

#[test]
fn a_task_starts_in_the_issues_own_checkout() {
    let (mut window, server) = launch("github");
    window.update(|app, tx| crate::start::quick_start(app, issue("ada/site#12"), tx));
    let args = server.got("send_msg");
    assert_eq!(args["cwd"], window.state.store.projects[1].path.as_str());
    assert_eq!((&args["model"], &args["effort"]), (&json!("sonnet"), &json!("high")));
    assert_eq!(args["issueIds"], json!(["ada/site#12"]));
    assert_eq!(server.times("clone_github_repo"), 0);
}

#[test]
fn every_machine_up_without_a_checkout_offers_a_clone() {
    use ui_base::servers::fixture::server;
    let mut app = App::bare();
    app.machines.servers.list = vec![
        server("vps", json!({})),
        server("off", json!({ "status": "disconnected" })),
        server("task", json!({ "cloud": true })),
    ];
    let at = |path: &str| {
        let mut p = ui_base::store::fixture::project(path);
        p.remote = Some("github.com/ada/engine".into());
        p
    };
    let offered = |app: &App| {
        let m = crate::start::machines_for(app, &issue("ada/engine#7")).unwrap();
        (m.places.into_iter().map(|p| p.path).collect::<Vec<_>>(), m.initial)
    };
    app.store.projects = vec![at("dray://off/engine"), at("dray://task/engine")];
    let (places, initial) = offered(&app);
    assert_eq!(
        places,
        ["dray://off/engine", "/~/dray/engine", "dray://vps/~/dray/engine"]
    );
    assert_eq!(initial, "dray://off/engine");
    app.store.projects.remove(0);
    assert_eq!(offered(&app).1, "/~/dray/engine");
}

#[test]
fn a_task_starts_on_the_machine_picked() {
    use ui_base::servers::fixture::server as machine;
    let (mut window, server) = launch("github");
    let told = Arc::<Mutex<Vec<(String, String, Value)>>>::default();
    let log = told.clone();
    window.update(|app, tx| {
        app.machines.servers.list = vec![machine("vps", json!({}))];
        app.answer_elsewhere(move |on, cmd, args| {
            log.lock().unwrap().push((on.into(), cmd.into(), args.clone()));
            Ok(match cmd {
                "clone_github_repo" => json!([
                    { "path": "/root/dray/site", "name": "site", "remote": "github.com/ada/site", "lastSelected": "" },
                ]),
                "list_models" => json!([]),
                _ => json!({}),
            })
        });
        app.prefs.set(crate::start::LAST_MODE, "task");
        app.act(Action::OpenIssue(issue("ada/site#12")), tx);
        let pick = Action::PickStartMachine("dray://vps/~/dray/site".into());
        app.act(pick, tx);
        crate::start::submit(app, issue("ada/site#12"), None, tx);
    });
    let told = told.lock().unwrap();
    let sent = |cmd: &str| {
        let call = told.iter().find(|(_, c, _)| c == cmd).expect("a call");
        (call.0.clone(), call.2.clone())
    };
    let (on, args) = sent("clone_github_repo");
    assert_eq!((on.as_str(), &args["slug"]), ("vps", &json!("ada/site")));
    let (on, args) = sent("send_msg");
    assert_eq!((on.as_str(), &args["cwd"]), ("vps", &json!("/root/dray/site")));
    assert_eq!(server.times("send_msg"), 0);
}

#[test]
fn a_picked_machine_that_drops_hands_the_models_back() {
    use ui_base::servers::fixture::server as machine;
    let (mut window, server) = launch("github");
    window.update(|app, tx| {
        app.machines.servers.list = vec![machine("vps", json!({}))];
        app.answer_elsewhere(|_, _, _| Ok(json!([])));
        app.act(Action::OpenIssue(issue("ada/site#12")), tx);
        app.act(Action::PickStartMachine("dray://vps/~/dray/site".into()), tx);
    });
    let on = |w: &Runtime<App>| crate::start::start(&w.state).composer.server.clone();
    assert_eq!(on(&window), "vps");
    let reads = server.times("list_models");
    let down = json!([ui_base::servers::fixture::server_json(
        "vps",
        json!({ "status": "disconnected" })
    )]);
    window.update(|app, tx| app.server_event("servers_changed", down, tx));
    assert_eq!(on(&window), "local");
    assert_eq!(server.times("list_models"), reads + 1);
}

#[test]
fn an_issue_goes_to_the_bots_own_server() {
    let (mut window, server) = launch("github");
    let told = Arc::<Mutex<Vec<(String, String)>>>::default();
    let log = told.clone();
    window.update(|app, _| {
        app.answer_elsewhere(move |on, cmd, _| {
            log.lock().unwrap().push((on.into(), cmd.into()));
            Ok(Value::Null)
        });
        let far =
            json!([{ "id": "far", "name": "Far", "path": "dray://vps/root/.dray/bots/far", "created": "2025-12-01T09:00:00Z" }]);
        let remote = ui_base::store::servers::Remote::default();
        app.store.set_remotes([("vps".into(), remote)].into());
        app.store.land_bots_of("vps", far);
        crate::start::quick_send(app, issue("ada/site#12"), "far");
    });
    assert!(
        told.lock()
            .unwrap()
            .contains(&("vps".into(), "send_issue_to_bot".into()))
    );
    assert_eq!(server.times("send_issue_to_bot"), 0);
}

#[test]
fn one_with_no_checkout_is_cloned_first() {
    let (mut window, server) = launch("github");
    window.update(|app, tx| crate::start::quick_start(app, issue("ada/engine#7"), tx));
    assert_eq!(server.got("clone_github_repo")["slug"], "ada/engine");
    assert_eq!(server.got("send_msg")["cwd"], "/home/ada/dray/engine");
}

#[test]
fn a_clone_that_fails_starts_nothing_and_says_why() {
    let (mut window, server) = launch("github");
    server.refuse("clone_github_repo");
    window.update(|app, tx| crate::start::quick_start(app, issue("ada/engine#7"), tx));
    let act = crate::start::act_of(&window.state, "ada/engine#7", crate::start::Button::Task);
    let why = "Could not clone ada/engine into ~/dray: git said no";
    assert_eq!(act, Some(&crate::start::Act::Failed(why.into())));
    assert_eq!(server.times("send_msg"), 0);
}

#[test]
fn the_note_goes_with_the_issue() {
    let (mut window, server) = launch("github");
    for key in [Key::Down, Key::Down, Key::Down, Key::Enter] {
        press(&mut window, key);
    }
    assert_eq!(picked(&window), Some("ada/site#12"));
    click(&mut window, "issue/note");
    types(&mut window, "keep it small");
    chord(&mut window, Key::Enter, command());
    assert_eq!(server.got("send_issue_to_bot")["note"], "keep it small");
    assert!(says(&window, "Sent to Developer."));

    click(&mut window, "issue/mode/1");
    click(&mut window, "issue/note");
    types(&mut window, "and fast");
    chord(&mut window, Key::Enter, command());
    let prompt = server.got("send_msg")["prompt"].as_str().unwrap().to_string();
    assert!(prompt.starts_with("#ada/site#12 "), "{prompt}");
    assert!(prompt.ends_with("\n\nand fast"), "{prompt}");
}

#[test]
fn a_linear_issue_waits_for_a_project() {
    let (mut window, server) = launch_with("linear", |app| app.prefs.set("dray.prStartMode", "task"));
    click(&mut window, DRA_168);
    click(&mut window, "issue/note");
    chord(&mut window, Key::Enter, command());
    assert_eq!(server.times("send_msg"), 0);
    click(&mut window, "issues/composer/project");
    click(&mut window, "issues/composer/project/0");
    click(&mut window, "issue/send");
    assert_eq!(
        server.got("send_msg")["cwd"],
        window.state.store.projects[0].path.as_str()
    );
}

#[test]
fn a_start_lost_with_the_link_is_tried_under_its_own_id() {
    let (mut window, server) = launch("github");
    let start = |w: &mut Runtime<App>| {
        w.update(|app, tx| crate::start::quick_start(app, issue("ada/site#12"), tx));
        server.got("send_msg")["sessionId"].clone()
    };
    server.refuse("send_msg");
    let refused = start(&mut window);
    let lost = start(&mut window);
    assert_ne!(refused, lost, "a refusal is an answer");
    assert_eq!(server.times("get_session_by_id"), 0);
    window.update(|app, _| Issues.connected(app));
    assert_eq!(start(&mut window), lost);
    assert_eq!(server.got("get_session_by_id")["sessionId"], lost);
}

#[test]
fn the_box_is_empty_each_time_the_pane_opens() {
    let (mut window, server) = launch("linear");
    server.refuse("send_issue_to_bot");
    click(&mut window, DRA_168);
    click(&mut window, "issue/note");
    types(&mut window, "keep it small");
    chord(&mut window, Key::Enter, command());
    let composer = |w: &Runtime<App>| {
        let held = &crate::start::start(&w.state).composer;
        (held.note.text.clone(), held.said.is_some())
    };
    assert_eq!(composer(&window), ("keep it small".into(), true));
    assert_eq!(window.state.prefs.str("dray.prStartBot"), Some("bot"));
    window.update(|app, tx| app.act(Action::Panel(None), tx));
    window.frame(0.0);
    click(&mut window, DRA_168);
    assert_eq!(composer(&window), (String::new(), false));

    click(&mut window, "issue/note");
    types(&mut window, "x");
    for page in [Page::NewTask, Page::Issues] {
        window.update(|app, tx| app.act(Action::Go(page), tx));
        window.frame(0.0);
        window.frame(0.0);
    }
    assert_eq!(picked(&window), Some("DRA-168"));
    assert_eq!(composer(&window), (String::new(), false));
    assert!(crate::start::start(&window.state).composer.picks.is_some());
}

#[test]
fn the_list_comes_back_where_it_was() {
    let (mut window, _) = launch_with("linear", |app| app.prefs.set("test.short", true));
    window.update(|_, tx| tx.scroll_to_y("issues/list", 90.0));
    window.frame(0.0);
    assert_eq!(window.scroll_offset_f64("issues/list"), Some((0.0, 90.0)));
    for page in [Page::NewTask, Page::Issues] {
        window.update(|app, tx| app.act(Action::Go(page), tx));
        window.frame(0.0);
        window.frame(0.0);
    }
    assert_eq!(window.scroll_offset_f64("issues/list"), Some((0.0, 90.0)));
}

#[test]
fn a_row_opens_by_key_whatever_is_held() {
    let (mut window, _) = launch("linear");
    press(&mut window, Key::Down);
    chord(&mut window, Key::Enter, command());
    assert_eq!(picked(&window), Some("DRA-173"));
}

#[test]
fn a_menu_opens_from_its_button_with_the_down_arrow() {
    let (mut window, _) = launch("linear");
    window.update(|_, tx| tx.focus("issues/filter", true));
    press(&mut window, Key::Down);
    assert!(window.state.menu.is_some());
    assert_eq!(cursor(&window), None, "the list kept still");
}

#[test]
fn keys_are_still_where_the_list_is_not_drawn() {
    let (mut window, _) = launch("linear");
    click(&mut window, DRA_168);
    window.update(|app, tx| app.act(Action::Panel(None), tx));
    window.update(|_, tx| tx.blur());
    window.update(|app, _| {
        let all: Value = serde_json::from_str(include_str!("../fixtures/issues.json")).unwrap();
        app.answer_with(COMMANDS, move |_, _| Ok(all["integrations"]["signedOut"].clone()));
        ui_issues::read_trackers(app);
    });
    window.frame(0.0);
    assert!(says(&window, "GitHub is signed out."));
    press(&mut window, Key::Enter);
    assert_eq!(picked(&window), None);
}

#[test]
fn folds_go_with_the_groups() {
    let (mut window, _) = launch("linear");
    let head = "issues/list/head/Open/Started";
    click(&mut window, head);
    let rows = |w: &Runtime<App>| {
        w.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(DRA_168))
    };
    assert!(!rows(&window));
    for tracker in ["github", "linear"] {
        window.update(|app, _| ui_issues::set_issue_tracker(app, tracker_of_id(tracker)));
        window.frame(0.0);
    }
    assert!(rows(&window));
}

fn issue(identifier: &str) -> dray_core::issues::IssueRef {
    let tracker = if identifier.contains('#') { "github" } else { "linear" };
    let title = "An issue";
    serde_json::from_value(json!({
        "tracker": tracker, "id": identifier, "identifier": identifier, "title": title, "url": "",
    }))
    .unwrap()
}

#[test]
fn a_pull_request_is_no_issue() {
    assert!(is_pull("https://github.com/monorepo-labs/dray/pull/12"));
    assert!(is_pull("https://gitlab.com/group/sub/app/-/merge_requests/7"));
    assert!(!is_pull("https://github.com/monorepo-labs/dray/issues/12"));
    assert!(!is_pull("https://linear.app/dray/issue/DRA-12"));
    assert!(!is_pull(""));
}
