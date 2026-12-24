//! `./snap accounts`

use dray_core::harness::Harness;
use part_accounts::Machine;
use part_accounts::state::{self, Form};
use rune::{El, Side, TextEdit, Tx, col, el, row, text};
use ui_base::kit::At;
use ui_base::{App, Place, Reply, Value, fixture, json, radius, snapshot, type_};
use ui_settings_rows::with_heading;
use ui_signin::Machines;

const TAB: &str = "accounts";

/// Settings' column round the tab, as `SettingsPage.tsx` lays it out.
fn page(app: &App) -> El {
    let look = app.look();
    let (tab, heading) = with_heading(|| tab(app));
    let head = row()
        .h(32.0)
        .gap(8.0)
        .items_center()
        .children(heading.leads)
        .child(
            text("Agents")
                .font(rune::TextStyle {
                    size: 18.0,
                    line_height: 28.0,
                    tracking: -0.18,
                    ..type_::medium(type_::UI)
                })
                .color(look.c.foreground),
        )
        .child(el().grow(1.0))
        .children(heading.actions);
    let column = col().w(640.0).gap(16.0).px(32.0).pt(8.0).child(head).child(tab);
    row()
        .w_full()
        .h_full()
        .radius(radius::SHEET)
        .fill(look.sheet())
        .justify_center()
        .child(column)
}

/// The same as narrow as the pane goes.
fn narrow(app: &App) -> El {
    row()
        .w_full()
        .h_full()
        .fill(app.look().sheet())
        .child(col().w(390.0).px(16.0).pt(8.0).child(tab(app)))
}

/// The last step of installing Dray on a server, as wide as that dialog.
fn install(app: &App) -> El {
    let (agents, heading) = with_heading(|| app.draw(Place::ServerAgents("box")));
    let foot = row().w_full().gap(8.0).children(heading.leads);
    let foot = foot.child(el().grow(1.0)).children(heading.actions);
    let sheet = col().w_full().h_full().padding(16.0).gap(16.0).fill(app.look().sheet());
    sheet.children(agents).child(foot)
}

fn tab(app: &App) -> El {
    app.draw(Place::SettingsTab(TAB)).unwrap_or_else(el)
}

const PAGE: (f32, f32) = (760.0, 1500.0);
const SHORT: (f32, f32) = (760.0, 640.0);
/// `./snap`'s own window, which a dialog is centred in.
const WINDOW: (f32, f32) = (1200.0, 800.0);

fn data() -> Value {
    serde_json::from_str(include_str!("../fixtures/agents.json")).expect("the fixture is JSON")
}

type Hold = fn(&str) -> bool;

/// How a scene's machines answer: the calls that never do, and the box's name
/// and whether it sleeps.
#[derive(Default)]
struct Scene {
    hold: Option<Hold>,
    name: String,
    asleep: bool,
}

fn scene(app: &App) -> Option<&Scene> {
    app.part::<Scene>()
}

fn waits(app: &App, cmd: &str) -> bool {
    scene(app).and_then(|s| s.hold).is_some_and(|hold| hold(cmd))
}

/// The app with every answer in, but `hold`'s left waiting.
fn world(app: &mut App, hold: Option<Hold>, answer: fn(&str, &Value, &Value) -> Option<Reply>) {
    app.use_parts(&[&part_accounts::Accounts]);
    fixture::world(app);
    let data = data();
    let cmds = [
        "agent_accounts",
        "agent_availability",
        "agent_auth_options",
        "acp_registry",
        "acp_agent_add_custom",
        "recheck_gh",
        "get_integrations",
        "run_agent_login",
        "add_agent_account",
        "set_bot_auto_merge",
    ];
    app.answer_with(&cmds, move |cmd, args| {
        if let Some(reply) = answer(cmd, args, &data) {
            return reply;
        }
        Ok(match cmd {
            "agent_accounts" => data["agents"].clone(),
            "agent_availability" => data["availability"].clone(),
            "agent_auth_options" if args["harness"] == "claude_code" => data["options"]["claude"].clone(),
            "agent_auth_options" => data["options"]["pi"].clone(),
            "acp_registry" => data["registry"].clone(),
            "recheck_gh" => json!(true),
            "get_integrations" => json!({ "github": { "userId": "ada" } }),
            "acp_agent_add_custom" => return Err(json!("my-agent did not answer as an ACP agent.")),
            "run_agent_login" => return Err(json!("Dray could not open a terminal.")),
            "set_bot_auto_merge" => return Err(json!("Reviewer's agent does not take this permission, so its merges wait for you as they did before. Move it to Claude Code to change that.")),
            _ => return Err(json!(format!("{cmd} was refused."))),
        })
    });
    app.part_mut::<Scene>().hold = hold;
    *app.part_mut::<Machines>() = Machines {
        name: |app, id| match scene(app) {
            Some(scene) if id == "box" => scene.name.clone(),
            _ => (Machines::default().name)(app, id),
        },
        asleep: |app, id| id == "box" && scene(app).is_some_and(|s| s.asleep),
        wake: |app, _, _, land| {
            if !waits(app, "wake") {
                land(app, Err(json!("the machine is not answering")), &mut Tx::default());
            }
        },
        call: |app, _, cmd, args, land| {
            if !waits(app, cmd) {
                app.call(cmd, args, land);
            }
        },
        ..Machines::default()
    };
    app.stage(PAGE, page);
}

fn setup(app: &mut App) {
    world(app, None, |_, _, _| None);
}

/// [`setup`] with the tab already up, for a scene that is some way into it.
fn opened(app: &mut App) -> &mut state::Tab {
    setup(app);
    state::open(app, None);
    state::tab(app).expect("just opened")
}

fn form(app: &mut App, harness: Harness, provider: Option<&str>, auth: Option<&str>) {
    opened(app);
    let (provider, reauth) = (provider.map(String::from), auth.is_some());
    state::start_form(app, Form::new(harness, provider, auth.map(String::from), reauth));
    app.stage(SHORT, page);
}

fn shown(app: &mut App) -> &mut Form {
    let tab = state::tab(app).expect("the tab is open");
    tab.form.as_mut().expect("the form is up")
}

fn menu(app: &mut App, key: &str) {
    app.open_menu(key, At::Key(key.into(), Side::Bottom));
}

fn add_menu(app: &mut App) {
    state::open(app, None);
    state::read_registry(app);
    menu(app, "accounts/add-agent");
    app.stage(SHORT, page);
}

fn custom(app: &mut App, command: &str) {
    let acp = &mut opened(app).acp;
    (acp.dialog, acp.command) = (true, TextEdit::new(command));
    app.stage(WINDOW, page);
}

/// GitHub's section with no agent above it.
fn github(app: &mut App, answer: fn(&str) -> Option<Reply>) {
    if state::tab(app).is_none() {
        setup(app);
    }
    app.answer_with(
        &["agent_accounts", "agent_availability", "recheck_gh", "get_integrations"],
        move |cmd, _| {
            if let Some(reply) = answer(cmd) {
                return reply;
            }
            match cmd {
                "recheck_gh" => Ok(json!(true)),
                _ => Ok(json!([])),
            }
        },
    );
    app.stage((760.0, 420.0), page);
}

/// A second machine, and the tab about it.
fn on_box(app: &mut App, name: &str, asleep: bool, hold: Option<Hold>) {
    world(app, hold, |_, _, _| None);
    state::state(app).machines = vec![Machine {
        id: "box".into(),
        cloud: asleep,
    }];
    let scene = app.part_mut::<Scene>();
    (scene.name, scene.asleep) = (name.into(), asleep);
    state::open(app, None);
    state::set_server(app, "box");
    app.stage(SHORT, page);
}

fn bots(app: &mut App) {
    let bot = |id: &str, name: &str, on: bool| {
        json!({
            "id": id, "name": name, "path": format!("/home/ada/.dray/bots/{id}"),
            "created": "2025-12-01T09:00:00Z", "autoMerge": on,
        })
    };
    setup(app);
    app.store.land_bots(json!([
        bot("developer", "Developer", true),
        bot("reviewer", "Reviewer", false),
    ]));
    state::open(app, None);
    app.stage(SHORT, page);
}

fn long_words(cmd: &str, _: &Value, data: &Value) -> Option<Reply> {
    let mut agents = data["agents"].clone();
    let long = "a very long organisation name that nobody would type twice ".repeat(3);
    agents[0]["accounts"][0]["detail"] = json!(long);
    agents[1]["accounts"][0]["label"] = json!(long);
    agents[2]["error"] = json!(long);
    (cmd == "agent_accounts").then_some(Ok(agents))
}

fn main() {
    snapshot::run(&[
        ("list", setup),
        ("bots", bots),
        ("bots-refused", |app| {
            bots(app);
            state::set_auto_merge(app, "reviewer", true);
        }),
        ("switched-off", |app| {
            setup(app);
            app.prefs.set("ade.disabledAgents", json!(["codex", "fx", "acp:goose"]));
        }),
        ("last-one-on", |app| {
            setup(app);
            let off = ["codex", "pi", "omp", "fx", "grok", "opencode", "antigravity"];
            app.prefs.set("ade.disabledAgents", json!(off));
        }),
        ("loading", |app| {
            world(app, Some(|cmd| cmd == "agent_accounts"), |_, _, _| None);
            app.stage(SHORT, page);
        }),
        ("failed", |app| {
            opened(app);
            app.answer_with(&["agent_accounts"], |_, _| Err(json!("The agents could not be asked.")));
            state::refresh(app);
        }),
        ("menu", |app| {
            opened(app);
            menu(app, "account/codex:/more");
        }),
        ("confirm", |app| opened(app).confirming = Some("codex:".into())),
        ("add-menu", |app| {
            setup(app);
            add_menu(app);
        }),
        ("add-menu-loading", |app| {
            world(app, Some(|cmd| cmd == "acp_registry"), |_, _, _| None);
            add_menu(app);
        }),
        ("add-menu-failed", |app| {
            world(app, None, |cmd, _, _| {
                (cmd == "acp_registry").then(|| Err(json!("The registry could not be reached.")))
            });
            add_menu(app);
        }),
        ("custom", |app| custom(app, "")),
        ("custom-saving", |app| {
            custom(app, "my-agent acp");
            app.part_mut::<Scene>().hold = Some(|_| true);
            state::add_custom_agent(app);
        }),
        ("custom-refused", |app| {
            custom(app, "my-agent acp");
            state::add_custom_agent(app);
        }),
        ("form-claude", |app| {
            form(app, Harness::ClaudeCode, None, Some("claudeai"))
        }),
        ("form-key", |app| {
            form(app, Harness::ClaudeCode, None, Some("claudeai"));
            shown(app).auth = Some("api_key".into());
        }),
        ("form-pi", |app| {
            form(app, Harness::Pi, Some("openrouter"), Some("api_key"))
        }),
        ("form-pi-open", |app| {
            form(app, Harness::Pi, Some("openrouter"), Some("api_key"));
            menu(app, "form/provider");
        }),
        ("form-pi-new", |app| form(app, Harness::Pi, None, None)),
        ("form-pi-custom", |app| {
            form(app, Harness::Pi, Some(state::CUSTOM_PROVIDER), None);
            shown(app).typed = TextEdit::new("moonshotai");
            shown(app).auth = Some("api_key".into());
            shown(app).key.text = "not-a-real-key".into();
        }),
        ("form-by-name", |app| {
            form(app, Harness::Omp, None, None);
            shown(app).auth = Some("api_key".into());
        }),
        ("form-run-failed", |app| {
            form(app, Harness::ClaudeCode, None, Some("claudeai"));
            state::run_form(app);
        }),
        ("form-narrow", |app| {
            form(app, Harness::Pi, Some("openrouter"), Some("api_key"));
            app.stage((390.0, 640.0), narrow);
        }),
        ("gh-missing", |app| {
            github(app, |cmd| (cmd == "recheck_gh").then_some(Ok(json!(false))))
        }),
        ("gh-out", |app| {
            github(app, |cmd| (cmd == "get_integrations").then(|| Ok(json!({}))));
        }),
        ("gh-refused", |app| {
            github(app, |cmd| (cmd == "get_integrations").then(|| Ok(json!({}))));
            state::open(app, None);
            // Every read after the first, the one the window's focus asks for too.
            github(app, |cmd| {
                (cmd == "recheck_gh").then(|| Err(json!("gh did not answer in time.")))
            });
            state::refresh(app);
        }),
        ("servers", |app| {
            on_box(app, "The build box under the stairs", false, None);
            menu(app, "accounts/server");
        }),
        ("starting", |app| {
            on_box(app, "Build box", true, Some(|cmd| cmd == "wake"))
        }),
        ("start-failed", |app| on_box(app, "Build box", true, None)),
        ("install", |app| {
            on_box(app, "Build box", false, None);
            app.stage((480.0, 1100.0), install);
        }),
        ("long", |app| {
            world(app, None, long_words);
            app.stage((390.0, 1500.0), narrow);
        }),
    ]);
}
