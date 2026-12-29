//! The design's own posts (`apps/desktop/frames/_feed2/data.ts`), for the scenes and the tests.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use ui_base::rune::Tx;
use ui_base::store::fixture::{event_json, project, session_json};
use ui_base::store::time;
use ui_base::{App, Page, Part, Value, fixture, json};

pub const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../desktop/demo");
const PORTAL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../desktop/frames/_feed/portal.mp4");

/// Each bot: its id, name, shape, hue and colour.
const BOTS: [(&str, &str, &str, f64, &str); 3] = [
    ("developer", "Developer", "round", 250.0, "blue"),
    ("marketer", "Marketer", "triangle", 145.0, "green"),
    ("ceo", "CEO", "brain", 25.0, "red"),
];

/// Minutes before now, as the wire writes a time.
pub fn ago(minutes: i64) -> String {
    time::rfc3339(fixture::NOW - minutes * 60_000)
}

/// A task: its id, whose it is (none is the reader's own), its title and its age.
type Task = (&'static str, Option<&'static str>, &'static str, i64);

const TASKS: [Task; 9] = [
    ("migrate", Some("developer"), "Fix due dates across time zones", 2),
    ("portal", Some("developer"), "Dark mode for the customer portal", 3),
    ("pricing", Some("developer"), "Pricing page: annual plans", 4),
    ("compare", Some("developer"), "Export invoices as CSV", 5),
    ("signin", None, "Fix the flaky sign-in test", 6),
    ("launch", Some("marketer"), "Launch post for yearly plans", 18),
    ("reminders", Some("developer"), "Remind customers before a due date", 22),
    ("csv", Some("developer"), "Export invoices as CSV", 31),
    ("footer", None, "Fix the invoice PDF footer", 40),
];

/// The chat a bot talks in.
pub fn chat_of(bot: &str) -> String {
    format!("{bot}-chat")
}

/// An open card in `session`, asked `minutes` ago.
fn asked(session: &str, minutes: i64, payload: Value) -> Value {
    let mut event = event_json(session, &format!("{session}-ask"), 9, payload);
    event["ts"] = ago(minutes).into();
    event
}

/// A command `session` asked to run, with once, a rule and deny to press.
pub fn permission(session: &str, minutes: i64, words: &str, command: &str, rule: &str) -> Value {
    let options = json!([
        { "id": "once", "label": "Allow once", "kind": "once", "behavior": "allow" },
        { "id": "rule", "label": rule, "kind": "always_rule", "behavior": "allow" },
        { "id": "deny", "label": "Deny", "kind": "deny", "behavior": "deny" },
    ]);
    let ask = json!({
        "type": "permission_requested", "requestId": session, "toolUseId": "t", "toolName": "Bash",
        "description": words, "input": { "command": command }, "options": options,
    });
    asked(session, minutes, ask)
}

/// One question of a card, as the wire has it.
pub fn question(words: &str, multi: bool, options: &[(&str, Option<&str>)]) -> Value {
    let option =
        |(label, about): &(&str, Option<&str>)| json!({ "label": label, "description": about, "preview": null });
    json!({
        "question": words, "header": "Pick", "multiSelect": multi, "freeText": true,
        "options": options.iter().map(option).collect::<Vec<_>>(),
    })
}

/// A card of questions `session` asked.
pub fn questions(session: &str, minutes: i64, all: Vec<Value>) -> Value {
    let ask = json!({ "type": "questions_asked", "requestId": session, "toolUseId": "t", "questions": all });
    asked(session, minutes, ask)
}

/// A turn of `session` that ended `minutes` ago on `text`, in reply to `from`.
pub fn turn(session: &str, id: &str, minutes: i64, text: &str, from: Value) -> Vec<Value> {
    let user = json!({ "type": "user_message", "text": "Go on.", "from": from });
    let ended = json!({ "type": "turn_completed", "status": "success", "stopReason": null,
        "finalText": null, "usage": null, "durationMs": 900 });
    let all = [user, json!({ "type": "assistant_text", "text": text }), ended];
    let event = |(i, p): (usize, Value)| {
        let mut event = event_json(session, &format!("{id}-{i}"), i as u64, p);
        event["ts"] = ago(minutes).into();
        event
    };
    all.into_iter().enumerate().map(event).collect()
}

/// The event [`turn`] says its words in.
pub fn words_of(id: &str) -> String {
    format!("{id}-1")
}

fn about(task: &str) -> Value {
    let title = TASKS.iter().find(|t| t.0 == task).map(|t| t.2);
    json!({ "sessionId": task, "title": title })
}

/// Each chat's transcript, as its server holds it.
pub type Talks = Arc<Mutex<HashMap<String, Vec<Value>>>>;

/// The app on the Feed with the posts named, each as old as the design has it.
/// `hear` is told of every call, and may refuse it.
pub fn feed(
    app: &mut App,
    parts: &'static [&'static dyn Part],
    names: &[&str],
    hear: impl Fn(&str, &Value) -> Result<(), String> + Send + Sync + 'static,
) -> Talks {
    app.use_parts(parts);
    fixture::world(app);
    app.store.asks.clear();
    app.turn_feed(true, &mut Tx::default());
    app.nav.page = Page::Feed;
    app.nav.session = None;
    let repo = "/home/ada/pennant";
    app.store.land_projects(json!([project(repo)]));
    let bots = BOTS.iter().map(|(id, name, shape, hue, colour)| {
        json!({
            "id": id, "name": name, "path": format!("/home/ada/.dray/bots/{id}"), "created": "2025-12-01T09:00:00Z",
            "avatar": { "shape": shape, "hue": hue, "colour": colour },
        })
    });
    app.store.land_bots(bots.collect());
    let mut talks: HashMap<String, Vec<Value>> = HashMap::new();
    let mut asks = Vec::new();
    let mut finished: HashMap<String, i64> = HashMap::new();
    let mut said = |session: String, id: &str, minutes: i64, text: &str, from: Value| {
        finished.insert(session.clone(), minutes);
        talks.insert(session.clone(), turn(&session, id, minutes, text, from));
    };
    let picture = |file: &str| format!("![{file}]({DEMO}/{file})");
    for name in names {
        match *name {
            "migrate" => asks.push(permission(
                "migrate",
                2,
                "Run the due date migration",
                "pnpm db:migrate",
                "Always allow pnpm db:migrate:*",
            )),
            "compare" => asks.push(permission(
                "compare",
                5,
                "Check December's export against November's",
                "node scripts/compare-exports.mjs --from 2026-11 --to 2026-12",
                "Always allow node scripts/compare-exports.mjs --from 2026-11 --to:*",
            )),
            "signin" => asks.push(permission(
                "signin",
                6,
                "Run the sign-in test 50 times",
                "pnpm test:e2e sign-in --repeat-each 50",
                "Always allow pnpm test:e2e:*",
            )),
            "pricing" => {
                let options = [
                    ("Annual", Some("Two months free")),
                    ("Monthly", Some("Lower first price")),
                ];
                let words = "Open the pricing page on annual or monthly?";
                asks.push(questions("pricing", 4, vec![question(words, false, &options)]));
            }
            "reminders" => {
                let options = [
                    ("Under $50", None),
                    ("Paid by bank transfer", None),
                    ("A customer's first invoice", None),
                ];
                let words = "Who should never get a reminder?";
                asks.push(questions("reminders", 22, vec![question(words, true, &options)]));
            }
            "numbers" => {
                let words = "December closed at **$42.3k**, up 8%.";
                said(chat_of("ceo"), "numbers", 60, words, Value::Null);
            }
            "portal" => {
                let words = format!("Dark mode is in.\n\n![portal.mp4]({PORTAL})");
                said(chat_of("developer"), "portal", 3, &words, about("portal"));
            }
            "launch" => {
                let words = format!(
                    "The launch post is ready to read.\n\n{}",
                    picture("bots-video/homepage.jpg")
                );
                said(chat_of("marketer"), "launch", 18, &words, about("launch"));
            }
            "several" => {
                let files = [
                    "bots-video/homepage.jpg",
                    "product-shot/bot-view.png",
                    "product-shot/task-view.png",
                ];
                let words = format!("Three pages are ready.\n\n{}", files.map(picture).join("\n"));
                said(chat_of("marketer"), "launch", 18, &words, about("launch"));
            }
            "csv" => {
                let words = format!(
                    "CSV export is ready for you to look at.\n\n{}",
                    picture("product-shot/task-view.png")
                );
                said(chat_of("developer"), "csv", 31, &words, about("csv"));
            }
            "footer" => {
                let words = "The footer no longer runs onto a second page. An invoice of 40 lines now prints on two \
                    sheets, with the totals kept together.\n\n- `invoice.css` holds the page break\n- The total and \
                    the bank details move as one\n\nI printed the ten longest invoices from December to check, and \
                    each came out right.\n\nTests are green, and the old template is gone.";
                said("footer".into(), "footer", 40, words, Value::Null);
            }
            _ => panic!("no post called {name}"),
        }
    }
    let mut rows: Vec<Value> = BOTS
        .iter()
        .map(|(id, name, ..)| {
            let chat = chat_of(id);
            let at = finished.get(&chat).copied().unwrap_or(90);
            session_json(
                &chat,
                name,
                &ago(at),
                json!({
                    "cwd": format!("/home/ada/.dray/bots/{id}"), "projectPath": repo,
                    "status": if finished.contains_key(&chat) { "completed" } else { "idle" },
                }),
            )
        })
        .collect();
    rows.extend(TASKS.iter().map(|(id, bot, title, minutes)| {
        let chat = bot.map(chat_of);
        let done = finished.contains_key(*id);
        session_json(
            id,
            title,
            &ago(*minutes),
            json!({
                "cwd": repo, "projectPath": repo, "branch": id, "hidden": bot.is_some(),
                "parentSessionId": chat, "adoptedBy": chat, "status": if done { "completed" } else { "idle" },
            }),
        )
    }));
    app.store.land_sessions(json!(rows));
    let talks = Arc::new(Mutex::new(talks));
    serve(app, talks.clone(), hear);
    for ask in &asks {
        app.store.event("agent_event", ask);
    }
    app.store.take_effects();
    talks
}

/// Answers as a server holding `talks` would.
fn serve(app: &mut App, talks: Talks, hear: impl Fn(&str, &Value) -> Result<(), String> + Send + Sync + 'static) {
    let cmds = [
        "get_session_by_id",
        "pr_marks",
        "read_file",
        "mark_session_read",
        "existing_files",
        "send_msg",
        "react_to_message",
        "respond_permission",
        "answer_questions",
        "dismiss_question",
    ];
    app.answer_with(&cmds, move |cmd, args| {
        hear(cmd, args)?;
        Ok(match cmd {
            "get_session_by_id" => {
                let id = args["sessionId"].as_str().unwrap_or_default();
                let mut session = session_json(id, id, &ago(0), Value::Null);
                session["events"] = talks
                    .lock()
                    .expect("one thread")
                    .get(id)
                    .cloned()
                    .unwrap_or_default()
                    .into();
                session
            }
            "pr_marks" => json!([{
                "number": 212, "url": "https://github.com/pennant/pennant/pull/212", "headRefName": "csv",
                "isDraft": false, "state": "OPEN", "checksState": "CLEAR", "mergeable": "MERGEABLE",
                "mergeStateStatus": "CLEAN", "reviewDecision": null,
                "listing": { "title": "Export invoices as CSV", "additions": 214, "deletions": 36 },
            }]),
            "read_file" => read(args["path"].as_str().unwrap_or_default())?,
            _ => Value::Null,
        })
    });
}

fn read(path: &str) -> Result<Value, String> {
    use base64::Engine;
    if path.ends_with(".mp4") {
        return Ok(json!({ "kind": "video", "path": path }));
    }
    let body = std::fs::read(path).map_err(|e| e.to_string())?;
    let body = base64::prelude::BASE64_STANDARD.encode(body);
    Ok(json!({ "kind": "image", "dataUrl": format!("data:image/png;base64,{body}") }))
}
