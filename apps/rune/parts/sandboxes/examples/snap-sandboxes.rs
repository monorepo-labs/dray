//! `./snap sandboxes`

use part_sandboxes::Sandboxes;
use part_sandboxes::snap::{self, AnswerTo, answers_by};
use ui_base::cloud::SignInAgent;
use ui_base::kit::At;
use ui_base::rune::{El, Side, col, el};
use ui_base::snapshot::{Scene, run};
use ui_base::{Action, App, Place, Reply, Value, json};

type Answer = (&'static str, AnswerTo);

fn read(json: &str) -> Reply {
    Ok(serde_json::from_str(json).expect("a fixture"))
}

fn account(_: &Value) -> Reply {
    read(include_str!("../fixtures/boat_account.json"))
}

/// Boat connected, every agent of the fixture signed in, nothing behind.
const CONNECTED: [Answer; 11] = [
    ("sandbox_accounts", |v| {
        Ok(json!([{ "id": "boat", "provider": "boat", "account": account(v)? }]))
    }),
    ("sandbox_plugins", |_| {
        Ok(json!([{ "id": "cubicle", "name": "Cubicle" }]))
    }),
    ("latest_dray", |_| Ok(json!("0.36.0"))),
    ("boat_account", account),
    ("boat_sign_ins", |_| read(include_str!("../fixtures/sign_ins.json"))),
    ("acp_agents", |_| read(include_str!("../fixtures/acp_agents.json"))),
    ("boat_home", |_| Ok(home("0.36.0", false, Value::Null))),
    ("boat_sizes", |_| {
        Ok(json!({ "picked": "medium", "sizes": [
            { "id": "small", "name": "2 vCPU · 4 GB", "vcpu": 2, "memoryGb": 4 },
            { "id": "medium", "name": "4 vCPU · 8 GB", "vcpu": 4, "memoryGb": 8 },
            { "id": "large", "name": "8 vCPU · 16 GB", "vcpu": 8, "memoryGb": 16 },
        ] }))
    }),
    ("agent_sign_in_choices", |v| match v["harness"].as_str() {
        Some("claude_code") => read(include_str!("../fixtures/claude_choices.json")),
        Some("pi") => read(include_str!("../fixtures/pi_choices.json")),
        _ => Ok(json!({ "options": [], "providers": [] })),
    }),
    ("boat_sign_in_cancel", |_| Ok(Value::Null)),
    ("boat_home_connect", |_| Ok(json!("box"))),
];

fn home(dray: &str, updating: bool, error: Value) -> Value {
    json!({ "exists": true, "dray": dray, "updating": updating, "error": error, "agents": { "on": {}, "behind": [] } })
}

fn progress(agent: &str, state: &str, step: &str, more: Value) -> Value {
    let mut p = json!({ "agent": agent, "state": state, "step": step, "url": null, "code": null, "paste": false, "error": null, "expired": false });
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    p
}

/// The page read, with `own` answers over the connected ones.
fn page(app: &mut App, own: &[Answer]) {
    app.use_parts(&[&Sandboxes]);
    let mut answers: Vec<Answer> = own.to_vec();
    answers.extend(CONNECTED.iter().filter(|(cmd, _)| !own.iter().any(|(o, _)| o == cmd)));
    answers_by(app, &answers);
    app.stage((1200.0, 800.0), view);
    snap::open(app);
}

/// The tab where Settings puts it in a 1200px window, so a dialog and the React
/// app's own screenshot both line up with it.
fn view(app: &App) -> El {
    let tab = app.draw(Place::SettingsTab("sandboxes")).unwrap_or_else(el);
    col()
        .w_full()
        .h_full()
        .pl(428.0)
        .pt(44.0)
        .fill(app.look().sheet())
        .child(col().w(576.0).child(tab))
}

fn menu(app: &mut App, id: &str) {
    app.open_menu(id, At::Key(id.into(), Side::Bottom));
}

fn none(app: &mut App) {
    page(
        app,
        &[
            ("sandbox_accounts", |_| Ok(json!([]))),
            ("boat_account", |_| {
                Ok(json!({ "connected": false, "login": null, "org": null, "error": null }))
            }),
        ],
    );
}

fn sign_in(app: &mut App, agent: SignInAgent, start: AnswerTo) {
    page(app, &[("boat_sign_in_start", start)]);
    snap::sign_in(app, "boat", agent);
}

fn one(status: &str, release: &str) -> Value {
    json!([
        { "id": "vps", "name": "Hetzner", "on": true, "status": status, "release": release, "kind": "linux" },
        { "id": "mini", "name": "Mac mini", "on": true, "status": "connected", "release": "0.36.0", "kind": "mac" },
        { "id": "box", "name": "box", "on": true, "status": "connected", "release": "0.36.0", "cloud": true },
    ])
}

const SCENES: &[Scene] = &[
    ("empty", none),
    ("empty-add-menu", |app| {
        none(app);
        menu(app, "sandboxes/add");
    }),
    ("loading", |app| {
        page(
            app,
            &[
                ("sandbox_accounts", |_| Ok(json!([]))),
                ("boat_account", |_| Err(json!("timed out"))),
            ],
        );
    }),
    ("too-old", |app| {
        page(app, &[]);
        snap::servers(app, one("connected", "0.23.0"));
        app.cloud.set_boat_server("boat", "vps");
        answers_by(
            app,
            &[
                ("sandbox_accounts", |_| Ok(json!([]))),
                ("boat_account", |_| Err(json!("unknown command `boat_account`"))),
            ],
        );
        app.act(Action::OpenSettings("sandboxes"), &mut Default::default());
        snap::open(app);
    }),
    ("connected", |app| page(app, &[])),
    ("nothing-signed-in", |app| {
        page(
            app,
            &[("boat_sign_ins", |_| Ok(json!({}))), ("acp_agents", |_| Ok(json!([])))],
        );
    }),
    ("two-accounts", |app| {
        page(
            app,
            &[
                ("sandbox_accounts", |v| {
                    Ok(json!([
                        { "id": "boat", "provider": "boat", "account": account(v)? },
                        { "id": "boat-1a2b3c4d", "provider": "boat", "account": account(v)? },
                        { "id": "e2b", "provider": "e2b", "account": account(v)? },
                    ]))
                }),
                ("boat_account", |v| match v["provider"].as_str() {
                    Some("e2b") => Err(json!("timed out")),
                    Some(_) => Ok(
                        json!({ "connected": true, "login": "grace@acme.dev", "org": "Acme", "error": "Boat refused the key: it was revoked on 29 December" }),
                    ),
                    None => account(v),
                }),
                ("boat_sign_ins", |_| Ok(json!({}))),
                ("acp_agents", |_| Ok(json!([]))),
            ],
        );
    }),
    ("dray-behind", |app| {
        page(app, &[("boat_home", |_| Ok(home("0.35.0", false, Value::Null)))])
    }),
    ("agents-behind", |app| {
        page(
            app,
            &[("boat_home", |_| {
                Ok(json!({ "exists": true, "dray": "0.36.0", "updating": false, "error": null, "agents": null }))
            })],
        );
    }),
    ("updating", |app| {
        page(app, &[("boat_home", |_| Ok(home("0.35.0", true, Value::Null)))])
    }),
    ("action-failed", |app| {
        page(
            app,
            &[("boat_disconnect", |_| {
                Err(json!("Couldn't remove the key: the disk is full"))
            })],
        );
        snap::remove(app, "boat");
    }),
    ("long", |app| {
        page(
            app,
            &[
                ("sandbox_accounts", |_| {
                    Ok(
                        json!([{ "id": "boat", "provider": "boat", "account": { "connected": true, "org": "The Analytical Engine Company of London and Greater Manchester, Research Division", "login": "augusta.ada.king.countess.of.lovelace@analytical-engine.example" } }]),
                    )
                }),
                ("boat_account", |_| {
                    Ok(
                        json!({ "connected": true, "org": "The Analytical Engine Company of London and Greater Manchester, Research Division", "login": "augusta.ada.king.countess.of.lovelace@analytical-engine.example" }),
                    )
                }),
            ],
        );
    }),
    ("account-menu", |app| {
        page(app, &[]);
        menu(app, "sandboxes/more/boat");
    }),
    ("agent-menu", |app| {
        page(app, &[]);
        menu(app, "sandboxes/add-agent/boat");
    }),
    ("connect-choose", |app| {
        none(app);
        snap::connect(app, "e2b", None);
    }),
    ("connect-key", |app| {
        none(app);
        snap::connect(app, "boat", Some(""));
    }),
    ("connect-busy", |app| {
        none(app);
        snap::connect(app, "boat", Some("bk_live_1234567890"));
        snap::waiting(app);
    }),
    ("connect-refused", |app| {
        none(app);
        snap::connect(app, "boat", Some("bk_live_1234567890"));
        answers_by(app, &[("boat_connect", |_| Err(json!("Boat refused that key")))]);
        snap::submit(app);
    }),
    ("connect-servers", |app| {
        none(app);
        snap::servers(app, one("connected", "0.23.0"));
        snap::connect(app, "boat", Some(""));
        menu(app, "connect/server");
    }),
    ("connect-too-old", |app| {
        page(app, &[]);
        snap::servers(app, one("connected", "0.23.0"));
        app.cloud.set_boat_server("boat", "vps");
        app.answers(&[("sandbox_accounts", json!([]))]);
        snap::open(app);
        snap::connect(app, "boat", Some("bk_live_1234567890"));
    }),
    ("connect-plugin", |app| {
        none(app);
        app.act(Action::ConnectSandbox("cubicle".into()), &mut Default::default());
    }),
    ("signin-starting", |app| {
        sign_in(app, SignInAgent::Claude, |_| Err(json!("")));
        snap::waiting(app);
    }),
    ("signin-working", |app| {
        sign_in(app, SignInAgent::Codex, |_| {
            Ok(progress("codex", "working", "Creating sandbox", json!({})))
        })
    }),
    ("signin-paste", |app| {
        sign_in(app, SignInAgent::Claude, |_| {
            Ok(progress(
                "claude",
                "waiting",
                "Waiting for sign-in",
                json!({ "url": "https://claude.ai", "paste": true }),
            ))
        });
    }),
    ("signin-code", |app| {
        sign_in(app, SignInAgent::Gh, |_| {
            Ok(progress(
                "gh",
                "waiting",
                "Waiting for GitHub",
                json!({ "url": "https://github.com/login/device", "code": "9F2A-77C1" }),
            ))
        });
    }),
    ("signin-checking", |app| {
        sign_in(app, SignInAgent::Claude, |_| {
            Ok(progress(
                "claude",
                "checking",
                "Checking code",
                json!({ "url": "https://claude.ai", "paste": true }),
            ))
        });
    }),
    ("signin-done", |app| {
        sign_in(app, SignInAgent::Gh, |_| {
            Ok(progress("gh", "done", "Signed in", json!({})))
        })
    }),
    ("signin-failed", |app| {
        sign_in(app, SignInAgent::Codex, |_| {
            Ok(progress(
                "codex",
                "failed",
                "Installing Codex",
                json!({ "error": "npm error code ENOTFOUND: registry.npmjs.org could not be reached from this sandbox" }),
            ))
        });
    }),
    ("signin-expired", |app| {
        sign_in(app, SignInAgent::Claude, |_| {
            Ok(progress(
                "claude",
                "failed",
                "Waiting for sign-in",
                json!({ "error": "The link expired", "expired": true }),
            ))
        });
    }),
    ("signin-refused", |app| {
        sign_in(app, SignInAgent::Codex, |_| {
            Err(json!("Boat has no room for another sandbox"))
        })
    }),
    ("signin-key", |app| {
        sign_in(app, SignInAgent::Claude, |_| Err(json!("")));
        snap::pick_key(app, None, "sk-ant-123456");
    }),
    ("signin-provider", |app| {
        sign_in(app, SignInAgent::Pi, |_| Err(json!("")));
        snap::pick_key(app, None, "");
    }),
    ("signin-provider-menu", |app| {
        sign_in(app, SignInAgent::Pi, |_| Err(json!("")));
        snap::pick_key(app, Some("openai"), "");
        menu(app, "sign-in/provider");
    }),
    ("acp-waking", |app| {
        acp(app, &[("boat_home_connect", |_| Err(json!("Boat is out of machines")))])
    }),
    ("acp-starting", |app| {
        acp(
            app,
            &[("acp_agent_sign_in", |_| Err(json!("kiro exited with status 1")))],
        )
    }),
    ("acp-terminal", |app| {
        acp(
            app,
            &[("acp_agent_sign_in", |_| Ok(json!({ "command": "kiro login" })))],
        )
    }),
    ("acp-signed-in", |app| {
        acp(app, &[("acp_agent_sign_in", |_| Ok(json!({ "command": null })))])
    }),
];

fn acp(app: &mut App, own: &[Answer]) {
    let mut answers = own.to_vec();
    answers.push(("boat_home_acp_begin", |_| Ok(Value::Null)));
    page(app, &answers);
    snap::servers(app, one("connected", "0.36.0"));
    snap::acp(app, "boat");
}

fn main() {
    run(SCENES);
}
