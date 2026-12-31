//! `./snap pickers`

use part_pickers::{AgentUpdate, Library, Pickers, State};
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::{Model, ModelId, default_model_for, models_for};
use ui_base::kit::{At, grow};
use ui_base::rune::{El, Side, TextEdit, Tx, col, row};
use ui_base::store::fixture::event_json;
use ui_base::{App, ModelPick, Page, Place, Value, fixture, json, snapshot};

const MODEL: &str = "composer/model";
const STANCE: &str = "composer/stance";

/// What an agent lists, by its wire name.
fn models(harness: &str) -> Vec<Model> {
    let row = |id: &str, provider: &str, efforts: &[&str], fast: bool| {
        json!({
            "id": id, "label": id.rsplit('/').next(), "arg": id, "provider": provider, "efforts": efforts,
            "defaultEffort": efforts.contains(&"high").then_some("high"), "supportsFast": fast, "acceptsImages": true,
        })
    };
    let all = ["low", "medium", "high"];
    let list = match harness {
        "fx" => json!([
            row("anthropic/claude-opus-5", "gateway", &all, true),
            row("openai/gpt-5.6-sol", "gateway", &all, false),
            row("spacexai/grok-4.6", "gateway", &[], false),
            row("moonshotai/a-model-with-a-very-long-name-indeed", "gateway", &[], false),
        ]),
        "pi" => json!([
            row("anthropic/claude-opus-5", "anthropic", &all, false),
            row("anthropic/claude-haiku-5", "anthropic", &all, false),
            row("xai/grok-4.6", "xai", &all, false),
            row("xai/grok-code", "xai", &[], false),
        ]),
        "opencode" => json!([]),
        name => {
            let harness = serde_json::from_value(json!(name)).expect("an agent");
            return models_for(harness);
        }
    };
    serde_json::from_value(list).expect("models")
}

fn stage(app: &mut App) {
    app.use_parts(&[&Pickers]);
    let agents = |on: &[&str]| -> Value {
        let agent = |id: &&str| json!({ "harness": id, "available": *id != "codex", "label": id });
        on.iter().map(agent).collect()
    };
    let all = [
        "claude_code",
        "codex",
        "pi",
        "omp",
        "fx",
        "grok",
        "opencode",
        "antigravity",
    ];
    let agents = agents(&all);
    app.answer_with(
        &["list_models", "agent_availability", "recheck_agent"],
        move |cmd, args| {
            Ok(match cmd {
                "list_models" => json!(models(args["harness"].as_str().unwrap_or_default())),
                "agent_availability" => agents.clone(),
                _ => Value::Null,
            })
        },
    );
    fixture::world(app);
    app.chats(|store| store.read_agents("local"));
    app.stage((560.0, 520.0), page);
}

fn page(app: &App) -> El {
    let bar = row()
        .w_full()
        .items_center()
        .gap(2.0)
        .children(app.draw(Place::ComposerModel(None)))
        .children(app.draw(Place::ComposerStance(None)));
    let hint = row().w_full().child(grow()).children(app.draw(Place::AgentUpdate));
    let column = col().w_full().h_full().padding(16.0).gap(8.0);
    column.fill(app.look().c.background).child(bar).child(hint)
}

fn on(app: &mut App, harness: Harness, model: &str) {
    stage(app);
    app.chats(|store| {
        store.set_harness(harness);
        store.load_models();
        if !model.is_empty() {
            store.set_model(ModelId::new(model), None);
        }
    });
    let list = models(&harness.wire_name());
    ui_base::shortlist::seed_stars(app, harness, &list);
}

fn open(app: &mut App, id: &str) {
    app.open_menu(id, At::Key(id.into(), Side::Bottom));
}

fn effort_menu(app: &mut App) {
    on(app, Harness::ClaudeCode, "opus");
    app.chats(|store| store.set_fast(true));
    open(app, MODEL);
    app.menu.as_mut().expect("open").sub = Some("opus".into());
}

fn star(app: &mut App, harness: Harness, ids: &[&str]) {
    for id in ids {
        ui_base::shortlist::toggle_star(app, harness, &ModelId::new(*id));
    }
}

fn fx(app: &mut App) {
    on(app, Harness::Fx, "anthropic/claude-opus-5");
    star(app, Harness::Fx, &["moonshotai/a-model-with-a-very-long-name-indeed"]);
    open(app, MODEL);
}

fn pi(app: &mut App) {
    on(app, Harness::Pi, "xai/grok-4.6");
    star(app, Harness::Pi, &["anthropic/claude-opus-5", "xai/grok-code"]);
    open(app, MODEL);
}

fn library(app: &mut App, query: &str) {
    on(app, Harness::Pi, "");
    star(app, Harness::Pi, &["anthropic/claude-opus-5"]);
    let mut library = Library::new(MODEL);
    library.query = TextEdit::new(query);
    app.stage((1200.0, 800.0), page);
    app.part_mut::<State>().library = Some(library);
}

/// A task mid-turn on Codex, which takes no pick until it ends.
fn locked(app: &mut App) {
    on(app, Harness::Codex, "");
    app.nav.page = Page::Task;
    app.nav.session = Some("working".into());
    app.chats(|_| ());
    app.chats(|store| store.set_harness(Harness::Codex));
}

fn updates(app: &mut App, auto: bool) -> &mut part_pickers::Updates {
    on(app, Harness::ClaudeCode, "opus");
    app.prefs.set("ade.autoUpdateAgents", auto);
    let updates = &mut app.part_mut::<State>().updates;
    updates.known = vec![AgentUpdate {
        harness: Harness::ClaudeCode,
        label: "Claude Code".into(),
        latest: "2.1.354".into(),
    }];
    updates
}

fn main() {
    snapshot::run(&[
        ("trigger", |app| on(app, Harness::ClaudeCode, "opus")),
        ("efforts", effort_menu),
        ("fx", fx),
        ("providers", pi),
        ("missing", |app| {
            on(app, Harness::OpenCode, "");
            open(app, MODEL);
        }),
        ("signed-out", |app| {
            on(app, Harness::ClaudeCode, "opus");
            open(app, "bot-form/model");
            app.stage((560.0, 520.0), |app| {
                let bar = row()
                    .w_full()
                    .children(app.draw(Place::ModelPicker("local", &[Harness::Codex, Harness::Pi])));
                col().w_full().h_full().padding(16.0).child(bar)
            });
        }),
        ("unlisted", |app| {
            on(app, Harness::Pi, "");
            open(app, MODEL);
        }),
        ("stance", |app| {
            on(app, Harness::ClaudeCode, "opus");
            open(app, STANCE);
        }),
        ("locked", locked),
        ("library", |app| library(app, "")),
        ("library-miss", |app| library(app, "gemini")),
        ("start", |app| {
            stage(app);
            open(app, "start/model");
            app.stage((560.0, 520.0), |app| {
                let pick = ModelPick {
                    harness: Harness::Codex,
                    model: default_model_for(Harness::Codex).unwrap_or_default(),
                    effort: None,
                    fast: false,
                };
                let bar = row()
                    .w_full()
                    .children(app.draw(Place::StartModel(&pick, ui_base::servers::LOCAL)));
                col().w_full().h_full().padding(16.0).child(bar)
            });
        }),
        ("update", |app| {
            updates(app, false);
        }),
        ("updating", |app| {
            updates(app, false).running = Some(Harness::ClaudeCode);
        }),
        ("updated", |app| {
            updates(app, false).done = Some(Harness::ClaudeCode);
        }),
        ("update-failed", |app| {
            let why = "npm error code EACCES, permission denied";
            updates(app, false).failed.insert(Harness::ClaudeCode, why.into());
        }),
        ("fast-refused", |app| {
            on(app, Harness::ClaudeCode, "opus");
            app.nav.page = Page::Task;
            app.nav.session = Some("done".into());
            app.store.open("done").load = ui_base::store::Load::Ready;
            app.chats(|_| ());
            let note = json!({ "type": "fast_mode_notice", "text": "Fast mode disabled · usage credits exhausted" });
            app.server_event("agent_event", event_json("done", "n", 90, note), &mut Tx::default());
            app.chats(|store| {
                store.set_model(ModelId::new("opus"), None);
                store.set_fast(true);
            });
            open(app, MODEL);
        }),
    ]);
}
