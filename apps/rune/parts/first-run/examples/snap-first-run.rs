//! `./snap first-run`: every step as React's own demo page has it
//! (`demo/onboarding-bot.html`), and the states between.

use part_first_run::{FirstRun, Step, advance, hold, name, press, start};
use rune::Key;
use ui_base::snapshot::WAITING;
use ui_base::{App, Place, Reply, Value, json, snapshot};

const CALLS: [&str; 16] = [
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

const AGENTS: [&str; 8] = [
    "claude_code",
    "codex",
    "pi",
    "omp",
    "fx",
    "grok",
    "opencode",
    "antigravity",
];

/// The machine and the reader the pages are drawn for.
#[derive(Clone, Copy)]
struct World {
    agents: usize,
    /// The project has issues and pull requests open.
    busy: bool,
    known: bool,
    /// A colour in no slot of the palette.
    bare: bool,
    refuses: bool,
    many: bool,
    looking: bool,
}

const DEMO: World = World {
    agents: 3,
    busy: true,
    known: true,
    bare: false,
    refuses: false,
    many: false,
    looking: false,
};

const DAY: i64 = 86_400;

const LONG: [(&str, &str, &str); 5] = [
    ("a", "DeepSeek V4 Terminus Thinking (experimental)", "openrouter"),
    ("b", "Qwen4 Coder Next 480B Instruct", "openrouter"),
    ("c", "Mistral Medium 4 Vibe Preview", "openrouter"),
    ("d", "Llama 5 Maverick 400B Turbo", "openrouter"),
    ("e", "Kimi K3", "openrouter"),
];

fn models(harness: &str) -> Value {
    let model = |(id, label, provider): &(&str, &str, &str)| {
        json!({
            "id": id, "label": label, "provider": provider, "secondary": false, "efforts": [],
            "defaultEffort": null, "arg": id, "acceptsImages": true, "supportsFast": false,
        })
    };
    let list: &[(&str, &str, &str)] = match harness {
        "claude_code" => &[
            ("opus", "Opus 5.5", "anthropic"),
            ("sonnet", "Sonnet 5.5", "anthropic"),
            ("haiku", "Haiku 5.5", "anthropic"),
        ],
        "codex" => &[
            ("gpt-6.2-sol", "GPT-6.2-Sol", "openai"),
            ("gpt-6.2-luna", "GPT-6.2-Luna", "openai"),
            ("gpt-6.2-terra", "GPT-6.2-Terra", "openai"),
        ],
        "pi" => &[
            ("gpt-6.2-sol", "GPT-6.2-Sol", "openai-codex"),
            ("claude-opus-5-5", "Claude Opus 5.5", "anthropic"),
            ("kimi-k3", "Kimi K3", "openrouter"),
        ],
        "fx" => &[("gpt-5.6-sol", "GPT-5.6-Sol", "gateway")],
        "omp" => &LONG,
        "grok" => &[("grok-4.7", "Grok 4.7", "xai")],
        _ => &[],
    };
    list.iter().map(model).collect()
}

fn pull(number: u32, title: &str) -> Value {
    json!({
        "repo": "maya-k/pennant",
        "mark": { "number": number, "headRefName": "x", "state": "OPEN", "listing": { "title": title } },
    })
}

fn issue(number: u32, title: &str) -> Value {
    json!({ "identifier": format!("maya-k/pennant#{number}"), "title": title })
}

impl World {
    fn answer(self, cmd: &str, args: &Value) -> Reply {
        let now = ui_base::App::bare().now / 1000;
        Ok(match cmd {
            "list_bots" => {
                let avatar = if self.bare {
                    json!({ "shape": "round", "hue": 137 })
                } else {
                    json!({ "shape": "round", "hue": 250, "colour": "white" })
                };
                json!([{ "id": "b1", "name": "Dray Bot", "avatar": avatar, "welcome": "x" }])
            }
            "edit_bot" if self.refuses => return Err(json!("Another bot is already named Max.")),
            "edit_bot" => json!({ "id": "b1", "name": args["name"], "avatar": args["avatar"] }),
            "account_state" => json!({ "user": null }),
            "get_integrations" if self.known => {
                json!({ "github": { "userId": "maya-k", "userName": "Maya Kowalski" } })
            }
            "agent_accounts" => (AGENTS.iter().enumerate())
                .map(|(i, harness)| {
                    let accounts = if i < self.agents {
                        json!([{ "label": harness, "state": "logged_in" }])
                    } else {
                        json!([])
                    };
                    json!({ "harness": harness, "label": harness, "installed": true, "accounts": accounts })
                })
                .collect(),
            "list_models" => models(args["harness"].as_str().unwrap_or_default()),
            "list_projects" => json!([{
                "path": "/Users/maya/pennant",
                "name": if self.many { "a-project-with-a-name-far-too-long-for-the-line" } else { "pennant" },
                "remote": "github.com/maya-k/pennant", "lastSelected": "2026-02-01T00:00:00Z",
            }]),
            "github_repos" => json!([
                { "slug": "maya-k/pennant", "path": "/Users/maya/pennant" },
                { "slug": "maya-k/ledger-api", "path": null },
                { "slug": "maya-k/site", "path": null },
            ]),
            "list_issues" if self.looking => return WAITING,
            "list_issues" if self.busy => json!([
                issue(241, "Invoice PDF cuts off long line items"),
                issue(238, "Add Euro and Pound to the currency picker"),
                issue(236, "Dunning email shows the wrong due date"),
            ]),
            "pr_search" if self.busy => json!({ "prs": [
                pull(244, "Stream the CSV export instead of building it in memory"),
                pull(239, "Retry failed payments on a backoff schedule"),
            ] }),
            "work_suggestions" => json!([
                { "title": "Finish the csv streaming work", "detail": "csv-streaming", "at": now - 2 * DAY, "prompt": "x" },
                { "title": "Test the latest change: Retry failed payments on a schedule", "detail": "main", "at": now - DAY, "prompt": "x" },
                { "title": "Clear the 3 TODOs in invoice-pdf.tsx", "detail": "invoice-pdf.tsx", "at": null, "prompt": "x" },
            ]),
            "import_scan" => {
                let project = |name: &str, agents: Value| json!({ "path": format!("/Users/demo/code/{name}"), "name": name, "agents": agents });
                let count = |harness: &str, count: u32| json!({ "harness": harness, "count": count });
                let mut found = vec![
                    project("pennant", json!([count("claude_code", 20), count("codex", 6)])),
                    project("ledger-api", json!([count("claude_code", 12), count("pi", 3)])),
                    project("invoice-pdf", json!([count("codex", 2)])),
                ];
                if self.many {
                    let long = "a-project-with-a-name-far-too-long-to-fit-in-the-row-it-is-drawn-on-even-in-a-wide-window-like-this-one";
                    found.push(project(long, json!(AGENTS.map(|a| count(a, 1)))));
                    found.extend((1..40).map(|i| project(&format!("archive-{i}"), json!([count("grok", i)]))));
                }
                json!(found)
            }
            "import_sessions" if self.refuses => return Err(json!("The disk is full.")),
            "import_sessions" => return WAITING,
            _ => Value::Null,
        })
    }
}

fn begin(app: &mut App, world: World) {
    app.use_parts(&[&FirstRun]);
    app.answer_with(&CALLS, move |cmd, args| world.answer(cmd, args));
    size(app, (1200.0, 800.0));
    start(app);
}

fn size(app: &mut App, size: (f32, f32)) {
    app.stage(size, |app| app.draw(Place::Cover).unwrap_or_else(rune::el));
}

fn at(app: &mut App, world: World, step: Step) {
    begin(app, world);
    name(app, "Max");
    hold(app, step);
}

/// A key, and everything it moves landed.
fn key(app: &mut App, key: Key) {
    press(app, key);
    advance(app, 9.0);
}

fn main() {
    snapshot::run(&[
        ("face", |app| at(app, DEMO, Step::Face)),
        ("face-rising", |app| {
            begin(app, DEMO);
            advance(app, 0.15);
        }),
        ("face-sliding", |app| {
            at(app, DEMO, Step::Face);
            press(app, Key::Right);
            advance(app, 0.15);
        }),
        ("face-stranger", |app| {
            let world = World { known: false, ..DEMO };
            at(app, world, Step::Face);
            key(app, Key::Left);
        }),
        ("face-narrow", |app| {
            at(app, DEMO, Step::Face);
            size(app, (720.0, 480.0));
        }),
        ("colour", |app| at(app, DEMO, Step::Colour)),
        ("colour-picked", |app| {
            at(app, DEMO, Step::Colour);
            for _ in 0..4 {
                key(app, Key::Right);
            }
        }),
        ("colour-fading", |app| {
            at(app, DEMO, Step::Colour);
            press(app, Key::Left);
            advance(app, 0.1);
        }),
        ("colour-bare", |app| at(app, World { bare: true, ..DEMO }, Step::Colour)),
        ("name", |app| at(app, DEMO, Step::Name)),
        ("name-empty", |app| {
            at(app, DEMO, Step::Name);
            name(app, "");
        }),
        ("name-refused", |app| {
            at(app, World { refuses: true, ..DEMO }, Step::Name);
            key(app, Key::Enter);
        }),
        ("harness", |app| at(app, DEMO, Step::Harness)),
        ("harness-providers", |app| {
            at(app, DEMO, Step::Harness);
            key(app, Key::Left);
        }),
        ("harness-fx", |app| {
            at(app, World { agents: 5, ..DEMO }, Step::Harness);
            key(app, Key::Left);
        }),
        ("harness-all", |app| at(app, World { agents: 8, ..DEMO }, Step::Harness)),
        ("harness-long", |app| {
            let ids = LONG.map(|(id, ..)| id);
            app.prefs.set("ade.starredModelsByHarness", json!({ "omp": ids }));
            at(app, World { agents: 4, ..DEMO }, Step::Harness);
            size(app, (720.0, 480.0));
            key(app, Key::Left);
        }),
        ("import", |app| at(app, DEMO, Step::Import)),
        ("import-some", |app| {
            at(app, DEMO, Step::Import);
            key(app, Key::Text(" ".into()));
            key(app, Key::Down);
        }),
        ("import-busy", |app| {
            at(app, DEMO, Step::Import);
            key(app, Key::Enter);
        }),
        ("import-failed", |app| {
            at(app, World { refuses: true, ..DEMO }, Step::Import);
            key(app, Key::Enter);
        }),
        ("import-many", |app| at(app, World { many: true, ..DEMO }, Step::Import)),
        ("task", |app| at(app, DEMO, Step::Task)),
        ("task-switching", |app| {
            at(app, DEMO, Step::Task);
            part_first_run::switch_project(app);
        }),
        ("task-ideas", |app| at(app, World { busy: false, ..DEMO }, Step::Task)),
        ("task-looking", |app| {
            at(app, World { looking: true, ..DEMO }, Step::Task)
        }),
        ("task-long", |app| at(app, World { many: true, ..DEMO }, Step::Task)),
        ("task-narrow", |app| {
            at(app, DEMO, Step::Task);
            size(app, (720.0, 480.0));
        }),
    ]);
}
