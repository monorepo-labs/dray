//! `./snap bot-chat`

use part_bot_cards::BotCards;
use part_bot_chat::{BotChat, Pose, pose};
use part_cards::Cards;
use part_transcript::Transcript;
use ui_base::dray_core::events::ReplyRef;
use ui_base::kit::At;
use ui_base::rune::{El, Side, Tx, col};
use ui_base::store::Link;
use ui_base::store::fixture::{event_json, session};
use ui_base::{App, Place, Value, View, fixture, json, snapshot};
use ui_prs::PrData;

const CHAT: &str = "bot-chat";
const BASIC: &str = include_str!("../fixtures/basic.json");
const TALK: &str = include_str!("../fixtures/talk.json");
const LEARNED: &str = include_str!("../fixtures/learned.json");
const ROUTINES: &str = include_str!("../fixtures/routines.json");
const RUNS: &str = include_str!("../fixtures/runs.json");

const TASKS: [(&str, &str); 3] = [
    ("01a1d000-0000-7000-8000-000000000901", "Fix the flaky login test"),
    ("01a1d000-0000-7000-8000-000000000912", "New pricing page"),
    (
        "01a1d000-0000-7000-8000-000000000913",
        "Why does the sidebar jump when a pull request merges while the list is scrolled",
    ),
];

/// A bot's chat holding `log`, pairs of a time and what happened then, as events
/// named `e0` on.
fn chat(app: &mut App, log: &str, height: f32) {
    let log: Vec<(String, Value)> = serde_json::from_str(log).expect("a log");
    held(app, log, height);
}

fn held(app: &mut App, log: Vec<(String, Value)>, height: f32) {
    app.use_parts(&[&PrData, &BotCards, &Cards, &BotChat, &Transcript]);
    fixture::world(app);
    let bot = |id: &str, name: &str, hue: f32, colour: &str| {
        json!({ "id": id, "name": name, "path": format!("/home/ada/.dray/bots/{}", name.to_lowercase()),
            "created": "2025-12-01T09:00:00Z", "avatar": { "shape": "cloud", "hue": hue, "colour": colour } })
    };
    app.store.land_bots(json!([
        bot("bot", "Developer", 250.0, "blue"),
        bot("ops", "Ops", 150.0, "green")
    ]));
    for (id, title) in TASKS {
        app.store.sessions.push(session(id, title, "2026-01-01T09:00:00Z"));
    }
    app.answers(&[
        ("pr_marks", json!([])),
        ("mark_session_read", Value::Null),
        ("existing_files", json!([])),
        (
            "bot_learned_diff",
            json!({ "path": "AGENTS.md",
                "before": "# Developer\n\nJob: look after the app.\n",
                "after": "# Developer\n\nJob: look after the app.\n\n## Rules\n\n- Check the narrow pane before saying a change is done.\n" }),
        ),
    ]);
    let events = log.into_iter().enumerate().map(|(i, (at, p))| {
        let mut e = event_json(CHAT, &format!("e{i}"), i as u64, p);
        e["ts"] = format!("{at}:00Z").into();
        e
    });
    let mut snapshot = serde_json::to_value(app.store.session(CHAT)).expect("an entry");
    snapshot["events"] = events.collect();
    app.open(CHAT);
    app.store.land_transcript(CHAT, Ok(snapshot));
    app.stage((760.0, height), page);
}

fn page(app: &App) -> El {
    let page = col().w_full().h_full().fill(app.look().sheet());
    page.children(app.draw(Place::View(View::Chat, CHAT)))
}

fn says(app: &mut App, payload: Value) {
    let e = event_json(CHAT, "live", 900, payload);
    app.store.event("agent_event", &e);
}

fn block(kind: Value, text: &str) -> [Value; 2] {
    let block = json!({ "messageId": "m", "index": 0 });
    let key = if kind["type"] == "tool_use" {
        "partialJson"
    } else {
        "text"
    };
    let delta = if kind["type"] == "tool_use" {
        "input_delta"
    } else {
        "text_delta"
    };
    [
        json!({ "type": "delta", "delta": "block_start", "block": block, "blockType": kind }),
        json!({ "type": "delta", "delta": delta, "block": block, key: text }),
    ]
}

fn busy(app: &mut App) {
    let status = json!({ "sessionId": CHAT, "status": "in_progress" });
    app.store.event("session_status", &status);
}

fn basic(app: &mut App) {
    chat(app, BASIC, 760.0);
    busy(app);
}

fn talk(app: &mut App) {
    chat(app, TALK, 860.0);
}

fn learned(app: &mut App) {
    chat(app, LEARNED, 560.0);
}

/// A run of tasks started, one of memories and one of mixed lessons.
fn runs(app: &mut App) {
    chat(app, RUNS, 860.0);
}

/// Routines that did not get through, the last of them deleted since.
fn routines(app: &mut App) {
    chat(app, ROUTINES, 560.0);
    app.routines = vec!["scan".into(), "digest".into()];
}

/// Mid-turn, with one block open.
fn writing(app: &mut App, kind: Value, text: &str) {
    chat(app, LEARNED, 560.0);
    says(app, json!({ "type": "user_message", "text": "What did you change?" }));
    busy(app);
    block(kind, text).into_iter().for_each(|p| says(app, p));
}

fn welcome(app: &mut App) {
    chat(app, BASIC, 420.0);
    app.store.land_bots(json!([{
        "id": "new", "name": "Developer", "path": "/home/ada/.dray/bots/new", "created": "2026-01-01T09:00:00Z",
        "greeting": ["Hi, I'm Developer. I look after your repos: ask me for a fix and I start a task for it.",
            "What should we start with?\n\n1. A bug you know of\n2. Your open pull requests"],
    }]));
    app.nav.new_bot = Some("new".into());
    app.stage((760.0, 300.0), |app| {
        let page = col().w_full().h_full().fill(app.look().sheet());
        page.children(app.draw(Place::Welcome))
    });
}

fn main() {
    snapshot::run(&[
        ("bot-chat-basic", basic),
        ("bot-chat-talk", |app| {
            talk(app);
            pose(app, Pose::Open("s1:0"));
            pose(app, Pose::Unread);
        }),
        ("bot-chat-talk-folded", talk),
        ("bot-chat-reactions-learned", |app| {
            learned(app);
            app.stage((760.0, 760.0), page);
            pose(app, Pose::Open("e2:AGENTS.md"));
            pose(app, Pose::Lesson("e2:AGENTS.md", None));
            pose(app, Pose::Lesson("e2:memory/2026-01-01-panes.md", None));
        }),
        ("learned-failed", |app| {
            learned(app);
            pose(app, Pose::Open("e2:AGENTS.md"));
            pose(
                app,
                Pose::Lesson(
                    "e2:AGENTS.md",
                    Some("The bot's folder has changes that are not committed."),
                ),
            );
        }),
        ("runs-folded", runs),
        ("runs-open", |app| {
            runs(app);
            for key in ["e2", "e6:memory/2026-01-01-panes.md", "e9:AGENTS.md"] {
                pose(app, Pose::Open(key));
            }
            pose(app, Pose::Lesson("e9:AGENTS.md", None));
        }),
        ("routines", routines),
        ("bot-welcome", welcome),
        ("react-menu", |app| {
            learned(app);
            app.open_menu("react-e5", At::Key("react-e5".into(), Side::Bottom));
        }),
        ("jumped", |app| {
            learned(app);
            pose(app, Pose::Jump("e1"));
        }),
        ("saying", |app| {
            writing(app, json!({ "type": "text" }), "I moved the wait into the test. It now")
        }),
        ("composing", |app| {
            let args =
                "{\"file_path\": \"/home/ada/dray/apps/web/src/pricing.tsx\", \"content\": \"one\\ntwo\\nthree\\n";
            writing(app, json!({ "type": "tool_use", "id": "c", "name": "Write" }), args);
        }),
        ("thinking", |app| writing(app, json!({ "type": "thinking" }), "Hm.")),
        ("queued", |app| {
            basic(app);
            let held =
                |id: &str, text: &str| json!({ "id": id, "sessionId": CHAT, "text": text, "attachmentPaths": [] });
            let queue = json!([
                held("q1", "Then look at @apps/web/src/docs.tsx."),
                held("q2", "And tell me when it is up.")
            ]);
            app.store
                .event("queue_changed", &json!({ "sessionId": CHAT, "queued": queue }));
        }),
        ("replying", |app| {
            app.use_parts(&[&BotChat]);
            fixture::world(app);
            let reply = ReplyRef {
                event_id: None,
                text: "Fix the flaky login test".into(),
                question_id: None,
                task_id: Some("done".into()),
                need: Some("Ready to merge".into()),
            };
            ui_talk::set_reply(app, CHAT, reply, &mut Tx::default());
            app.stage((560.0, 48.0), |app| {
                let page = col().w_full().h_full().padding(8.0).fill(app.look().sheet());
                page.children(ui_talk::reply_strip(app, CHAT))
            });
        }),
        ("settled", |app| {
            learned(app);
            app.store.sessions.iter_mut().for_each(|s| s.archived = true);
        }),
        ("offline", |app| {
            learned(app);
            app.store.land_transcript(CHAT, Err("no server".into()));
            app.store.link = Link::Connecting;
        }),
        ("narrow", |app| {
            talk(app);
            pose(app, Pose::Open("s1:0"));
            app.stage((340.0, 860.0), page);
        }),
    ]);
}
