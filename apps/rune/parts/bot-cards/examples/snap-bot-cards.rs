//! `./snap bot-cards`

use part_bot_cards::{BotCards, Pose, pose};
use ui_base::dray_core::events::BackgroundTask;
use ui_base::kit::At;
use ui_base::rune::{El, Side, col};
use ui_base::store::fixture::event_json;
use ui_base::turns::Event;
use ui_base::{App, Place, Value, fixture, json, snapshot};
use ui_prs::PrData;

const CHAT: &str = "bot-chat";
const MARKS: &str = include_str!("../fixtures/pr_marks.json");
const ISSUES: &str = include_str!("../fixtures/issue_cards.json");

fn card(number: u64, title: &str) -> Value {
    json!({
        "type": "merge_card", "taskId": format!("01a1d000-0000-7000-8000-000000000{number}"),
        "title": title, "projectPath": "/repo", "branch": format!("b{number}"), "number": number,
        "url": format!("https://github.com/acme/site/pull/{number}"),
    })
}

fn said() -> Value {
    json!({ "type": "user_message", "text": "Next thing." })
}

/// A bot's chat holding `log`, its events named `e0` on. The bot's Auto merge
/// is off, which is what the strip offers to turn on.
fn chat(app: &mut App, log: Vec<Value>) {
    app.use_parts(&[&PrData, &BotCards]);
    fixture::world(app);
    bot(app, json!({ "autoMerge": false }));
    let marks: Value = serde_json::from_str(MARKS).expect("the marks");
    app.answers(&[("pr_marks", marks), ("mark_session_read", Value::Null)]);
    let events = log
        .into_iter()
        .enumerate()
        .map(|(i, p)| event_json(CHAT, &format!("e{i}"), i as u64, p));
    let mut snapshot = serde_json::to_value(app.store.session(CHAT)).expect("an entry");
    snapshot["events"] = events.collect();
    app.store.open(CHAT);
    app.store.land_transcript(CHAT, Ok(snapshot));
    app.stage((620.0, 600.0), cards);
}

fn bot(app: &mut App, more: Value) {
    let mut bot = json!({
        "id": "bot", "name": "Developer", "path": "/home/ada/.dray/bots/developer",
        "created": "2025-12-01T09:00:00Z",
    });
    if let (Some(bot), Value::Object(more)) = (bot.as_object_mut(), more) {
        bot.extend(more);
    }
    app.store.land_bots(json!([bot]));
}

/// Every card of the chat, as far apart as its messages sit.
fn cards(app: &App) -> El {
    let events: Vec<Event> = app.store.chats.get(CHAT).map(|c| c.events.clone()).unwrap_or_default();
    let look = app.look();
    let rows = events.iter().filter_map(|e| app.draw(Place::Row(CHAT, e)));
    let page = col().w_full().h_full().padding(24.0).gap(16.0).fill(look.sheet());
    page.children(rows)
}

fn runs(app: &mut App, number: u64, jobs: &[&str]) {
    let job = |name: &&str| BackgroundTask {
        task_id: name.to_string(),
        task_type: "local_bash".into(),
        description: name.to_string(),
    };
    let task = format!("01a1d000-0000-7000-8000-000000000{number}");
    app.store.tasks.insert(task, jobs.iter().map(job).collect());
}

/// One card for each state a pull request can be in.
fn states(app: &mut App) {
    chat(
        app,
        vec![
            card(901, "Bump the Shiki version"),
            card(912, "Fix the pricing page copy"),
            card(913, "Move the docs search to its own page"),
            card(914, "Say which server a session is on"),
            card(915, "Add dark mode to docs"),
            card(916, "Ship the changelog page"),
            card(917, "Rename the CLI flags"),
            card(918, "Draft the onboarding email"),
        ],
    );
    bot(app, json!({}));
    app.stage((620.0, 660.0), cards);
    runs(app, 912, &["Wait for the CI build"]);
    runs(app, 915, &["Dev server", "Wait for CI"]);
}

fn ready(app: &mut App) {
    chat(app, vec![card(912, "Fix the pricing page copy")]);
    app.stage((620.0, 160.0), cards);
}

fn conflict(app: &mut App) {
    chat(app, vec![card(917, "Rename the CLI flags")]);
    app.stage((620.0, 160.0), cards);
}

fn issues(app: &mut App) {
    let mut log: Vec<Value> = serde_json::from_str(ISSUES).expect("the cards");
    log.push(json!({ "type": "issue_approved", "cardId": "e0", "number": 142 }));
    chat(app, log);
    app.stage((620.0, 440.0), cards);
}

fn main() {
    snapshot::run(&[
        ("merge-cards", states),
        ("ready", ready),
        ("merge-failed", |app| {
            ready(app);
            pose(app, "e0", Pose::MergeFailed("Pull request is not mergeable."));
        }),
        ("method", |app| {
            ready(app);
            app.stage((620.0, 260.0), cards);
            app.open_menu("merge/e0", At::Key("merge/e0/method".into(), Side::Bottom));
        }),
        ("auto-merge-on", |app| {
            ready(app);
            bot(app, json!({ "autoMerge": true }));
            pose(app, "e0", Pose::AutoMergeOn);
        }),
        ("auto-merge-failed", |app| {
            ready(app);
            pose(app, "e0", Pose::AutoMergeFailed("The bot is gone."));
        }),
        ("conflict-asked", |app| {
            conflict(app);
            pose(app, "e0", Pose::Fixed);
        }),
        ("conflict-sending", |app| {
            conflict(app);
            pose(app, "e0", Pose::Fixing);
        }),
        ("conflict-failed", |app| {
            conflict(app);
            pose(app, "e0", Pose::FixFailed("This task is gone."));
        }),
        ("collapsed", |app| {
            let long =
                "Why does the sidebar jump when a pull request merges while the list is scrolled down past the fold";
            let mut log = vec![
                card(901, "Bump the Shiki version"),
                card(912, long),
                card(917, "Rename the CLI flags"),
                card(918, "Draft the onboarding email"),
                card(999, "Try the new bundler"),
            ];
            log.extend([said(), said(), said()]);
            chat(app, log);
            runs(app, 918, &["Wait for the CI build"]);
            app.stage((620.0, 260.0), cards);
        }),
        ("long-title", |app| {
            let long =
                "Why does the sidebar jump when a pull request merges while the list is scrolled down past the fold";
            chat(app, vec![card(912, long), card(915, long)]);
            runs(
                app,
                915,
                &["Wait for every check on the pull request to finish before saying so"],
            );
            app.stage((620.0, 260.0), cards);
        }),
        ("reading", |app| {
            ready(app);
            // The repo's marks have not come back.
            app.answers(&[]);
        }),
        ("issues", issues),
        ("issues-busy", |app| {
            issues(app);
            pose(app, "e0", Pose::Starting(138));
            pose(app, "e0", Pose::StartFailed(140, "The bot is asleep."));
        }),
        ("issues-settled", |app| {
            issues(app);
            app.store.sessions.iter_mut().for_each(|s| s.archived = true);
        }),
    ]);
}
