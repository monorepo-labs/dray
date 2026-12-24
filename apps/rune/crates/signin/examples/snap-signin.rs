//! `./snap signin`

use rune::{El, Side};
use ui_base::dray_core::harness::Harness;
use ui_base::kit::At;
use ui_base::{App, Value, json, snapshot};
use ui_signin::method::{KeyPick, WIDE, key_field, method_choice, picker};
use ui_signin::{AuthOption, LOCAL, Machines, Release, SignInAgent, SignInChoices, dialog, method};

const DIALOG: (f32, f32) = (1200.0, 800.0);
const LINK: &str = "https://example.com/login";

fn choices_of(harness: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("../fixtures/choices.json")).unwrap();
    all[harness].clone()
}

/// Answers a sign-in's calls. One it has no answer for is left waiting, as a
/// login on its page is.
fn answers(app: &mut App) {
    app.part_mut::<Machines>().call = |app, server, cmd, args, land| {
        let asked = args["agent"].as_str().unwrap_or_default().to_string();
        let reply = match cmd {
            "agent_sign_in_choices" => match choices_of(args["harness"].as_str().unwrap_or_default()) {
                Value::Null => Ok(json!({ "options": [], "providers": [] })),
                known => Ok(known),
            },
            "agent_availability" => Ok(json!([])),
            "agent_login_start" if server == "old" => Err(json!("unknown command agent_login_start")),
            "agent_login_start" if asked == "claude" => Ok(json!({ "url": LINK })),
            "agent_login_start" => Ok(json!({ "url": LINK, "code": "2F14-494A" })),
            "agent_login_finish" => Err(json!("That code didn't work. Copy it again from the page.")),
            _ => return,
        };
        land(app, reply, &mut rune::Tx::default());
    };
}

fn signing_in(app: &mut App, server: &str, agent: SignInAgent) {
    app.stage(DIALOG, |app| {
        dialog::float(app, "scene");
        rune::el()
    });
    dialog::open(app, "scene", server, agent, |_, _, _, _| ());
}

fn pick_key(app: &mut App) {
    dialog::pick(app, "scene", |pick| {
        pick.method = Some(AuthOption {
            id: "api_key".into(),
            needs_key: true,
            ..AuthOption::default()
        });
        pick.provider = Some("anthropic".into());
        pick.key = rune::TextEdit::new("sk-not-a-key");
    });
}

fn form(app: &App, wide: bool) -> El {
    let look = app.look();
    let choices: SignInChoices = serde_json::from_value(choices_of("pi")).unwrap();
    let option = |id: &str, label: &str, hint: &str| AuthOption {
        id: id.into(),
        label: label.into(),
        hint: Some(hint.into()),
        ..AuthOption::default()
    };
    let options = [
        option("oauth", "Sign in", "Uses your Claude Pro or Max plan"),
        option("api_key", "API key", "Billed by the provider, per token"),
    ];
    let nothing: ui_signin::method::Pick = std::rc::Rc::new(|_, _, _| ());
    let pick = KeyPick::default();
    let provider = app.menu("provider").map(|_| "anthropic");
    let card = rune::col()
        .gap(12.0)
        .padding(12.0)
        .radius(ui_base::radius::XL)
        .fill(look.c.card)
        .child(picker(
            app,
            "provider",
            "Provider",
            provider,
            "Pick a provider",
            &choices.providers,
            wide,
            nothing.clone(),
        ))
        .children(method_choice(
            app,
            "method",
            &options,
            Some("api_key"),
            Some("oauth"),
            true,
            wide,
            nothing,
        ))
        .child(key_field(
            app,
            "key",
            &pick.key,
            "Stored by pi, not by Dray",
            wide,
            false,
            std::rc::Rc::new(|_| None),
            std::rc::Rc::new(|_, _| ()),
        ));
    rune::col().w_full().padding(24.0).child(card.w_full())
}

fn main() {
    snapshot::run(&[
        ("code", |app| {
            answers(app);
            signing_in(app, LOCAL, SignInAgent::Claude);
        }),
        ("starting", |app| {
            answers(app);
            method::want_choices(app, Harness::ClaudeCode);
            app.part_mut::<Machines>().call = |_, _, _, _, _| ();
            signing_in(app, LOCAL, SignInAgent::Claude);
        }),
        ("device-code", |app| {
            answers(app);
            signing_in(app, LOCAL, SignInAgent::Gh);
        }),
        ("key", |app| {
            answers(app);
            signing_in(app, LOCAL, SignInAgent::Pi);
        }),
        ("key-picked", |app| {
            answers(app);
            signing_in(app, LOCAL, SignInAgent::Pi);
            pick_key(app);
        }),
        ("providers", |app| {
            answers(app);
            signing_in(app, LOCAL, SignInAgent::Pi);
            pick_key(app);
            let id = "sign-in/scene/choice/provider";
            app.open_menu(id, At::Key(id.into(), Side::Bottom));
        }),
        ("failed", |app| {
            answers(app);
            method::want_choices(app, Harness::ClaudeCode);
            app.part_mut::<Machines>().call = |app, _, cmd, _, land| {
                if cmd == "agent_login_start" {
                    let said = "couldn't open a terminal for the sign-in: /home/ada/.local/share/a-path-far-too-long-for-one-line-of-this-dialog/claude";
                    land(app, Err(json!(said)), &mut rune::Tx::default());
                }
            };
            signing_in(app, LOCAL, SignInAgent::Claude);
        }),
        ("waking", |app| {
            answers(app);
            let machines = app.part_mut::<Machines>();
            machines.asleep = |_, _| true;
            machines.wake = |_, _, _, _| ();
            signing_in(app, "cloud", SignInAgent::Claude);
        }),
        ("wake-failed", |app| {
            answers(app);
            let machines = app.part_mut::<Machines>();
            machines.name = |_, _| "Cloud".into();
            machines.asleep = |_, _| true;
            machines.wake = |app, _, _, land| {
                land(
                    app,
                    Err(json!("the machine is out of hours for this month")),
                    &mut rune::Tx::default(),
                )
            };
            signing_in(app, "cloud", SignInAgent::Codex);
        }),
        ("installing", |app| {
            answers(app);
            app.part_mut::<Machines>().call = |app, _, cmd, _, land| {
                if cmd == "agent_availability" {
                    let all = json!([{ "harness": Harness::Grok, "available": false }]);
                    land(app, Ok(all), &mut rune::Tx::default());
                }
            };
            signing_in(app, LOCAL, SignInAgent::Grok);
        }),
        ("too-old", |app| {
            answers(app);
            let machines = app.part_mut::<Machines>();
            machines.name = |_, _| "build-box".into();
            machines.release = |_, _| Release {
                connected: true,
                restarting: false,
                version: Some("0.22.1".into()),
            };
            machines.update = |app, _, land| land(app, Ok(json!("current")), &mut rune::Tx::default());
            signing_in(app, "old", SignInAgent::Claude);
        }),
        ("form", |app| app.stage((640.0, 260.0), |app| form(app, 592.0 >= WIDE))),
        ("form-narrow", |app| app.stage((420.0, 320.0), |app| form(app, false))),
    ]);
}
