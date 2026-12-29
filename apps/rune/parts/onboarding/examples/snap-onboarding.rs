//! `./snap onboarding`: the welcome at moments of its own, and setup in every state.

use part_onboarding::{Os, Step, hold, launch, song};
use rune::Tx;
use ui_base::{App, Place, Value, json, snapshot, snapshot::WAITING};

const AGENTS: [(&str, &str); 8] = [
    ("claude_code", "Claude Code"),
    ("codex", "Codex"),
    ("pi", "pi"),
    ("omp", "omp"),
    ("fx", "fx"),
    ("grok", "Grok Build"),
    ("opencode", "OpenCode"),
    ("antigravity", "Antigravity"),
];

const CALLS: [&str; 14] = [
    "add_agent_account",
    "agent_accounts",
    "agent_auth_options",
    "agent_availability",
    "agent_login_cancel",
    "agent_login_start",
    "agent_login_wait",
    "agent_sign_in_choices",
    "get_integrations",
    "install_agent",
    "install_gh",
    "recheck_gh",
    "run_agent_login",
    "track_onboarding",
];

/// Agents that are not installed, then those signed in; the rest want a sign-in.
struct Machine {
    missing: &'static [&'static str],
    ready: &'static [&'static str],
    gh: Gh,
}

#[derive(Clone, Copy, PartialEq)]
enum Gh {
    Missing,
    SignedOut,
    Ready,
}

const NEW: Machine = Machine {
    missing: &[
        "claude_code",
        "codex",
        "pi",
        "omp",
        "fx",
        "grok",
        "opencode",
        "antigravity",
    ],
    ready: &[],
    gh: Gh::Missing,
};
const MIXED: Machine = Machine {
    missing: &["pi", "omp", "grok", "antigravity"],
    ready: &["claude_code"],
    gh: Gh::SignedOut,
};
const READY: Machine = Machine {
    missing: &[],
    ready: &[
        "claude_code",
        "codex",
        "pi",
        "omp",
        "fx",
        "grok",
        "opencode",
        "antigravity",
    ],
    gh: Gh::Ready,
};

impl Machine {
    fn answer(&self, cmd: &str, args: &Value) -> Result<Value, Value> {
        let harness = args["harness"].as_str().unwrap_or_default();
        Ok(match cmd {
            "agent_accounts" => AGENTS
                .iter()
                .map(|(id, label)| {
                    let state = if self.ready.contains(id) {
                        "logged_in"
                    } else {
                        "logged_out"
                    };
                    json!({
                        "harness": id,
                        "label": label,
                        "installed": !self.missing.contains(id),
                        "accounts": [{ "label": label, "state": state }],
                    })
                })
                .collect(),
            "recheck_gh" => json!(self.gh != Gh::Missing),
            "get_integrations" => match self.gh {
                Gh::Ready => json!({ "github": { "name": "asha" } }),
                _ => json!({ "github": null }),
            },
            "agent_sign_in_choices" => match harness {
                "codex" => json!({
                    "options": [
                        { "id": "chatgpt", "label": "ChatGPT", "command": "codex login" },
                        { "id": "api_key", "label": "API key", "needsKey": true },
                    ],
                    "providers": [],
                }),
                _ => json!({ "options": [], "providers": [] }),
            },
            "agent_auth_options" => json!([{ "id": "login", "label": "Log in", "command": "login" }]),
            "agent_availability" => json!([]),
            "run_agent_login" | "track_onboarding" => Value::Null,
            "add_agent_account" => return Err(json!("That key was refused: it may have been revoked.")),
            "install_agent" if harness == "grok" => {
                return Err(json!("Grok Build install failed: the disk is full"));
            }
            "agent_login_start" => json!({ "url": "https://github.com/login/device", "code": "4F2A-9C1D" }),
            // Installing, for as long as the picture takes.
            _ => return WAITING,
        })
    }
}

fn begin(app: &mut App, machine: &'static Machine) {
    app.use_parts(&[&part_onboarding::Onboarding]);
    app.answer_with(&CALLS, |cmd, args| machine.answer(cmd, args));
    launch(app, true);
    song(app, true, false);
    size(app, (1200.0, 800.0));
}

fn size(app: &mut App, size: (f32, f32)) {
    app.stage(size, |app| app.draw(Place::Cover).unwrap_or_else(rune::el));
}

fn setup(app: &mut App, machine: &'static Machine) {
    begin(app, machine);
    hold(app, Step::Setup, 9.0, AGENTS.len());
}

fn welcome(app: &mut App, at: f32) {
    begin(app, &NEW);
    hold(app, Step::Welcome, at, 0);
}

fn press(app: &mut App, card: &str) {
    part_onboarding::press(app, card, &mut Tx::default());
}

fn main() {
    snapshot::run(&[
        ("welcome-wordmark", |app| welcome(app, 1.0)),
        ("welcome-light", |app| welcome(app, 2.05)),
        ("welcome-leaving", |app| welcome(app, 4.95)),
        ("welcome-rising", |app| welcome(app, 5.42)),
        ("welcome-text", |app| welcome(app, 7.0)),
        ("setup-checking", |app| {
            begin(app, &NEW);
            hold(app, Step::Setup, 9.0, 0);
        }),
        ("setup-revealing", |app| {
            begin(app, &MIXED);
            hold(app, Step::Setup, 9.0, 3);
        }),
        ("setup-new", |app| setup(app, &NEW)),
        ("setup-mixed", |app| {
            setup(app, &MIXED);
            for card in ["fx", "omp", "grok"] {
                press(app, card);
            }
        }),
        ("setup-ready", |app| setup(app, &READY)),
        ("setup-github-installing", |app| {
            setup(app, &NEW);
            press(app, "gh");
        }),
        ("setup-windows", |app| {
            begin(app, &MIXED);
            *app.part_mut::<Os>() = Os::Windows;
            launch(app, true);
            hold(app, Step::Setup, 9.0, AGENTS.len());
        }),
        // The window's narrowest.
        ("setup-narrow", |app| {
            setup(app, &MIXED);
            size(app, (720.0, 480.0));
        }),
        ("method", |app| {
            setup(app, &MIXED);
            press(app, "codex");
        }),
        ("method-key", |app| {
            setup(app, &MIXED);
            press(app, "codex");
            part_onboarding::pick_key(app, "sk-not-a-real-key");
        }),
        ("method-refused", |app| {
            setup(app, &MIXED);
            press(app, "codex");
            part_onboarding::pick_key(app, "sk-not-a-real-key");
            part_onboarding::save(app);
        }),
        ("github-sign-in", |app| {
            setup(app, &MIXED);
            press(app, "gh");
        }),
        ("music-muted", |app| {
            setup(app, &MIXED);
            song(app, true, true);
        }),
        ("music-over", |app| {
            setup(app, &MIXED);
            song(app, false, false);
        }),
    ]);
}
