//! The row and its settings driven with a pointer and keys, and when git is asked.

use std::sync::{Arc, Mutex};

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, Tx, col};
use ui_base::store::Load;
use ui_base::{Action, App, Page, Part, Place, Report, fixture, json};

use crate::Handoff;
use crate::actions::{self, Builtin, Custom, Entry};

/// Hears what the row asks of the others, and holds sends back.
struct Ear;

#[derive(Default)]
struct Heard {
    acts: Vec<Action>,
    held: bool,
}

impl Part for Ear {
    fn id(&self) -> &'static str {
        "ear"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        app.part_mut::<Heard>().acts.push(action.clone());
        true
    }

    fn holds_send(&self, _: Option<&str>, app: &App) -> Option<String> {
        app.part::<Heard>()?.held.then(|| "Updating Codex.".into())
    }
}

type Asked = Arc<Mutex<Vec<String>>>;

/// The fixture's world on a session, its checkout dirty on a branch.
fn on(session: &str) -> (App, Asked) {
    let mut app = App::with_parts(&[&Handoff, &Ear]);
    fixture::world(&mut app);
    let asked = Asked::default();
    let heard = asked.clone();
    app.answer_with(&["work_status"], move |_, args| {
        let cwd = args["cwd"].as_str().unwrap_or_default().to_string();
        heard.lock().unwrap().push(cwd);
        Ok(json!({ "dirty": 2, "branch": "feature", "defaultBranch": "main", "aheadOfBase": 1 }))
    });
    app.nav.page = Page::Task;
    app.nav.session = Some(session.into());
    let all: Vec<_> = app.store.sessions.iter().map(|i| i.session_id.clone()).collect();
    all.iter().for_each(|id| load(&mut app, id, Load::Ready));
    (app, asked)
}

fn load(app: &mut App, session: &str, load: Load) {
    app.store.chats.entry(session.into()).or_default().load = load;
}

fn look(app: &mut App) {
    Handoff.frame(0.0, app, &mut Tx::default());
}

fn count(asked: &Asked) -> usize {
    std::mem::take(&mut *asked.lock().unwrap()).len()
}

fn labels(app: &App, session: &str) -> Vec<String> {
    let offers = crate::status::offers(app, session);
    offers.into_iter().map(|o| o.label).collect()
}

fn status(app: &mut App, session: &str, status: &str) {
    let payload = json!({ "sessionId": session, "status": status });
    app.server_event("session_status", payload, &mut Tx::default());
}

#[test]
fn git_is_read_on_arriving_and_as_a_turn_ends_and_at_no_other_time() {
    let (mut app, asked) = on("idle");
    look(&mut app);
    look(&mut app);
    assert_eq!(count(&asked), 1);
    status(&mut app, "idle", "in_progress");
    look(&mut app);
    assert_eq!(count(&asked), 0);
    status(&mut app, "idle", "completed");
    look(&mut app);
    assert_eq!(count(&asked), 1);
    // Another in the same checkout, and back from a page with none.
    app.nav.session = Some("done".into());
    look(&mut app);
    assert_eq!(count(&asked), 1);
    app.nav.page = Page::NewTask;
    look(&mut app);
    assert_eq!(count(&asked), 0);
    app.nav.page = Page::Task;
    look(&mut app);
    assert_eq!(count(&asked), 1);
}

#[test]
fn a_chat_that_reads_only_once_its_server_is_back_has_git_read_then() {
    let (mut app, asked) = on("idle");
    load(&mut app, "idle", Load::Failed("lost the connection".into()));
    look(&mut app);
    assert_eq!(count(&asked), 0);
    load(&mut app, "idle", Load::Ready);
    look(&mut app);
    look(&mut app);
    assert_eq!(count(&asked), 1);
}

#[test]
fn a_commit_mid_turn_is_read_for_the_session_on_screen_alone() {
    let (mut app, asked) = on("working");
    look(&mut app);
    count(&asked);
    let moved =
        |session: &str| json!({ "sessionId": session, "payload": { "type": "repo_changed", "pullRequest": false } });
    Handoff.event("agent_event", &moved("idle"), &mut app, &mut Tx::default());
    assert_eq!(count(&asked), 0);
    Handoff.event("agent_event", &moved("working"), &mut app, &mut Tx::default());
    assert_eq!(count(&asked), 1);
}

#[test]
fn a_bots_chat_has_no_row_and_no_git() {
    let (mut app, asked) = on("bot-chat");
    look(&mut app);
    assert_eq!(count(&asked), 0);
    assert!(Handoff.draw(Place::Handoff("bot-chat"), &app).is_none());
}

#[test]
fn a_session_offers_what_its_checkout_earns() {
    let (mut app, _) = on("idle");
    assert_eq!(labels(&app, "idle"), ["Run server"]);
    look(&mut app);
    assert_eq!(labels(&app, "idle"), ["Commit", "Create PR", "Run server"]);
    let off = Builtin::ALL.map(|b| Entry::Builtin(b, false));
    actions::save(&mut app, &off);
    assert!(Handoff.draw(Place::Handoff("idle"), &app).is_none());
}

/// Rewrites one key of a session's index entry.
fn set(app: &mut App, id: &str, key: &str, value: &str) {
    let mut item = serde_json::to_value(app.store.session(id)).unwrap();
    item[key] = json!(value);
    app.store.sessions.retain(|s| s.session_id != id);
    app.store.sessions.push(serde_json::from_value(item).unwrap());
}

#[test]
fn an_open_pull_request_takes_the_button_away_and_a_merged_one_gives_it_back() {
    for (state, left) in [
        ("OPEN", &["Commit", "Run server"][..]),
        ("MERGED", &["Commit", "Create PR", "Run server"][..]),
    ] {
        let (mut app, _) = on("idle");
        look(&mut app);
        let mark = json!({ "number": 7, "url": "https://github.com/o/r/pull/7", "headRefName": "feature",
            "isDraft": false, "state": state, "checksState": "CLEAR" });
        app.answers(&[("pr_marks", json!([mark]))]);
        let watch = ui_prs::Watch {
            paths: vec![fixture::DRAY.into()],
            ..Default::default()
        };
        ui_prs::watch(&mut app, watch);
        assert!(ui_prs::marks_in(&app, fixture::DRAY).is_some_and(|marks| marks.len() == 1));
        assert_eq!(labels(&app, "idle"), left, "{state}");
    }
}

#[test]
fn a_scratch_folder_has_no_row_and_a_moved_checkout_is_read_afresh() {
    let (mut app, asked) = on("idle");
    look(&mut app);
    count(&asked);
    set(&mut app, "idle", "cwd", "/home/ada/dray/.claude/worktrees/calm-owl");
    look(&mut app);
    assert_eq!(*asked.lock().unwrap(), ["/home/ada/dray/.claude/worktrees/calm-owl"]);
    count(&asked);
    set(
        &mut app,
        "idle",
        "cwd",
        "/home/ada/.dray/scratch/2026-01-01-compare-hosts-1a2b3c",
    );
    look(&mut app);
    assert_eq!(count(&asked), 0);
    assert!(Handoff.draw(Place::Handoff("idle"), &app).is_none());
}

/// The row at the foot of a window, over where a card would be.
fn over_a_card(app: &App, cx: &mut Cx<App>) -> El {
    cx.web_focus();
    cx.press_on_return();
    cx.no_focus_rescue();
    col()
        .w(400.0)
        .h(200.0)
        .pt(100.0)
        .children(app.draw(Place::Handoff("idle")))
}

fn settings(app: &App, cx: &mut Cx<App>) -> El {
    cx.web_focus();
    cx.press_on_return();
    cx.no_focus_rescue();
    col().w(576.0).children(app.draw(Place::SettingsTab("composer")))
}

fn row(mut app: App) -> Runtime<App> {
    look(&mut app);
    let mut rt = Runtime::new(app, over_a_card, (400.0, 200.0), Env::new(true, 1.0));
    rest(&mut rt, 0.1);
    rt
}

fn rest(rt: &mut Runtime<App>, secs: f64) {
    for _ in 0..(secs * 60.0).ceil() as u32 {
        rt.frame(1.0 / 60.0);
    }
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("no {key}")).rect
}

fn click(rt: &mut Runtime<App>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rest(rt, 0.05);
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    click(rt, x + w / 2.0, y + h / 2.0);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::NONE });
    rest(rt, 0.05);
}

fn acts(rt: &mut Runtime<App>) -> Vec<Action> {
    std::mem::take(&mut rt.state.part_mut::<Heard>().acts)
}

const COMMIT: &str = "handoff/idle/commit";

#[test]
fn the_row_rises_under_the_pointer_after_a_wait_and_sinks_the_same_way() {
    let mut rt = row(on("idle").0);
    let shut = rect(&rt, COMMIT);
    assert_eq!(
        (shut[1], shut[3]),
        (100.0, 28.0),
        "four pixels of it show over the card"
    );
    rt.pointer_move(30.0, 80.0);
    rest(&mut rt, 0.1);
    assert_eq!(rect(&rt, COMMIT)[1], 100.0);
    rest(&mut rt, 0.4);
    assert_eq!(rect(&rt, COMMIT)[1], 72.0);
    // Over the last pixels of it, where the buttons no longer are.
    rt.pointer_move(30.0, 103.0);
    rest(&mut rt, 0.5);
    assert_eq!(rect(&rt, COMMIT)[1], 72.0);
    rt.pointer_move(30.0, 150.0);
    rest(&mut rt, 0.1);
    assert_eq!(rect(&rt, COMMIT)[1], 72.0);
    rest(&mut rt, 0.4);
    assert_eq!(rect(&rt, COMMIT)[1], 100.0);
}

#[test]
fn beside_the_buttons_nothing_opens_it() {
    let mut rt = row(on("idle").0);
    rt.pointer_move(380.0, 90.0);
    rest(&mut rt, 0.5);
    assert_eq!(rect(&rt, COMMIT)[1], 100.0);
}

#[test]
fn a_button_sends_its_prompt_and_is_counted() {
    let mut rt = row(on("idle").0);
    rt.pointer_move(30.0, 90.0);
    rest(&mut rt, 0.5);
    tap(&mut rt, COMMIT);
    let sent = [
        Action::Report(Report::Feature("handoff_commit")),
        Action::SendPrompt("commit your changes".into()),
    ];
    assert_eq!(acts(&mut rt), sent);
}

#[test]
fn a_custom_button_is_counted_without_its_words() {
    let (mut app, _) = on("idle");
    let custom = Custom {
        id: "c1".into(),
        label: "Lint".into(),
        prompt: "  run the linter ".into(),
    };
    actions::save(&mut app, &[Entry::Custom(custom)]);
    let mut rt = row(app);
    rt.pointer_move(30.0, 90.0);
    rest(&mut rt, 0.5);
    tap(&mut rt, "handoff/idle/c1");
    let sent = [
        Action::Report(Report::Feature("handoff_custom")),
        Action::SendPrompt("run the linter".into()),
    ];
    assert_eq!(acts(&mut rt), sent);
}

#[test]
fn focus_opens_it_too_and_enter_sends() {
    let mut rt = row(on("idle").0);
    press(&mut rt, Key::Tab);
    rest(&mut rt, 0.5);
    assert_eq!(rect(&rt, COMMIT)[1], 72.0);
    press(&mut rt, Key::Enter);
    assert!(acts(&mut rt).contains(&Action::SendPrompt("commit your changes".into())));
}

#[test]
fn a_held_send_leaves_the_buttons_drawn_and_dead() {
    let (mut app, _) = on("idle");
    app.part_mut::<Heard>().held = true;
    let mut rt = row(app);
    rt.pointer_move(30.0, 90.0);
    rest(&mut rt, 0.5);
    assert_eq!(rect(&rt, COMMIT)[1], 72.0);
    tap(&mut rt, COMMIT);
    assert!(acts(&mut rt).is_empty());
}

#[test]
fn too_many_buttons_stay_whole_and_inside_the_card() {
    let (mut app, _) = on("idle");
    let long = (0..8).map(|i| {
        Entry::Custom(Custom {
            id: format!("c{i}"),
            label: "Rebase onto main and force-push the branch".into(),
            prompt: "x".into(),
        })
    });
    actions::save(&mut app, &long.collect::<Vec<_>>());
    let rt = row(app);
    assert_eq!(rect(&rt, "handoff/idle/c0")[2], 192.0);
    let [x, _, w, _] = rect(&rt, "zone");
    assert_eq!((x, w), (12.0, 376.0));
}

fn tab(app: App) -> Runtime<App> {
    let mut rt = Runtime::new(app, settings, (576.0, 1200.0), Env::new(true, 1.0));
    rest(&mut rt, 0.1);
    rt
}

fn ids(rt: &Runtime<App>) -> Vec<String> {
    actions::config(&rt.state).iter().map(|e| e.id().to_string()).collect()
}

fn custom(rt: &Runtime<App>) -> Custom {
    let config = actions::config(&rt.state);
    let found = config.into_iter().find_map(|e| match e {
        Entry::Custom(c) => Some(c),
        Entry::Builtin(..) => None,
    });
    found.expect("a button of the reader's own")
}

fn write(rt: &mut Runtime<App>, words: &str) {
    for c in words.chars() {
        press(rt, Key::Text(c.into()));
    }
}

#[test]
fn a_new_button_takes_the_caret_in_its_label_then_its_prompt() {
    let mut rt = tab(on("idle").0);
    tap(&mut rt, "handoff/add");
    rest(&mut rt, 0.1);
    write(&mut rt, "Lint");
    press(&mut rt, Key::Tab);
    write(&mut rt, "a");
    press(&mut rt, Key::Enter);
    write(&mut rt, "b");
    let made = custom(&rt);
    assert_eq!((made.label.as_str(), made.prompt.as_str()), ("Lint", "a\nb"));
    assert_eq!(ids(&rt), ["commit", "pr", "runServer", &made.id]);
    let stored = json!([
        { "kind": "builtin", "id": "commit", "on": true },
        { "kind": "builtin", "id": "pr", "on": true },
        { "kind": "builtin", "id": "runServer", "on": true },
        { "kind": "custom", "id": made.id, "label": "Lint", "prompt": "a\nb" },
    ]);
    assert_eq!(rt.state.prefs.get("ade.handoff"), Some(&stored));
}

#[test]
fn a_long_prompt_stops_growing_and_scrolls() {
    let (mut app, _) = on("idle");
    let long = |lines: usize| {
        Entry::Custom(Custom {
            id: format!("c{lines}"),
            label: "Checks".into(),
            prompt: vec!["check the next thing"; lines].join("\n"),
        })
    };
    actions::save(&mut app, &[long(3), long(20)]);
    let rt = tab(app);
    let tall = |id: &str| rect(&rt, &format!("handoff/prompt/{id}"))[3];
    assert!((60.0..80.0).contains(&tall("c3")));
    assert_eq!(tall("c20"), 128.0);
    let clip = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("scroll") && e.rect[3] == 126.0);
    assert!(clip.is_some(), "the text is inside a viewport, not over the rows below");
}

#[test]
fn removing_one_asks_in_place_first() {
    let mut rt = tab(on("idle").0);
    tap(&mut rt, "handoff/add");
    let id = custom(&rt).id;
    let (bin, ask) = (format!("handoff/remove/{id}"), format!("handoff/ask/{id}"));
    tap(&mut rt, &bin);
    tap(&mut rt, &format!("{ask}/keep"));
    assert_eq!(ids(&rt).len(), 4);
    tap(&mut rt, &bin);
    tap(&mut rt, &format!("{ask}/confirm"));
    assert_eq!(ids(&rt), ["commit", "pr", "runServer"]);
}

#[test]
fn a_switch_or_its_label_turns_a_built_in_off_and_on() {
    let mut rt = tab(on("idle").0);
    let is_on = |rt: &Runtime<App>| actions::config(&rt.state)[0] == Entry::Builtin(Builtin::Commit, true);
    tap(&mut rt, "handoff/on/commit");
    assert!(!is_on(&rt));
    let [x, y, w, h] = rect(&rt, "commit");
    click(&mut rt, x + w / 2.0, y + h / 2.0);
    assert!(is_on(&rt));
}

#[test]
fn dragging_a_row_reorders_the_list() {
    let mut rt = tab(on("idle").0);
    let [x, y, w, h] = rect(&rt, "commit");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x, y + 9.0 * step as f32);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x, y + 90.0);
    rest(&mut rt, 0.1);
    assert_eq!(ids(&rt), ["pr", "runServer", "commit"]);
}

#[test]
fn tab_goes_from_a_grip_to_its_switch_and_the_grips_arrows_move_the_row() {
    let mut rt = tab(on("idle").0);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Down);
    assert_eq!(ids(&rt), ["pr", "commit", "runServer"]);
    let mut rt = tab(on("idle").0);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    assert_eq!(actions::config(&rt.state)[0], Entry::Builtin(Builtin::Commit, false));
}
