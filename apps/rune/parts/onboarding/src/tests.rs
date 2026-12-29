//! `Onboarding.tsx` and `agents.tsx`' own behaviour, which React has no tests
//! for, through the real window with a server made of closures.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rune::{Key, KeyEvent, Mods, Runtime, Tx};
use ui_base::dray_core::harness::Harness;
use ui_base::onboarding::{DrayBotAsk, ask_to_open_dray_bot, bot_due, dray_bot_asked, setup_due};
use ui_base::snapshot::WAITING;
use ui_base::{Action, App, Cover, Outcome, Part, Place, Reply, Report, Value, json, offscreen};
use ui_signin::dialog;

use crate::agents::{self, Agents, Os, State};
use crate::flow::{Flow, Step};
use crate::{Onboarding, github, launch};

/// Stands in for the rest of the app: hears what it is asked, and sends what it
/// is told to count as `telemetry` does.
struct Under;

#[derive(Default)]
struct Asked(Vec<Action>);

impl Part for Under {
    fn id(&self) -> &'static str {
        "under"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        if let Action::Report(Report::Onboarding(step, outcome, detail)) = action {
            let (outcome, reason) = match outcome {
                Outcome::Shown => ("shown", None),
                Outcome::Done => ("done", None),
                Outcome::Failed { reason, .. } => ("failed", Some(reason)),
            };
            let detail = json!({
                "harness": detail.harness,
                "agentsInstalled": detail.agents_installed,
                "agentsSignedIn": detail.agents_signed_in,
                "gh": detail.gh,
                "reason": reason,
            });
            let args = json!({ "step": step, "outcome": outcome, "detail": detail });
            app.call("track_onboarding", args, |_, _, _| ());
            return true;
        }
        app.part_mut::<Asked>().0.push(action.clone());
        !matches!(action, Action::OpenBot(_))
    }
}

static PARTS: &[&dyn Part] = &[&Under, &Onboarding];
const COMMANDS: &[&str] = &[
    "add_agent_account",
    "agent_accounts",
    "agent_auth_options",
    "agent_availability",
    "agent_login_cancel",
    "agent_login_start",
    "agent_login_wait",
    "agent_sign_in_choices",
    "ensure_git",
    "get_integrations",
    "install_agent",
    "install_agent_in_terminal",
    "install_gh",
    "install_gh_in_terminal",
    "recheck_agent",
    "recheck_gh",
    "run_agent_login",
    "run_gh_login",
    "track_onboarding",
];

/// The server's side: which agents it has, and every call it got.
#[derive(Default)]
struct Machine {
    /// Installed agents, and whether each is signed in.
    agents: HashMap<&'static str, bool>,
    /// What reading an agent's accounts failed on.
    errors: HashMap<&'static str, &'static str>,
    gh: bool,
    gh_signed_in: bool,
    /// Agents that also take an API key.
    keyed: Vec<&'static str>,
    replies: HashMap<&'static str, Reply>,
    heard: Vec<(String, Value)>,
}

#[derive(Clone, Default)]
struct Server(Arc<Mutex<Machine>>);

impl Server {
    fn set(&self, change: impl FnOnce(&mut Machine)) {
        change(&mut self.0.lock().unwrap());
    }

    fn agent(&self, id: &'static str, signed_in: bool) {
        self.set(|m| {
            m.agents.insert(id, signed_in);
        });
    }

    fn says(&self, cmd: &'static str, reply: Reply) {
        self.set(|m| drop(m.replies.insert(cmd, reply)));
    }

    /// The arguments of every call of `cmd` since this was last asked.
    fn heard(&self, cmd: &str) -> Vec<Value> {
        let mut machine = self.0.lock().unwrap();
        let (these, rest) = std::mem::take(&mut machine.heard)
            .into_iter()
            .partition(|(c, _)| c == cmd);
        machine.heard = rest;
        let these: Vec<(String, Value)> = these;
        these.into_iter().map(|(_, args)| args).collect()
    }

    /// Each step reported since this was last asked: its name, how it went, why.
    fn told(&self) -> Vec<String> {
        let words = |a: Value| {
            let mut said = format!("{} {}", a["step"].as_str().unwrap(), a["outcome"].as_str().unwrap());
            for key in ["harness", "reason"] {
                if let Some(word) = a["detail"][key].as_str() {
                    said = format!("{said} {word}");
                }
            }
            said
        };
        self.heard("track_onboarding").into_iter().map(words).collect()
    }

    fn answer(&self, cmd: &str, args: &Value) -> Reply {
        let mut m = self.0.lock().unwrap();
        m.heard.push((cmd.to_string(), args.clone()));
        if let Some(reply) = m.replies.get(cmd) {
            return reply.clone();
        }
        let harness = args["harness"].as_str().unwrap_or_default();
        Ok(match cmd {
            "agent_accounts" => {
                let agent = |id: &&str| {
                    let signed_in = m.agents.get(id).copied();
                    let state = if signed_in == Some(true) {
                        "logged_in"
                    } else {
                        "logged_out"
                    };
                    json!({
                        "harness": id,
                        "label": id,
                        "installed": signed_in.is_some(),
                        "accounts": [{ "label": id, "state": state }],
                        "error": m.errors.get(id),
                    })
                };
                ALL.iter().map(agent).collect()
            }
            "recheck_agent" => json!(m.agents.contains_key(harness)),
            "recheck_gh" => json!(m.gh),
            "get_integrations" if m.gh_signed_in => json!({ "github": { "name": "asha" } }),
            "get_integrations" => json!({ "github": null }),
            "agent_sign_in_choices" if m.keyed.contains(&harness) => json!({
                "options": [{ "id": "login", "label": "Login" }, { "id": "key", "label": "API key", "needsKey": true }],
                "providers": [],
            }),
            "agent_auth_options" => json!([{ "id": "key" }, { "id": "login", "command": "x login" }]),
            "agent_login_start" => json!({ "url": "https://github.com/login/device", "code": "4F2A" }),
            "agent_login_wait" => return Err(Value::Null),
            "install_gh" | "ensure_git" => json!(true),
            _ => Value::Null,
        })
    }
}

const ALL: [&str; 8] = [
    "claude_code",
    "codex",
    "pi",
    "omp",
    "fx",
    "grok",
    "opencode",
    "antigravity",
];

fn app(server: &Server) -> App {
    let mut app = App::with_parts(PARTS);
    let half = server.clone();
    app.answer_with(COMMANDS, move |cmd, args| half.answer(cmd, args));
    launch(&mut app, true);
    app
}

/// An app past the welcome, every card answered, on a machine `with` sets up.
fn at_setup(with: impl FnOnce(&Server)) -> (Runtime<App>, Server) {
    let server = Server::default();
    with(&server);
    let mut window = offscreen(app(&server));
    window.frame(0.0);
    window.frame(9.3);
    pass(&mut window, 3.8);
    server.set(|m| m.heard.clear());
    (window, server)
}

fn card(app: &App, harness: Harness) -> (State, Option<String>) {
    let row = agents::rows(app).into_iter().find(|r| r.harness == harness).unwrap();
    (row.state, row.error)
}

fn press(window: &mut Runtime<App>, harness: Harness) {
    window.update(|app, tx| agents::act(app, harness, tx));
}

fn come_back(window: &mut Runtime<App>) {
    crate::flow::focused(&mut window.state);
    window.frame(0.02);
}

/// `secs` go by, in frames as short as the shortest wait.
fn pass(window: &mut Runtime<App>, secs: f64) {
    for _ in 0..(secs / 0.02).round() as usize {
        window.frame(0.02);
    }
}

fn button(window: &Runtime<App>, name: &str) -> bool {
    window.find_by_role("button", name).is_ok()
}

fn says(window: &Runtime<App>, words: &str) -> bool {
    window.elements().iter().any(|e| e.text.as_deref() == Some(words))
}

#[test]
fn it_stands_over_the_gate_only_where_a_first_launch_owes_it() {
    let app = app(&Server::default());
    assert_eq!(Onboarding.cover(&app), Some(Cover::Over));
    assert!(Onboarding.draw(Place::Cover, &app).is_some());

    let mut app = App::with_parts(PARTS);
    launch(&mut app, false);
    assert_eq!(Onboarding.cover(&app), None);
    assert!(Onboarding.draw(Place::Cover, &app).is_none());
}

#[test]
fn the_welcome_moves_on_by_itself_and_shows_the_mute_button_then() {
    let server = Server::default();
    let mut window = offscreen(app(&server));
    window.frame(0.0);
    assert_eq!(server.told(), ["welcome shown"]);
    window.frame(9.1);
    assert_eq!(window.state.part::<Flow>().unwrap().step, Step::Welcome);
    assert!(!button(&window, "Mute music"));
    window.frame(0.11);
    assert_eq!(window.state.part::<Flow>().unwrap().step, Step::Setup);
    window.frame(0.02);
    assert!(button(&window, "Mute music"));
    assert_eq!(server.told()[0], "welcome done");
}

#[test]
fn an_agent_and_github_ready_move_on_after_a_beat_to_the_gate() {
    let server = Server::default();
    server.agent("codex", true);
    server.set(|m| (m.gh, m.gh_signed_in) = (true, true));
    let mut window = offscreen(app(&server));
    window.frame(0.0);
    window.frame(9.21);
    let found = server.heard("track_onboarding").pop().unwrap();
    assert_eq!(found["step"], "setup");
    assert_eq!(
        found["detail"],
        json!({ "harness": null, "agentsInstalled": 1, "agentsSignedIn": 1, "gh": "ready", "reason": null })
    );
    // 900ms, then seven more 260ms apart, then the hold.
    pass(&mut window, 4.2);
    assert!(setup_due(&window.state));
    pass(&mut window, 0.6);
    assert!(!setup_due(&window.state));
    assert!(bot_due(&window.state) && Onboarding.cover(&window.state).is_none());
    assert_eq!(server.told(), ["setup done"]);
    assert!(window.state.part::<Asked>().unwrap().0.contains(&Action::Uncovered));
    assert!(ui_signin::accounts::shown(&window.state, crate::ID).is_none());
    // The song plays on, with its button for the gate.
    assert!(Onboarding.draw(Place::MuteButton, &window.state).is_some());
}

#[test]
fn it_waits_while_either_is_missing() {
    for (agent, gh) in [(true, false), (false, true)] {
        let (window, _) = at_setup(|s| {
            s.agent("codex", agent);
            s.set(|m| (m.gh, m.gh_signed_in) = (true, gh));
        });
        assert!(setup_due(&window.state));
    }
}

#[test]
fn a_sign_in_runs_the_first_way_with_a_command_and_ends_when_it_reads_back() {
    let (mut window, server) = at_setup(|s| s.agent("codex", false));
    assert_eq!(card(&window.state, Harness::Codex).0, State::SignIn);
    press(&mut window, Harness::Codex);
    assert_eq!(card(&window.state, Harness::Codex).0, State::Signing);
    assert_eq!(
        server.heard("run_agent_login"),
        [json!({ "harness": "codex", "provider": null, "auth": "login", "cwd": "" })]
    );
    server.agent("codex", true);
    come_back(&mut window);
    assert_eq!(card(&window.state, Harness::Codex).0, State::Ready);
    come_back(&mut window);
    assert_eq!(server.told(), ["agent_sign_in shown codex", "agent_sign_in done codex"]);
}

#[test]
fn an_agent_that_names_no_way_in_gets_oauth() {
    let (mut window, server) = at_setup(|s| {
        s.agent("opencode", false);
        s.says("agent_auth_options", Ok(json!([])));
    });
    press(&mut window, Harness::OpenCode);
    assert_eq!(server.heard("run_agent_login")[0]["auth"], "oauth");
}

#[test]
fn a_login_that_would_not_open_says_why_and_can_be_pressed_again() {
    let (mut window, server) = at_setup(|s| {
        s.agent("codex", false);
        s.says("run_agent_login", Err(json!("no terminal")));
    });
    press(&mut window, Harness::Codex);
    assert_eq!(
        card(&window.state, Harness::Codex),
        (State::Failed, Some("no terminal".into()))
    );
    server.set(|m| drop(m.replies.remove("run_agent_login")));
    press(&mut window, Harness::Codex);
    assert_eq!(card(&window.state, Harness::Codex), (State::Signing, None));
    assert_eq!(
        server.told(),
        [
            "agent_sign_in shown codex",
            "agent_sign_in failed codex error",
            "agent_sign_in shown codex"
        ]
    );
}

#[test]
fn a_sign_in_that_cannot_be_read_back_is_told_only_while_it_is_open() {
    let (mut window, server) = at_setup(|s| {
        s.agent("codex", false);
        s.set(|m| {
            m.errors.insert("codex", "keychain locked");
        });
    });
    come_back(&mut window);
    assert!(server.told().is_empty());
    press(&mut window, Harness::Codex);
    come_back(&mut window);
    assert_eq!(
        server.told(),
        ["agent_sign_in shown codex", "agent_sign_in failed codex error"]
    );
}

#[test]
fn an_agent_that_takes_a_key_asks_how_first() {
    let (mut window, server) = at_setup(|s| {
        s.agent("codex", false);
        s.set(|m| m.keyed.push("codex"));
    });
    press(&mut window, Harness::Codex);
    window.frame(0.02);
    assert_eq!(agents::choosing(&window.state), Some(Harness::Codex));
    assert_eq!(card(&window.state, Harness::Codex).0, State::SignIn);
    assert!(says(&window, "Sign in to Codex"));
    assert!(server.told().is_empty());

    crate::pick_key(&mut window.state, " sk-1 ");
    server.says("add_agent_account", Err(json!("refused")));
    crate::save(&mut window.state);
    let mine = window.state.part::<Agents>().unwrap();
    assert_eq!((mine.refused.as_deref(), mine.saving), (Some("refused"), false));

    server.set(|m| drop(m.replies.remove("add_agent_account")));
    server.agent("codex", true);
    crate::save(&mut window.state);
    window.frame(0.02);
    assert_eq!(agents::choosing(&window.state), None);
    assert_eq!(card(&window.state, Harness::Codex).0, State::Ready);
    let saved = json!({ "harness": "codex", "provider": null, "auth": "key", "key": "sk-1" });
    assert_eq!(server.heard("add_agent_account"), [saved.clone(), saved]);
    assert_eq!(server.told().last().unwrap(), "agent_sign_in done codex");
}

#[test]
fn a_typed_key_keeps_the_caret_and_ends_with_its_dialog() {
    let (mut window, _server) = at_setup(|s| {
        s.agent("codex", false);
        s.set(|m| m.keyed.push("codex"));
    });
    press(&mut window, Harness::Codex);
    crate::pick_key(&mut window.state, "");
    pass(&mut window, 0.5);
    let field = "onboarding/method/choice/key/text";
    window.click(field);
    window.frame(0.02);
    let dropped = |window: &mut Runtime<App>| {
        let a = KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods::default(),
        };
        let mut dropped = false;
        window.update(|app, tx| dropped = crate::Onboarding.key_first(&a, app, tx));
        dropped
    };
    assert!(!dropped(&mut window));
    // The blank left of the buttons.
    let (x, _) = window.find(field).unwrap();
    let (_, y) = window.find("onboarding/method/cancel").unwrap();
    window.pointer_move(x - 100.0, y);
    window.pointer_down(x - 100.0, y);
    window.pointer_up(x - 100.0, y);
    window.frame(0.02);
    let focused = window.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some(field));
    assert!(!dropped(&mut window));
    window.update(|app, _| agents::close_choice(app));
    pass(&mut window, 0.5);
    assert!(dropped(&mut window));
}

#[test]
fn an_install_goes_straight_on_to_the_sign_in() {
    let (mut window, server) = at_setup(|_| ());
    // The install puts it on the machine.
    server.agent("codex", false);
    press(&mut window, Harness::Codex);
    assert_eq!(server.heard("install_agent"), [json!({ "harness": "codex" })]);
    assert_eq!(card(&window.state, Harness::Codex).0, State::Signing);
    assert_eq!(server.heard("agent_availability").len(), 1);
    assert_eq!(
        server.told(),
        [
            "agent_install shown codex",
            "agent_install done codex",
            "agent_sign_in shown codex"
        ]
    );
}

#[test]
fn an_install_that_wants_a_password_goes_to_a_terminal_and_is_found_on_coming_back() {
    let (mut window, server) = at_setup(|s| s.says("install_agent", Err(json!("no-privilege"))));
    press(&mut window, Harness::Pi);
    assert_eq!(card(&window.state, Harness::Pi).0, State::Install);
    assert_eq!(server.heard("install_agent_in_terminal").len(), 1);

    // Still missing, it stays the terminal's.
    come_back(&mut window);
    press(&mut window, Harness::Pi);
    assert_eq!(server.heard("install_agent").len(), 1);
    assert_eq!(server.heard("install_agent_in_terminal").len(), 1);

    server.agent("pi", false);
    come_back(&mut window);
    assert_eq!(card(&window.state, Harness::Pi).0, State::SignIn);
    assert_eq!(server.told().last().unwrap(), "agent_install done pi");
}

#[test]
fn an_install_that_failed_is_retried_in_a_terminal() {
    let (mut window, server) = at_setup(|s| s.says("install_agent", Err(json!("Codex install failed"))));
    press(&mut window, Harness::Codex);
    assert_eq!(
        card(&window.state, Harness::Codex),
        (State::Failed, Some("Codex install failed".into()))
    );
    press(&mut window, Harness::Codex);
    assert_eq!(card(&window.state, Harness::Codex), (State::Install, None));
    assert_eq!(server.heard("install_agent_in_terminal").len(), 1);
}

#[test]
fn windows_has_no_fx_and_gets_git_ahead_of_an_agent_on_git_bash() {
    let (mut window, server) = at_setup(|s| s.says("ensure_git", Err(json!("no Git installer for this PC"))));
    *window.state.part_mut::<Os>() = Os::Windows;
    assert!(agents::rows(&window.state).iter().all(|r| r.harness != Harness::Fx));

    press(&mut window, Harness::Codex);
    assert!(server.heard("ensure_git").is_empty());

    press(&mut window, Harness::Pi);
    let why = "pi needs Git for Windows: no Git installer for this PC";
    assert_eq!(card(&window.state, Harness::Pi), (State::Failed, Some(why.into())));
    // To Git's page, and back to the card's own action.
    press(&mut window, Harness::Pi);
    assert_eq!(card(&window.state, Harness::Pi), (State::Install, None));
    server.told();

    server.set(|m| drop(m.replies.remove("ensure_git")));
    server.agent("pi", false);
    press(&mut window, Harness::Pi);
    assert_eq!(server.told()[..2], ["git_install done", "agent_install shown pi"]);
}

#[test]
fn github_signs_in_inside_the_app_and_giving_up_puts_the_card_back() {
    let (mut window, server) = at_setup(|s| s.set(|m| m.gh = true));
    *window.state.part_mut::<Os>() = Os::Linux;
    assert_eq!(github::state(&window.state).0, State::SignIn);
    window.update(|app, tx| crate::press(app, "gh", tx));
    window.frame(0.02);
    assert_eq!(github::state(&window.state).0, State::Signing);
    assert!(dialog::is_open(&window.state, github::DIALOG));
    assert!(says(&window, "Sign in to GitHub"));

    window.click_by_role("button", "Cancel");
    window.frame(0.02);
    assert_eq!(github::state(&window.state).0, State::SignIn);
    assert_eq!(
        server.told(),
        ["github_sign_in shown", "github_sign_in failed cancelled"]
    );
}

#[test]
fn on_a_mac_github_signs_in_in_a_terminal_and_is_read_on_the_way_back() {
    let (mut window, server) = at_setup(|s| {
        s.set(|m| m.gh = true);
        s.says("run_gh_login", Err(json!("no terminal")));
    });
    *window.state.part_mut::<Os>() = Os::Mac;
    window.update(|app, tx| crate::press(app, "gh", tx));
    window.frame(0.02);
    assert_eq!(server.heard("run_gh_login"), [json!({ "server": null })]);
    assert!(!dialog::is_open(&window.state, github::DIALOG));
    assert_eq!(github::state(&window.state).0, State::SignIn, "no terminal opened");

    server.set(|m| drop(m.replies.remove("run_gh_login")));
    window.update(|app, tx| crate::press(app, "gh", tx));
    window.frame(0.02);
    assert_eq!(github::state(&window.state).0, State::Signing);
    server.set(|m| m.gh_signed_in = true);
    window.update(|app, _| github::read(app));
    window.frame(0.02);
    assert_eq!(github::state(&window.state).0, State::Ready);
    assert_eq!(server.told().last().unwrap(), "github_sign_in done");
}

#[test]
fn github_installed_goes_on_to_its_sign_in_unless_it_kept_one() {
    for kept in [false, true] {
        let (mut window, server) = at_setup(|_| ());
        assert_eq!(github::state(&window.state).0, State::Install);
        server.set(|m| (m.gh, m.gh_signed_in) = (true, kept));
        window.update(|app, tx| crate::press(app, "gh", tx));
        let now = if kept { State::Ready } else { State::Signing };
        assert_eq!(github::state(&window.state).0, now);
        assert_eq!(server.told()[..2], ["github_install shown", "github_install done"]);
    }
}

#[test]
fn what_github_installs_with_decides_what_its_card_says() {
    let not_found = "GitHub CLI installed, but Dray can't find it";
    let by_hand = "Finish the install in the terminal";
    for (reply, state, error, terminals) in [
        (Ok(json!(false)), State::Failed, Some(not_found), 0),
        (Err(json!("cancelled")), State::Install, None, 0),
        (Err(json!("no-brew")), State::Install, None, 0),
        (Err(json!("no-installer")), State::Install, None, 0),
        (Err(json!("no-privilege")), State::Failed, Some(by_hand), 1),
        (Err(json!("apt fell over")), State::Failed, Some("apt fell over"), 0),
    ] {
        let (mut window, server) = at_setup(|s| s.says("install_gh", reply));
        *window.state.part_mut::<Os>() = Os::Linux;
        window.update(|app, tx| crate::press(app, "gh", tx));
        assert_eq!(github::state(&window.state), (state, error.map(str::to_string)));
        assert_eq!(server.heard("install_gh_in_terminal").len(), terminals);
        // Finished by hand, it is found on coming back.
        server.set(|m| m.gh = true);
        come_back(&mut window);
        assert_eq!(github::state(&window.state), (State::SignIn, None));
    }
}

#[test]
fn the_last_pages_ask_opens_dray_bot_and_sends_its_task() {
    let mut app = App::with_parts(PARTS);
    ui_base::fixture::world(&mut app);
    let bot = app.store.bots[0].clone();
    ask_to_open_dray_bot(
        &mut app,
        DrayBotAsk {
            prompt: Some("Fix it".into()),
            agent: None,
        },
    );
    let mut tx = Tx::default();
    for _ in 0..3 {
        crate::ask::carry(&mut app, &mut tx);
    }
    assert!(!dray_bot_asked(&app));
    let asked = &app.part::<Asked>().unwrap().0;
    assert!(asked.contains(&Action::OpenBot(bot.id)));
    let sent = [Action::SendPrompt("Fix it".into()), Action::FocusComposer];
    assert!(asked.ends_with(&sent), "{asked:?}");
}

#[test]
fn a_bot_with_no_chat_yet_is_sent_its_task_from_its_own_page() {
    let mut world = App::with_parts(PARTS);
    ui_base::fixture::world(&mut world);
    let mut bot = world.store.bots[0].clone();
    bot.greeting = vec!["Hello".into()];
    let mut app = App::with_parts(PARTS);
    app.store.bots = vec![bot.clone()];
    app.nav.new_bot = Some(bot.id);
    let task = Some("Fix it".to_string());
    ask_to_open_dray_bot(
        &mut app,
        DrayBotAsk {
            prompt: task,
            agent: None,
        },
    );
    let mut tx = Tx::default();
    crate::ask::carry(&mut app, &mut tx);
    let asked = &app.part::<Asked>().unwrap().0;
    let [
        ..,
        Action::Compose {
            session: None, text, ..
        },
        Action::Submit,
        Action::FocusComposer,
    ] = &asked[..]
    else {
        panic!("{asked:?}");
    };
    assert_eq!(text, "Fix it");
}

#[test]
fn an_install_still_running_as_setup_ends_goes_on_to_its_sign_in() {
    let (mut window, server) = at_setup(|s| s.agent("codex", true));
    server.says("install_agent", WAITING);
    press(&mut window, Harness::OpenCode);
    server.set(|m| (m.gh, m.gh_signed_in) = (true, true));
    come_back(&mut window);
    pass(&mut window, 1.7);
    assert!(!setup_due(&window.state));
    server.told();
    server.set(|m| drop(m.replies.remove("install_agent")));
    server.agent("opencode", false);
    window.update(|app, _| agents::installed_as(app, Harness::OpenCode, Ok(Value::Null)));
    assert_eq!(
        server.told(),
        ["agent_install done opencode", "agent_sign_in shown opencode"]
    );
    assert_eq!(server.heard("run_agent_login").len(), 1);
    assert!(ui_signin::accounts::shown(&window.state, crate::ID).is_none());
}
