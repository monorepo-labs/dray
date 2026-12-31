//! What a pick changes, by hand and by chord, and what an update does.

use std::sync::{Arc, Mutex};

use rune::{El, Key, KeyEvent, Mods, Tx, col, el};
use ui_base::agents::{set_agent_enabled, set_update_channel};
use ui_base::cloud::{Server, ServerStatus};
use ui_base::dray_core::harness::Harness::{self, ClaudeCode, Codex, Fx, Pi};
use ui_base::dray_core::models::{Effort, ModelId};
use ui_base::kit::{At, Input};
use ui_base::rune::{Side, TextEdit};
use ui_base::store::{LOCAL, Load};
use ui_base::{
    Action, App, ModelPick, Page, Part, Place, Reply, Start, Value, draft_key, fixture, json, shortlist, snapshot,
};

use crate::binding::{For, read_start};
use crate::updates::{self, AgentUpdate};
use crate::{Library, Pickers, State, provider, recheck};

/// Stands where a box that starts tasks does, and keeps what it was handed.
struct Around;

#[derive(Default)]
struct Heard {
    start: Option<ModelPick>,
    picked: usize,
    typed: TextEdit,
    /// The composer a menu is up over, which takes its keys.
    menu: Option<Option<String>>,
    /// The agent it takes the pick of, as New bot does.
    takes: Option<Harness>,
    /// The picks it was offered, the chord's own steps aside.
    asked: usize,
}

impl Part for Around {
    fn id(&self) -> &'static str {
        "around"
    }

    fn typing_key(&self, of: Option<&str>, _: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
        let menu = app.part::<Heard>().and_then(|h| h.menu.as_ref());
        menu.is_some_and(|over| over.as_deref() == of)
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let heard = app.part_mut::<Heard>();
        match action {
            Action::PickStartModel(pick) => heard.start = Some(pick.clone()),
            Action::Picked => heard.picked += 1,
            Action::PickAgent { harness, step } => {
                heard.asked += usize::from(!step);
                return heard.takes == Some(*harness);
            }
            _ => return false,
        }
        true
    }
}

type Asked = Arc<Mutex<Vec<(String, Value)>>>;

const CMDS: &[&str] = &[
    "list_models",
    "refresh_models",
    "agent_availability",
    "recheck_agent",
    "set_fx_provider",
    "check_agent_updates",
    "update_agent",
    "set_auto_update_agents",
    "set_dray_beta",
];

fn row(id: &str, provider: &str, efforts: &[&str], fast: bool) -> Value {
    let label = id.rsplit('/').next();
    json!({
        "id": id, "label": label, "arg": id, "provider": provider, "efforts": efforts,
        "defaultEffort": efforts.contains(&"high").then_some("high"),
        "supportsFast": fast, "acceptsImages": true,
    })
}

const ALL: [&str; 3] = ["low", "medium", "high"];

/// What a server with every agent bar OpenCode answers.
fn usual(cmd: &str, args: &Value) -> Reply {
    Ok(match (cmd, args["harness"].as_str()) {
        ("list_models", Some("claude_code")) => json!([
            row("opus", "", &ALL, true),
            row("sonnet", "", &ALL, false),
            row("haiku", "", &[], false),
        ]),
        ("list_models", Some("pi")) => json!([row("xai/grok", "xai", &ALL, false)]),
        ("list_models", Some("fx")) => json!([row("a/one", "gateway", &ALL, false)]),
        ("list_models", _) => json!([row("sol", "", &ALL, true)]),
        ("agent_availability", _) => ["claude_code", "codex", "pi", "fx", "opencode"]
            .map(|id| json!({ "harness": id, "available": id != "opencode", "label": id }))
            .into(),
        ("check_agent_updates", _) => json!([]),
        _ => Value::Null,
    })
}

/// The new-task page, or `session`, on Claude Code's Opus.
fn app(session: Option<&str>, with: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static) -> (App, Asked) {
    let mut app = App::with_parts(&[&Around, &Pickers]);
    let asked = Asked::default();
    let heard = asked.clone();
    app.answer_with(CMDS, move |cmd, args| {
        heard.lock().unwrap().push((cmd.into(), args.clone()));
        with(cmd, args)
    });
    fixture::world(&mut app);
    app.nav.session = session.map(String::from);
    app.nav.page = if session.is_some() { Page::Task } else { Page::NewTask };
    if let Some(id) = session {
        app.store.open(id).load = Load::Ready;
    }
    app.chats(|store| store.read_agents("local"));
    app.chats(|store| {
        store.set_harness(ClaudeCode);
        store.load_models();
        store.set_model(ModelId::new("opus"), None);
    });
    frame(&mut app, 0.0);
    app.part_mut::<Heard>().picked = 0;
    asked.lock().unwrap().clear();
    (app, asked)
}

fn frame(app: &mut App, clock: f64) -> bool {
    Pickers.frame(clock, app, &mut Tx::default())
}

fn calls(asked: &Asked, cmd: &str) -> Vec<Value> {
    let asked = asked.lock().unwrap();
    asked.iter().filter(|(c, _)| c == cmd).map(|(_, a)| a.clone()).collect()
}

fn letter(c: &str) -> KeyEvent {
    let mods = Mods {
        ctrl: cfg!(not(target_os = "macos")),
        cmd: cfg!(target_os = "macos"),
        shift: true,
        ..Mods::NONE
    };
    KeyEvent {
        key: Key::Text(c.into()),
        mods,
    }
}

fn press(app: &mut App, key: &KeyEvent) -> bool {
    let mut tx = Tx::default();
    Pickers.key(key, app, &mut tx)
}

fn back_tab() -> KeyEvent {
    let mods = Mods {
        shift: true,
        ..Mods::NONE
    };
    KeyEvent { key: Key::Tab, mods }
}

fn on(app: &App) -> (Harness, &str, Option<Effort>) {
    let c = &app.store.controls;
    (c.harness, c.model.as_str(), app.store.effort())
}

/// Models of an agent, switched on in its shortlist.
fn star(app: &mut App, harness: Harness, ids: &[&str]) {
    let held = shortlist::stars(app, harness);
    for id in ids.iter().map(|id| ModelId::new(*id)).filter(|id| !held.contains(id)) {
        shortlist::toggle_star(app, harness, &id);
    }
}

#[test]
fn shift_tab_steps_through_the_shortlist_alone() {
    let (mut app, _) = app(None, usual);
    for id in shortlist::stars(&app, ClaudeCode) {
        shortlist::toggle_star(&mut app, ClaudeCode, &id);
    }
    star(&mut app, ClaudeCode, &["opus", "haiku"]);
    assert!(press(&mut app, &back_tab()));
    assert_eq!(on(&app), (ClaudeCode, "haiku", None));
    assert!(press(&mut app, &back_tab()));
    assert_eq!(on(&app).1, "opus", "it wraps, and never lands on one that isn't drawn");
    assert_eq!(app.part::<Heard>().unwrap().picked, 2);
    app.part_mut::<Heard>().menu = Some(None);
    assert!(press(&mut app, &back_tab()));
    assert_eq!(on(&app).1, "opus", "the `#` menu shares the chord, and has it first");
    app.part_mut::<Start>().draft = Some("d1".into());
    app.part_mut::<Heard>().menu = Some(Some(draft_key("d1")));
    assert!(press(&mut app, &back_tab()));
    assert_eq!(on(&app).1, "opus", "a draft's menu too");
}

fn focus(rt: &rune::Runtime<App>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused)?.key
}

/// Rune walks focus on ⇧Tab, which must not take the chord from the box.
#[test]
fn shift_tab_reaches_the_picker_from_a_focused_box() {
    let (mut app, _) = app(None, usual);
    star(&mut app, ClaudeCode, &["opus", "haiku"]);
    app.stage((600.0, 300.0), |app| {
        let typed = &app.part::<Heard>().expect("a box").typed;
        let field = Input::new("box", typed, "Say").build(app.look(), |f| {
            f.on_edit(|app: &mut App| &mut app.part_mut::<Heard>().typed)
        });
        let bar = app.draw(Place::ComposerModel(None)).expect("a picker");
        col().w_full().h_full().child(field).child(bar).child(el().h(1.0))
    });
    let mut rt = snapshot::headless(app);
    for i in 0..3 {
        rt.frame(f64::from(i) / 60.0);
    }
    rt.pointer_down(100.0, 10.0);
    rt.pointer_up(100.0, 10.0);
    rt.frame(0.1);
    let before = focus(&rt);
    assert!(before.is_some());
    let was = rt.state.store.controls.model.clone();
    rt.key(back_tab());
    rt.frame(0.2);
    assert_ne!(rt.state.store.controls.model, was);
    assert_eq!(focus(&rt), before, "and focus stays put");
}

#[test]
fn the_effort_chord_wraps_and_never_lands_on_low() {
    let (mut app, _) = app(None, usual);
    let mut seen = Vec::new();
    for _ in 0..3 {
        assert!(press(&mut app, &letter("e")));
        seen.push(on(&app).2.unwrap());
    }
    assert_eq!(seen, [Effort::Medium, Effort::High, Effort::Medium]);
    app.chats(|store| store.set_model(ModelId::new("opus"), Some(Effort::Low)));
    press(&mut app, &letter("e"));
    assert_eq!(on(&app).2, Some(Effort::Medium), "and steps off it");
    app.chats(|store| store.set_model(ModelId::new("haiku"), None));
    assert!(
        press(&mut app, &letter("e")),
        "a model with none leaves the chord taken"
    );
    assert_eq!(on(&app), (ClaudeCode, "haiku", None));
}

#[test]
fn the_agent_chord_steps_past_one_switched_off_and_stays_off_other_pages() {
    let (mut app, _) = app(None, usual);
    set_agent_enabled(&mut app, Codex, false);
    assert!(press(&mut app, &letter("a")));
    assert_eq!(on(&app).0, Pi);
    app.nav.page = Page::Issues;
    assert!(!press(&mut app, &letter("a")));
    assert_eq!(on(&app).0, Pi);
}

#[test]
fn the_fast_chord_answers_only_where_there_is_a_fast_mode() {
    let (mut app, _) = app(None, usual);
    assert!(press(&mut app, &letter("f")));
    assert!(app.store.fast());
    app.chats(|store| store.set_model(ModelId::new("sonnet"), None));
    assert!(!press(&mut app, &letter("f")));
    assert!(
        app.store.fast_picked() && !app.store.fast(),
        "the pick outlives the model"
    );
    app.chats(|store| store.set_model(ModelId::new("opus"), None));
    app.nav.page = Page::Issues;
    assert!(!press(&mut app, &letter("f")), "the issues page's search has it");
}

/// Claude Code takes a model mid-turn and no effort; Codex takes nothing.
#[test]
fn a_turn_locks_what_its_agent_cannot_take() {
    let (mut app, _) = app(Some("working"), usual);
    app.chats(|_| ());
    assert!(!press(&mut app, &letter("e")));
    assert!(!press(&mut app, &letter("a")));
    star(&mut app, ClaudeCode, &["opus", "sonnet"]);
    let was = on(&app).1.to_string();
    assert!(press(&mut app, &back_tab()));
    assert_ne!(on(&app).1, was);
    app.chats(|store| store.set_harness(Codex));
    assert!(!press(&mut app, &back_tab()));
}

#[test]
fn a_lock_shuts_a_menu_already_open_for_good() {
    let (mut app, _) = app(Some("working"), usual);
    app.chats(|store| store.set_harness(Codex));
    for id in ["composer/model", "composer/stance"] {
        app.open_menu(id, At::Key(id.into(), Side::Bottom));
        assert!(frame(&mut app, 0.0));
        assert!(app.menu.is_none(), "{id}");
    }
    app.open_menu("bot-form/model", At::Key("x".into(), Side::Bottom));
    frame(&mut app, 0.0);
    assert!(app.menu.is_some(), "somebody else's stays");
}

#[test]
fn a_new_task_leaves_an_agent_switched_off() {
    let (mut app, _) = app(None, usual);
    set_agent_enabled(&mut app, ClaudeCode, false);
    frame(&mut app, 0.0);
    assert_eq!(on(&app).0, Codex);
    assert_eq!(app.part::<Heard>().unwrap().picked, 1);

    let (mut app, _) = self::app(Some("done"), usual);
    set_agent_enabled(&mut app, ClaudeCode, false);
    frame(&mut app, 0.0);
    assert_eq!(on(&app).0, ClaudeCode, "a task already on it keeps it");
}

#[test]
fn a_list_new_on_hand_is_given_its_stars_once() {
    let (mut app, _) = app(None, usual);
    app.chats(|store| store.set_harness(Pi));
    app.chats(|store| store.load_models());
    let seeded = shortlist::stars(&app, ClaudeCode);
    assert!(!seeded.is_empty(), "Claude Code's own were given at the start");
    for id in &seeded {
        shortlist::toggle_star(&mut app, ClaudeCode, id);
    }
    app.chats(|store| store.set_harness(ClaudeCode));
    let others = ["codex", "pi", "omp", "fx", "grok", "opencode", "antigravity"];
    app.prefs.set("ade.disabledAgents", json!(others));
    let heard = app.part_mut::<Heard>();
    (heard.takes, heard.asked) = (Some(ClaudeCode), 0);
    assert!(press(&mut app, &letter("a")));
    assert_eq!(app.part::<Heard>().unwrap().asked, 0, "the only one is no move");
    app.part_mut::<Heard>().takes = Some(Codex);
    frame(&mut app, 0.0);
    assert!(
        shortlist::stars(&app, ClaudeCode).is_empty(),
        "taken off by hand, they stay off"
    );
}

/// A server slow to move fx: answers only what the test lets through.
#[test]
fn fx_switches_go_one_at_a_time_and_end_on_the_last_pressed() {
    let (mut app, asked) = app(None, |cmd, args| match cmd {
        "set_fx_provider" => snapshot::WAITING,
        _ => usual(cmd, args),
    });
    app.chats(|store| store.set_harness(Fx));
    app.chats(|store| store.load_models());
    let mut tx = Tx::default();
    provider::pick(&mut app, &For::Composer, "codex", &mut tx);
    provider::pick(&mut app, &For::Composer, "grok", &mut tx);
    let sent = calls(&asked, "set_fx_provider");
    assert_eq!(sent, [json!({ "provider": "codex" })], "the second waits for the first");
    assert_eq!(provider::pending(&app, &For::Composer), Some("grok"));
    assert_eq!(
        provider::pending(&app, &For::Bot(LOCAL.into(), Vec::new())),
        None,
        "the other picker's isn't moving"
    );
    frame(&mut app, 0.1);
    assert!(!provider::blanked(&app, &For::Composer));
    assert!(frame(&mut app, 0.3), "the last provider's rows go once it is slow");
    assert!(provider::blanked(&app, &For::Composer));
}

#[test]
fn an_fx_switch_ends_with_the_new_providers_list_or_its_refusal() {
    let on = Arc::new(Mutex::new("gateway".to_string()));
    let (mut app, asked) = app(None, move |cmd, args| match (cmd, args["harness"].as_str()) {
        ("set_fx_provider", _) => {
            let to = args["provider"].as_str().unwrap();
            if to == "grok" {
                return Err(json!("not signed in"));
            }
            *on.lock().unwrap() = to.into();
            Ok(Value::Null)
        }
        ("list_models", Some("fx")) => {
            let provider = on.lock().unwrap().clone();
            Ok(json!([row(&format!("{provider}/one"), &provider, &ALL, false)]))
        }
        _ => usual(cmd, args),
    });
    app.chats(|store| store.set_harness(Fx));
    app.chats(|store| store.load_models());
    provider::pick(&mut app, &For::Composer, "codex", &mut Tx::default());
    frame(&mut app, 0.0);
    assert_eq!(provider::pending(&app, &For::Composer), None);
    assert_eq!(app.store.models()[0].provider, "codex");
    provider::pick(&mut app, &For::Composer, "grok", &mut Tx::default());
    assert_eq!(calls(&asked, "set_fx_provider").len(), 2);
    assert_eq!(provider::pending(&app, &For::Composer), None, "the thumb goes back");
    assert_eq!(app.store.models()[0].provider, "codex");
}

fn start(harness: Harness, model: &str) -> ModelPick {
    let model = ModelId::new(model);
    ModelPick {
        harness,
        model,
        effort: None,
        fast: true,
    }
}

#[test]
fn a_late_read_of_a_start_box_is_of_the_agent_it_is_on() {
    let (mut app, asked) = app(None, usual);
    read_start(&mut app, LOCAL, Fx);
    read_start(&mut app, LOCAL, ClaudeCode);
    For::Start(start(Fx, "gateway/one"), LOCAL.into()).reload(&mut app);
    let last = calls(&asked, "list_models").pop();
    assert_eq!(last, Some(json!({ "harness": "claude_code" })));
}

#[test]
fn a_start_box_takes_the_model_last_used_with_an_agent() {
    let (mut app, asked) = app(None, usual);
    app.prefs.set(
        "ade.composerPrefs",
        json!({ "modelByHarness": { "pi": "xai/grok" }, "effortByModel": { "xai/grok": "medium" } }),
    );
    let of = For::Start(start(ClaudeCode, "opus"), LOCAL.into());
    let mut tx = Tx::default();
    of.set_harness(&mut app, Pi, &mut tx);
    let heard = |app: &App| app.part::<Heard>().unwrap().start.clone().unwrap();
    let picked = heard(&app);
    assert_eq!((picked.harness, picked.model.as_str()), (Pi, "xai/grok"));
    assert_eq!((picked.effort, picked.fast), (Some(Effort::Medium), true));
    of.set_harness(&mut app, Codex, &mut tx);
    assert!(!heard(&app).model.is_unset(), "one never used is on its own default");
    of.set_model(&mut app, ModelId::new("sonnet"), None, &mut tx);
    assert_eq!(
        (heard(&app).model.as_str(), heard(&app).harness),
        ("sonnet", ClaudeCode)
    );
    of.set_fast(&mut app, false, &mut tx);
    assert!(!heard(&app).fast);
    assert_eq!(
        on(&app),
        (ClaudeCode, "opus", Some(Effort::High)),
        "the composer's is left alone"
    );
    assert_eq!(app.part::<Heard>().unwrap().picked, 0);

    read_start(&mut app, LOCAL, Pi);
    let asks = calls(&asked, "list_models");
    assert_eq!(asks.last(), Some(&json!({ "harness": "pi" })));
    let bound = crate::Binding::of(&app, &For::Start(start(Pi, "xai/grok"), LOCAL.into()));
    assert_eq!((bound.models.len(), bound.loading), (1, false));
    let bound = crate::Binding::of(&app, &For::Start(start(Codex, "sol"), LOCAL.into()));
    assert_eq!(
        (bound.models.len(), bound.loading),
        (0, true),
        "another agent's says nothing of it"
    );
}

#[test]
fn a_missing_agent_is_looked_for_at_most_every_fifteen_seconds() {
    let (mut app, asked) = app(None, usual);
    Pickers.focus(true, &mut app, &mut Tx::default());
    assert_eq!(calls(&asked, "recheck_agent"), [json!({ "harness": "opencode" })]);
    assert_eq!(calls(&asked, "agent_availability").len(), 1, "read again after");
    recheck::everywhere(&mut app);
    assert_eq!(calls(&asked, "recheck_agent").len(), 1);
}

#[test]
fn opening_the_menu_of_an_agent_that_lists_nothing_asks_it_again() {
    let (mut app, asked) = app(None, usual);
    crate::model::open(&mut app, &For::Composer);
    assert!(app.menu("composer/model").is_some());
    assert_eq!(calls(&asked, "recheck_agent").len(), 1);
    assert!(
        calls(&asked, "refresh_models").is_empty(),
        "only an added agent signs in out of sight"
    );
}

#[test]
fn the_shortlist_gives_way_to_the_picker_it_came_from() {
    let (mut app, _) = app(None, usual);
    app.part_mut::<State>().library = Some(Library::new("composer/model"));
    app.stage((900.0, 600.0), |app| {
        let bar = app.draw(Place::ComposerModel(None)).expect("a picker");
        col().w_full().h_full().child(bar)
    });
    let mut rt = snapshot::headless(app);
    rt.frame(0.0);
    rt.frame(0.1);
    let mods = Mods::NONE;
    rt.key(KeyEvent { key: Key::Escape, mods });
    rt.frame(0.2);
    assert!(rt.state.part::<State>().unwrap().library.is_none());
    assert!(rt.state.menu("composer/model").is_some());
}

fn behind(harness: Harness, latest: &str) -> AgentUpdate {
    AgentUpdate {
        harness,
        label: harness.label().into(),
        latest: latest.into(),
    }
}

fn wire(harness: &str, latest: &str) -> Value {
    json!({ "harness": harness, "label": harness, "current": "1", "latest": latest })
}

#[test]
fn an_update_ends_done_and_brings_the_models_again() {
    let (mut app, asked) = app(None, usual);
    app.part_mut::<State>().updates.known = vec![behind(ClaudeCode, "2")];
    updates::update(&mut app, ClaudeCode);
    let held = &app.part::<State>().unwrap().updates;
    assert_eq!((held.running, held.done), (None, Some(ClaudeCode)));
    assert!(held.known.is_empty() && held.failed.is_empty());
    assert_eq!(calls(&asked, "refresh_models").len(), 1);
    assert_eq!(calls(&asked, "check_agent_updates").len(), 1);
}

#[test]
fn an_update_that_moves_nothing_reads_as_a_failure_and_is_tried_once() {
    let (mut app, asked) = app(None, |cmd, args| match cmd {
        "update_agent" => Ok(wire("claude_code", "2")),
        "check_agent_updates" => Ok(json!([{ "harness": "claude_code", "update": wire("claude_code", "2") }])),
        _ => usual(cmd, args),
    });
    app.prefs.set("ade.autoUpdateAgents", true);
    app.part_mut::<State>().updates.known = vec![behind(ClaudeCode, "2")];
    for i in 0..4 {
        frame(&mut app, f64::from(i));
    }
    assert_eq!(calls(&asked, "update_agent").len(), 1);
    let held = &app.part::<State>().unwrap().updates;
    assert_eq!(held.failed[&ClaudeCode], "the version did not change");
    assert_eq!((held.done, held.known.len()), (None, 1));
}

#[test]
fn a_check_begun_before_an_update_is_dropped() {
    let (mut app, _) = app(None, |cmd, args| match cmd {
        "update_agent" => snapshot::WAITING,
        "check_agent_updates" => Ok(json!([{ "harness": "codex", "update": wire("codex", "3") }])),
        _ => usual(cmd, args),
    });
    updates::update(&mut app, ClaudeCode);
    updates::check(&mut app);
    assert!(app.part::<State>().unwrap().updates.known.is_empty());
}

#[test]
fn a_send_waits_while_its_agents_files_are_written_over() {
    let (mut app, _) = app(None, usual);
    app.part_mut::<State>().updates.running = Some(ClaudeCode);
    assert_eq!(Pickers.holds_send(None, &app), None, "it installs beside itself");
    app.chats(|store| store.set_harness(Pi));
    assert_eq!(Pickers.holds_send(None, &app), None, "another agent's update");
    app.part_mut::<State>().updates.running = Some(Pi);
    let why = Pickers.holds_send(None, &app);
    assert_eq!(why.as_deref(), Some("Updating pi. Send once it finishes."));
}

#[test]
fn the_update_chord_answers_only_beside_its_button() {
    let (mut app, asked) = app(None, usual);
    app.prefs.set("ade.autoUpdateAgents", false);
    assert!(!updates::pressed(&mut app), "nothing is behind");
    app.part_mut::<State>().updates.known = vec![behind(ClaudeCode, "2")];
    app.nav.page = Page::Task;
    assert!(!updates::pressed(&mut app));
    app.nav.page = Page::NewTask;
    app.part_mut::<State>().updates.running = Some(Codex);
    assert!(!updates::pressed(&mut app), "one at a time");
    app.part_mut::<State>().updates.running = None;
    assert!(updates::pressed(&mut app));
    assert_eq!(calls(&asked, "update_agent").len(), 1);
}

#[test]
fn an_agent_with_one_stance_has_no_stance_picker() {
    let (mut app, _) = app(None, usual);
    assert!(app.draw(Place::ComposerStance(None)).is_some());
    app.chats(|store| store.set_harness(Pi));
    assert!(app.draw(Place::ComposerStance(None)).is_none());
}

#[test]
fn a_start_box_lists_what_its_own_machine_runs() {
    let mut app = App::with_parts(&[&Pickers]);
    app.answer_elsewhere(|server, _, _| Ok(json!([{ "id": server, "label": server }])));
    read_start(&mut app, "box", Pi);
    let there = For::Start(start(Pi, "x"), "box".into());
    let bound = crate::Binding::of(&app, &there);
    assert_eq!((bound.server.as_str(), bound.loading), ("box", false));
    let here = For::Start(start(Pi, "x"), LOCAL.into());
    let bound = crate::Binding::of(&app, &here);
    assert_eq!((bound.models.len(), bound.loading), (0, true));
}

/// The new task's picker in a window, its menu opened by the mouse.
fn picking() -> rune::Runtime<App> {
    let (mut app, _) = app(None, usual);
    app.stage((900.0, 600.0), |app| {
        let bar = app.draw(Place::ComposerModel(None)).expect("a picker");
        col().w_full().h_full().child(bar)
    });
    let mut rt = snapshot::headless(app);
    rt.frame(0.0);
    click(&mut rt, "composer/model");
    rt
}

fn click(rt: &mut rune::Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..3 {
        rt.frame(0.1);
    }
}

fn tap(rt: &mut rune::Runtime<App>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::NONE });
    rt.frame(0.1);
}

#[test]
fn the_arrows_walk_the_models_after_an_agent_is_pressed() {
    let mut rt = picking();
    click(&mut rt, "composer/model/agent/codex");
    assert_eq!(on(&rt.state).0, Codex);
    tap(&mut rt, Key::Down);
    assert_eq!(on(&rt.state).0, Codex, "the marks are the mouse's");
    let lit = focus(&rt).expect("a row");
    assert!(lit.starts_with("composer/model/menu/"), "{lit}");
}

#[test]
fn only_new_bots_picker_marks_an_agent_signed_out() {
    fn shown(app: &App, place: Place) -> El {
        col().w_full().h_full().child(app.draw(place).expect("a picker"))
    }
    let bots: fn(&App) -> El = |app| shown(app, Place::ModelPicker(LOCAL, &[Codex, Harness::OpenCode]));
    let composers: fn(&App) -> El = |app| shown(app, Place::ComposerModel(None));
    let names = |bot: bool| {
        let (mut app, _) = app(None, usual);
        let id = if bot { "bot-form/model" } else { "composer/model" };
        app.stage((900.0, 600.0), if bot { bots } else { composers });
        let mut rt = snapshot::headless(app);
        rt.frame(0.0);
        click(&mut rt, id);
        let names = ["claude_code", "codex", "opencode"].map(|agent| {
            let key = format!("{id}/agent/{agent}");
            let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&key));
            e.and_then(|e| e.label).expect("an agent")
        });
        names.join(", ")
    };
    assert_eq!(names(true), "Claude Code, Codex (signed out), OpenCode (signed out)");
    assert_eq!(names(false), "Claude Code, Codex, OpenCode (not installed)");
}

#[test]
fn new_bots_picker_marks_what_the_bots_own_server_lacks() {
    let bots: fn(&App) -> El = |app| col().child(app.draw(Place::ModelPicker("s1", &[])).expect("a picker"));
    let (mut app, _) = app(None, usual);
    let there = |id: &str, there: bool| json!({ "harness": id, "available": there, "label": id });
    let list = json!([there("claude_code", false), there("opencode", true)]);
    app.store.land_agents_of("s1", list);
    app.stage((900.0, 600.0), bots);
    let mut rt = snapshot::headless(app);
    rt.frame(0.0);
    click(&mut rt, "bot-form/model");
    let name = |agent: &str| {
        let key = format!("bot-form/model/agent/{agent}");
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&key));
        e.and_then(|e| e.label).expect("an agent")
    };
    assert_eq!(name("claude_code"), "Claude Code (not installed)");
    assert_eq!(name("opencode"), "OpenCode", "which only the composer's server lacks");
}

#[test]
fn an_agent_another_part_takes_stays_where_it_was() {
    let (mut app, _) = app(None, usual);
    app.part_mut::<Heard>().takes = Some(Codex);
    let mut tx = Tx::default();
    For::Bot(LOCAL.into(), vec![Codex]).set_harness(&mut app, Codex, &mut tx);
    assert_eq!(on(&app).0, ClaudeCode);
    assert!(press(&mut app, &letter("a")));
    assert_eq!(on(&app).0, Pi, "its chord goes past it");
    app.chats(|store| store.set_harness(ClaudeCode));
    For::Bot(LOCAL.into(), vec![Codex]).set_harness(&mut app, Pi, &mut tx);
    assert_eq!(on(&app).0, Pi);
}

#[test]
fn the_shortlist_opens_on_the_search_it_was_left_on_selected() {
    let mut rt = picking();
    let search = |rt: &rune::Runtime<App>| {
        let library = rt.state.part::<State>().unwrap().library.as_ref();
        library.expect("the shortlist").query.text.to_string()
    };
    let open = |rt: &mut rune::Runtime<App>, of| {
        rt.update(move |app, _| {
            app.menu = None;
            Library::open(app, of);
        });
        rt.frame(0.1);
        rt.frame(0.1);
    };
    open(&mut rt, "composer/model");
    tap(&mut rt, Key::Text("o".into()));
    tap(&mut rt, Key::Text("p".into()));
    tap(&mut rt, Key::Escape);
    open(&mut rt, "bot-form/model");
    assert_eq!(search(&rt), "", "another picker has its own");
    open(&mut rt, "composer/model");
    assert_eq!(search(&rt), "op");
    tap(&mut rt, Key::Text("x".into()));
    assert_eq!(search(&rt), "x");
}

#[test]
fn a_long_failure_is_cut_short_before_its_button() {
    let (mut app, _) = app(None, usual);
    app.prefs.set("ade.autoUpdateAgents", false);
    let updates = &mut app.part_mut::<State>().updates;
    updates.known = vec![behind(ClaudeCode, "2")];
    updates.failed.insert(ClaudeCode, "no such host, ".repeat(20));
    app.stage((400.0, 100.0), |app| {
        let line = app.draw(Place::AgentUpdate).expect("a failure");
        rune::row().w_full().child(el().size(80.0, 20.0)).child(line)
    });
    let mut rt = snapshot::headless(app);
    rt.frame(0.0);
    let found = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("agent-update"));
    let [x, _, w, _] = found.expect("its button").target;
    assert!(x + w <= 400.0, "ends at {}", x + w);
}

#[test]
fn a_model_its_own_server_has_not_listed_goes_by_this_macs_name() {
    let named = |cmd: &str, args: &Value| {
        let mut list = usual(cmd, args)?;
        if cmd == "list_models" {
            list[0]["label"] = "Opus the Great".into();
        }
        Ok(list)
    };
    let (mut app, _) = app(None, named);
    let words = |app: &App| crate::model::name(&crate::binding::Binding::of(app, &For::Composer));
    app.answer_elsewhere(|_, _, _| Err(json!("box is not connected")));
    app.chats(|store| {
        store.set_project(Some("dray://box/x".into()));
        store.set_model(ModelId::new("opus"), None);
    });
    assert!(app.store.models().is_empty());
    assert_eq!(words(&app), "Opus the Great");
}

/// Its sandbox bases' Dray follows this app's channel with the app closed.
#[test]
fn every_server_hears_the_release_channel_on_connect_and_as_it_moves() {
    let mut app = App::with_parts(&[&Pickers]);
    let asked = Asked::default();
    let heard = asked.clone();
    app.answer_with(CMDS, move |cmd, args| {
        heard.lock().unwrap().push((format!("local {cmd}"), args.clone()));
        Ok(Value::Null)
    });
    let heard = asked.clone();
    app.answer_elsewhere(move |server, cmd, args| {
        heard.lock().unwrap().push((format!("{server} {cmd}"), args.clone()));
        Ok(Value::Null)
    });
    let told = |server: &str| {
        let said = calls(&asked, &format!("{server} set_dray_beta"));
        said.iter().map(|args| args["on"].as_bool()).collect::<Vec<_>>()
    };
    let server = |id: &str, status| Server {
        id: id.into(),
        on: true,
        status,
        ..Server::default()
    };

    updates::connected(&mut app);
    assert_eq!(told(LOCAL), [Some(false)], "stable until a reader picks beta");

    app.prefs.set("ade.updateChannel", "beta");
    updates::connected(&mut app);
    app.cloud.set_servers(vec![
        server("box", ServerStatus::Connected),
        server("off", ServerStatus::Connecting),
    ]);
    updates::servers_moved(&mut app);
    assert_eq!(told(LOCAL), [Some(false), Some(true)]);
    assert_eq!(told("box"), [Some(true)]);

    set_update_channel(&mut app, "stable");
    assert_eq!(told(LOCAL).last(), Some(&Some(false)));
    assert_eq!(told("box"), [Some(true), Some(false)]);
    assert!(told("off").is_empty(), "it hears on connecting");
}
