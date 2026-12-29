//! `BotFlow`'s own behaviour, which React has no tests for, through the real
//! window with a server made of closures.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rune::{Key, KeyEvent, Mods, Runtime, Tx};
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::ModelId;
use ui_base::onboarding::{DrayBotAsk, bot_due, finish_setup, launch, take_dray_bot_ask, this_run};
use ui_base::snapshot::WAITING;
use ui_base::{Action, App, Cover, Outcome, Part, Place, Reply, Report, Value, json, offscreen};

use crate::flow::{Flow, Step};
use crate::{FirstRun, harness};

/// Stands in for the rest of the app: the gate, the counting, and what hears
/// that a page has gone.
struct Under;

#[derive(Default)]
struct Heard {
    gate: Option<Cover>,
    told: Vec<String>,
    uncovered: u32,
}

impl Part for Under {
    fn id(&self) -> &'static str {
        "under"
    }

    fn cover(&self, app: &App) -> Option<Cover> {
        app.part::<Heard>()?.gate
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let heard = app.part_mut::<Heard>();
        match action {
            Action::Report(Report::Onboarding(step, outcome, _)) => {
                let how = match outcome {
                    Outcome::Shown => "shown",
                    Outcome::Done => "done",
                    Outcome::Failed { .. } => "failed",
                };
                heard.told.push(format!("{} {how}", json!(step).as_str().unwrap()));
            }
            Action::Uncovered => heard.uncovered += 1,
            _ => return false,
        }
        true
    }
}

static PARTS: &[&dyn Part] = &[&FirstRun, &Under];
const COMMANDS: &[&str] = &[
    "account_state",
    "add_project",
    "agent_accounts",
    "edit_bot",
    "get_integrations",
    "github_repos",
    "greet_next",
    "import_scan",
    "import_sessions",
    "list_bots",
    "list_issues",
    "list_models",
    "list_projects",
    "pr_search",
    "set_fx_provider",
    "work_suggestions",
];

#[derive(Default)]
struct Machine {
    replies: HashMap<&'static str, Reply>,
    heard: Vec<(String, Value)>,
}

#[derive(Clone, Default)]
struct Server(Arc<Mutex<Machine>>);

fn model(id: &str, provider: &str) -> Value {
    json!({
        "id": id, "label": id, "provider": provider, "secondary": false, "efforts": [],
        "defaultEffort": null, "arg": id, "acceptsImages": true, "supportsFast": false,
    })
}

fn agents(signed_in: &[&str]) -> Value {
    let agent = |id: &&str| {
        json!({
            "harness": id, "label": id, "installed": true,
            "accounts": [{ "provider": "anthropic", "label": "Maya", "state": "logged_in", "authType": "api_key" }],
        })
    };
    signed_in.iter().map(agent).collect()
}

impl Server {
    fn says(&self, cmd: &'static str, reply: Reply) {
        self.0.lock().unwrap().replies.insert(cmd, reply);
    }

    /// The arguments of every call of `cmd` since this was last asked.
    fn heard(&self, cmd: &str) -> Vec<Value> {
        let mut machine = self.0.lock().unwrap();
        let all = std::mem::take(&mut machine.heard);
        let (these, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(c, _)| c == cmd);
        machine.heard = rest;
        these.into_iter().map(|(_, args)| args).collect()
    }

    fn answer(&self, cmd: &str, args: &Value) -> Reply {
        let mut m = self.0.lock().unwrap();
        m.heard.push((cmd.to_string(), args.clone()));
        if let Some(reply) = m.replies.get(cmd) {
            return reply.clone();
        }
        let bot = |name: &Value, avatar: &Value| json!({ "id": "b1", "name": name, "avatar": avatar, "welcome": "x" });
        Ok(match cmd {
            "list_bots" => json!([
                { "id": "b0", "name": "Other" },
                bot(&json!("Dray Bot"), &json!({ "shape": "round", "hue": 250, "colour": "white" })),
            ]),
            "edit_bot" => bot(&args["name"], &args["avatar"]),
            "account_state" => json!({ "user": null }),
            "get_integrations" => json!({ "github": { "userId": "maya-k", "userName": "Maya Kowalski" } }),
            "agent_accounts" => agents(&["claude_code"]),
            "list_projects" => json!([
                { "path": "/c/pennant", "name": "pennant", "remote": "github.com/maya-k/pennant", "lastSelected": "2026-02-01T00:00:00Z" },
            ]),
            "github_repos" => json!([{ "slug": "maya-k/site", "path": null }]),
            "list_issues" => json!([{ "identifier": "maya-k/pennant#241", "title": "Cut off" }]),
            "list_models" => match args["harness"].as_str().unwrap() {
                "claude_code" => json!([model("opus", "anthropic"), model("sonnet", "anthropic")]),
                "pi" => json!([
                    model("a", "anthropic"),
                    model("b", "openrouter"),
                    model("c", "openrouter")
                ]),
                "fx" => json!([model("openai/gpt-5.6-sol", "gateway")]),
                _ => json!([]),
            },
            "pr_search" => json!({ "prs": [] }),
            _ => json!([]),
        })
    }
}

type Window = Runtime<App>;

/// An app past setup, on a server `with` sets up, at the flow's first frame.
fn opened(with: impl FnOnce(&Server)) -> (Window, Server) {
    let server = Server::default();
    with(&server);
    let mut app = App::with_parts(PARTS);
    let half = server.clone();
    app.answer_with(COMMANDS, move |cmd, args| half.answer(cmd, args));
    launch(&mut app, true);
    finish_setup(&mut app);
    let mut window = offscreen(app);
    window.frame(0.0);
    (window, server)
}

fn flow(window: &Window) -> &Flow {
    window.state.part::<Flow>().unwrap()
}

fn press(window: &mut Window, key: Key) {
    window.key(KeyEvent::from(key));
    window.frame(0.02);
}

fn space() -> Key {
    Key::Text(" ".into())
}

/// An app on the name step, with `name` typed.
fn named(name: &str, with: impl FnOnce(&Server)) -> (Window, Server) {
    let (mut window, server) = opened(with);
    press(&mut window, Key::Enter);
    press(&mut window, Key::Enter);
    crate::name(&mut window.state, name);
    window.frame(0.02);
    (window, server)
}

/// One past the name, wherever that leads.
fn past_name(with: impl FnOnce(&Server)) -> (Window, Server) {
    let (mut window, server) = named("Max", with);
    press(&mut window, Key::Enter);
    (window, server)
}

fn says(window: &Window, words: &str) -> bool {
    window.elements().iter().any(|e| e.text.as_deref() == Some(words))
}

fn heard(window: &mut Window) -> &mut Heard {
    window.state.part_mut()
}

/// What the flow left for the bot's chat, once it is over.
fn ended(window: &mut Window) -> Option<DrayBotAsk> {
    (!bot_due(&window.state)).then_some(())?;
    take_dray_bot_ask(&mut window.state)
}

#[test]
fn it_stands_over_the_app_only_while_its_pages_are_owed() {
    let (mut window, _) = opened(|_| ());
    assert_eq!(FirstRun.cover(&window.state), Some(Cover::Over));
    assert!(FirstRun.draw(Place::Cover, &window.state).is_some());
    assert_eq!(heard(&mut window).told, ["bot shown"]);

    let mut app = App::with_parts(PARTS);
    launch(&mut app, false);
    let mut window = offscreen(app);
    window.frame(0.0);
    assert_eq!(FirstRun.cover(&window.state), None);
}

#[test]
fn it_is_up_as_soon_as_setup_goes_and_not_behind_the_gate() {
    let after_setup = |gate: Option<Cover>| {
        let mut app = App::with_parts(PARTS);
        app.answers(&[]);
        launch(&mut app, true);
        app.part_mut::<Heard>().gate = gate;
        finish_setup(&mut app);
        app.act(Action::Uncovered, &mut Tx::default());
        app.part::<Flow>().is_some_and(|f| f.on)
    };
    assert!(after_setup(None), "before another frame is drawn");
    assert!(!after_setup(Some(Cover::Instead)));
}

#[test]
fn it_waits_behind_the_gate_and_starts_over_where_one_takes_the_apps_place() {
    let (mut window, _) = opened(|_| ());
    press(&mut window, Key::Enter);
    assert_eq!(flow(&window).step, Step::Colour);
    heard(&mut window).gate = Some(Cover::Instead);
    window.frame(0.02);
    assert_eq!(FirstRun.cover(&window.state), None);
    // One over the app leaves the app mounted, and this on it.
    heard(&mut window).gate = Some(Cover::Over);
    window.frame(0.02);
    assert_eq!(flow(&window).step, Step::Face);
    press(&mut window, Key::Enter);
    window.frame(0.02);
    assert!(FirstRun.cover(&window.state).is_some());
}

#[test]
fn the_reader_is_greeted_by_their_dray_name_before_githubs() {
    let (window, _) = opened(|_| ());
    assert!(says(&window, "Hi Maya. Pick a face for your bot."));
    let account = json!({ "user": { "id": "u", "name": "Asha Rao", "email": null, "username": null, "githubLogin": null, "image": null } });
    let (window, server) = opened(|s| s.says("account_state", Ok(account)));
    assert!(says(&window, "Hi Asha. Pick a face for your bot."));
    assert!(server.heard("get_integrations").is_empty());
    let (window, _) = opened(|s| s.says("get_integrations", WAITING));
    assert!(says(&window, "Hi there. Pick a face for your bot."));
}

#[test]
fn the_face_and_the_colour_are_picked_with_the_arrows_or_by_pressing() {
    let (mut window, _) = opened(|_| ());
    assert_eq!(flow(&window).avatar.shape, "round");
    press(&mut window, Key::Right);
    let next = flow(&window).avatar.shape.clone();
    assert_ne!(next, "round");
    press(&mut window, Key::Left);
    window.frame(1.0);
    window.frame(0.02);
    // A face at the side comes to the middle; the one there is picked.
    window.click_by_role("button", &next);
    assert_eq!(flow(&window).avatar.shape, next);
    window.frame(0.0);
    window.frame(1.0);
    window.frame(0.02);
    window.click_by_role("button", &next);
    assert_eq!(flow(&window).step, Step::Colour);

    window.frame(0.0);
    window.frame(1.0);
    press(&mut window, Key::Left);
    let colour = flow(&window).avatar.colour().unwrap();
    assert_eq!(colour.name, ui_base::faces::COLOURS[11].name);
    assert_eq!(flow(&window).avatar.shape, next);
    window.frame(1.0);
    window.frame(0.02);
    window.click_by_role("button", colour.label);
    assert_eq!(flow(&window).step, Step::Name);
}

#[test]
fn chords_are_not_the_pages() {
    let (mut window, _) = opened(|_| ());
    let chord = |mods| KeyEvent { key: Key::Enter, mods };
    for held in [
        Mods {
            cmd: true,
            ..Mods::default()
        },
        Mods {
            alt: true,
            ..Mods::default()
        },
        Mods {
            ctrl: true,
            ..Mods::default()
        },
    ] {
        window.key(chord(held));
        window.frame(0.02);
    }
    assert_eq!(flow(&window).step, Step::Face);
    window.key(chord(Mods {
        shift: true,
        ..Mods::default()
    }));
    window.frame(0.02);
    assert_eq!(flow(&window).step, Step::Colour);
}

#[test]
fn the_name_takes_typing_at_once_and_tab_walks_the_ones_on_offer() {
    let (mut window, server) = named("", |_| ());
    press(&mut window, Key::Enter);
    assert_eq!(flow(&window).step, Step::Name);
    press(&mut window, Key::Text("Zed".into()));
    assert_eq!(flow(&window).name.text, "Zed");
    for name in ["Max", "Sky", "Developer", "CTO", "Max"] {
        press(&mut window, Key::Tab);
        assert_eq!(flow(&window).name.text, name);
    }
    window.click_by_role("button", "Sky");
    window.frame(0.02);
    press(&mut window, Key::Enter);
    let avatar = json!({ "shape": "round", "hue": 250.0, "colour": "white" });
    assert_eq!(
        server.heard("edit_bot"),
        [json!({ "id": "b1", "name": "Sky", "avatar": avatar, "permissionMode": null })]
    );
}

#[test]
fn escape_leaves_the_name_as_it_is_and_the_field_typing() {
    let (mut window, _) = named("Ze", |_| ());
    press(&mut window, Key::Escape);
    press(&mut window, Key::Text("d".into()));
    assert_eq!(
        (flow(&window).step, flow(&window).name.text.as_str()),
        (Step::Name, "Zed")
    );
}

#[test]
fn a_bot_left_as_it_was_is_not_written_and_a_refusal_is_said() {
    let (mut window, server) = named("  Dray Bot ", |_| ());
    press(&mut window, Key::Enter);
    assert!(server.heard("edit_bot").is_empty());
    assert_eq!(flow(&window).step, Step::Task);

    let refusal = "A bot named Max already exists";
    let (mut window, _) = named("Max", |s| s.says("edit_bot", Err(json!(refusal))));
    press(&mut window, Key::Enter);
    assert_eq!(flow(&window).step, Step::Name);
    assert!(says(&window, refusal));
    press(&mut window, Key::Tab);
    assert!(!says(&window, refusal));
}

#[test]
fn one_agent_is_taken_unasked_on_the_model_last_used() {
    let (mut window, _) = named("Max", |_| ());
    let prefs = json!({ "harness": "codex", "modelByHarness": { "claude_code": "sonnet" } });
    window.state.prefs.set("ade.composerPrefs", prefs);
    press(&mut window, Key::Enter);
    assert_eq!(flow(&window).step, Step::Task);
    let picked = Some((Harness::ClaudeCode, ModelId::new("sonnet")));
    assert_eq!(flow(&window).agent, picked);
}

#[test]
fn more_agents_are_a_question_with_each_ones_providers_and_models() {
    let (mut window, _) = past_name(|s| s.says("agent_accounts", Ok(agents(&["claude_code", "pi"]))));
    assert_eq!(flow(&window).step, Step::Harness);
    assert!(says(&window, "Max’s ready. Which harness should I run on?"));
    // One provider is no choice.
    assert!(!says(&window, "Provider") && says(&window, "opus"));
    press(&mut window, Key::Right);
    // Signed in by key, a provider is named for its account.
    assert!(says(&window, "Provider") && says(&window, "Maya key") && says(&window, "openrouter"));
    window.click_by_role("button", "openrouter");
    window.frame(0.02);
    // With none starred the pick is a shortlist of one, as React has it.
    assert!(says(&window, "b") && !says(&window, "c") && !says(&window, "a"));
    window
        .state
        .prefs
        .set("ade.starredModelsByHarness", json!({ "pi": ["a", "b", "c"] }));
    window.invalidate();
    window.frame(0.02);
    assert!(says(&window, "b") && says(&window, "c") && !says(&window, "a"));
    window.click_by_role("button", "c");
    press(&mut window, Key::Enter);
    assert_eq!(flow(&window).agent, Some((Harness::Pi, ModelId::new("c"))));
}

#[test]
fn fx_waits_for_its_new_providers_models_and_goes_back_where_it_cannot_switch() {
    let (mut window, server) = past_name(|s| {
        s.says("agent_accounts", Ok(agents(&["claude_code", "fx"])));
        s.says("set_fx_provider", WAITING);
    });
    press(&mut window, Key::Right);
    assert!(says(&window, "Vercel AI Gateway"));
    window.click_by_role("button", "Grok subscription");
    press(&mut window, Key::Enter);
    assert_eq!(flow(&window).step, Step::Harness);
    // Another agent is not held up by it.
    press(&mut window, Key::Left);
    press(&mut window, Key::Enter);
    assert_eq!(flow(&window).step, Step::Task);
    assert_eq!(server.heard("set_fx_provider"), [json!({ "provider": "grok" })]);

    let (mut window, _) = past_name(|s| {
        s.says("agent_accounts", Ok(agents(&["claude_code", "fx"])));
        s.says("set_fx_provider", Err(json!("no")));
    });
    press(&mut window, Key::Right);
    window.click_by_role("button", "Grok subscription");
    press(&mut window, Key::Enter);
    assert_eq!(flow(&window).step, Step::Task);
}

const FOUND: &str = r#"[
    { "path": "/c/a", "name": "a", "agents": [{ "harness": "codex", "count": 6 }] },
    { "path": "/c/b", "name": "b", "agents": [{ "harness": "pi", "count": 1 }] }
]"#;

fn with_imports(server: &Server) {
    server.says("import_scan", Ok(serde_json::from_str(FOUND).unwrap()));
}

#[test]
fn imports_are_offered_all_on_and_one_brought_in_ends_the_flow() {
    let (mut window, server) = past_name(|s| {
        with_imports(s);
        s.says("import_sessions", Ok(json!({ "imported": 6 })));
    });
    assert_eq!(flow(&window).step, Step::Import);
    assert!(says(&window, "Import sessions 2 projects · 7 sessions"));
    press(&mut window, Key::Up);
    press(&mut window, space());
    assert!(says(&window, "Import sessions 1 project · 6 sessions"));
    press(&mut window, Key::Enter);
    assert_eq!(server.heard("import_sessions"), [json!({ "projects": ["/c/a"] })]);
    // The scan at the start, and the one after what came in.
    assert_eq!(server.heard("import_scan").len(), 2);
    let greeting = "Hi Maya, I'm Max. What should I start on?";
    assert_eq!(
        server.heard("greet_next"),
        [json!({ "id": "b1", "messages": [greeting] })]
    );
    assert_eq!(ended(&mut window).unwrap().prompt, None);
    assert_eq!(
        heard(&mut window).told,
        ["bot shown", "import shown", "import done", "bot done"]
    );
}

#[test]
fn importing_none_of_them_or_skipping_goes_on_to_the_task() {
    for keys in [vec![Key::Escape], vec![space(), Key::Down, space(), Key::Enter]] {
        let (mut window, server) = past_name(with_imports);
        keys.into_iter().for_each(|key| press(&mut window, key));
        assert_eq!(flow(&window).step, Step::Task);
        assert!(server.heard("import_sessions").is_empty());
    }
}

#[test]
fn an_import_under_way_holds_the_page_and_a_failed_one_says_why() {
    let (mut window, _) = past_name(|s| {
        with_imports(s);
        s.says("import_sessions", WAITING);
    });
    press(&mut window, Key::Enter);
    press(&mut window, Key::Escape);
    press(&mut window, space());
    assert_eq!(flow(&window).step, Step::Import);
    assert!(says(&window, "Importing") && says(&window, "Import sessions 2 projects · 7 sessions"));

    let (mut window, _) = past_name(|s| {
        with_imports(s);
        s.says("import_sessions", Err(json!("The disk is full")));
    });
    press(&mut window, Key::Enter);
    assert!(says(&window, "The disk is full"));
    press(&mut window, Key::Escape);
    assert_eq!(flow(&window).step, Step::Task);
}

#[test]
fn a_task_picked_is_sent_to_the_bot_which_greets_the_reader_first() {
    let (mut window, server) = past_name(|_| ());
    assert!(says(&window, "Cut off") && says(&window, "Or tell Max what to do"));
    press(&mut window, Key::Enter);
    assert_eq!(server.heard("add_project"), [json!({ "path": "/c/pennant" })]);
    let greeting = "Hi Maya, I'm Max. You were working on pennant. What should I start on?";
    assert_eq!(
        server.heard("greet_next"),
        [json!({ "id": "b1", "messages": [greeting] })]
    );
    let ask = DrayBotAsk {
        prompt: Some("Start on maya-k/pennant#241 (checked out at /c/pennant): Cut off".into()),
        agent: Some((
            Harness::ClaudeCode,
            harness::remembered(&window.state, Harness::ClaudeCode),
        )),
    };
    assert_eq!(ended(&mut window), Some(ask));
    assert_eq!(FirstRun.cover(&window.state), None);
    assert!(this_run(&window.state));
    assert_eq!(heard(&mut window).uncovered, 1);
}

#[test]
fn the_readers_own_words_and_not_now_send_nothing() {
    let (mut window, server) = past_name(|_| ());
    press(&mut window, Key::Up);
    press(&mut window, Key::Enter);
    assert_eq!(ended(&mut window).unwrap().prompt, None);
    assert_eq!(server.heard("add_project").len(), 1);

    let (mut window, server) = past_name(|_| ());
    press(&mut window, Key::Escape);
    assert_eq!(ended(&mut window).unwrap().prompt, None);
    assert!(server.heard("add_project").is_empty());
    let greeting = "Hi Maya, I'm Max. What should I start on?";
    assert_eq!(server.heard("greet_next")[0]["messages"], json!([greeting]));
}

#[test]
fn with_no_bot_to_make_it_ends_all_the_same() {
    let (mut window, server) = past_name(|s| s.says("list_bots", Err(json!("offline"))));
    assert_eq!(flow(&window).step, Step::Task);
    press(&mut window, Key::Enter);
    // Nobody to send it to.
    assert_eq!(ended(&mut window).unwrap().prompt, None);
    assert!(server.heard("greet_next").is_empty());
}

#[test]
fn another_project_is_looked_in_from_its_name() {
    let (mut window, server) = past_name(|_| ());
    server.says("list_issues", Ok(json!([])));
    window.click_by_role("button", "pennant");
    window.frame(0.02);
    press(&mut window, Key::Escape);
    // Escape shut the list, not the page.
    assert_eq!(flow(&window).step, Step::Task);
    window.click_by_role("button", "pennant");
    window.frame(0.02);
    window.click_by_role("button", "site");
    window.frame(0.02);
    assert!(!says(&window, "Open issues") && says(&window, "Or tell Max what to do"));
    // It has no copy here to read suggestions off.
    assert!(server.heard("work_suggestions").is_empty());
}

#[test]
fn a_project_with_nothing_open_is_read_for_ideas() {
    let idea = json!({ "title": "Clear the TODOs", "detail": "a.rs", "at": null, "prompt": "Clear them." });
    let (mut window, _) = past_name(|s| {
        s.says("list_issues", Err(json!("no")));
        s.says("work_suggestions", Ok(json!([idea])));
    });
    assert!(says(&window, "Clear the TODOs") && says(&window, "a.rs"));
    press(&mut window, Key::Enter);
    let prompt = "Clear them. It's in pennant, at /c/pennant.";
    assert_eq!(ended(&mut window).unwrap().prompt.as_deref(), Some(prompt));
}

#[test]
fn with_nothing_attached_the_newest_github_repo_decides() {
    let (window, _) = past_name(|s| {
        s.says("list_projects", Ok(json!([])));
        s.says("github_repos", WAITING);
    });
    assert!(says(&window, "Looking…"));
    let (window, _) = past_name(|s| {
        s.says("list_projects", Ok(json!([])));
    });
    assert!(says(&window, "You were working on ") && says(&window, "site"));
    let (window, _) = past_name(|s| {
        s.says("list_projects", Ok(json!([])));
        s.says("github_repos", Ok(json!([])));
    });
    assert!(!says(&window, "You were working on ") && says(&window, "Or tell Max what to do"));
}
