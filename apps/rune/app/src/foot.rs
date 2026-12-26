//! The foot of a chat, with every part there: the composer keeps its place at the
//! bottom, and what waits on the reader stands above it, all of it in reach.

use rune::{ElementInfo, Runtime};
use ui_base::store::fixture::{event_json, session_json};
use ui_base::{Action, App, Value, fixture, json, snapshot};

use crate::world;

const BOT: &str = "bot-chat";
const TASK: &str = "a-task";
/// What the composer's row leaves under itself.
const UNDER: f32 = 16.0;

fn frames(rt: &mut Runtime<App>, n: usize) {
    for _ in 0..n {
        rt.frame(1.0 / 60.0);
    }
}

/// The chat of `over`, a bot or a task, with a task of its own that has asked nothing yet.
fn window(over: &str) -> Runtime<App> {
    let mut app = App::bare();
    world::fill(&mut app);
    let mut rows = serde_json::to_value(&app.store.sessions).expect("the list");
    let more = json!({ "parentSessionId": over, "projectPath": fixture::DRAY, "cwd": fixture::DRAY,
        "status": "in_progress" });
    let task = session_json(TASK, "Pick a way to ship the export", "2026-01-01T11:59:00Z", more);
    rows.as_array_mut().expect("rows").push(task);
    app.store.land_sessions(rows);
    let read = session_json(TASK, "", "2026-01-01T11:59:00Z", json!({ "events": [] }));
    app.store.land_transcript(TASK, Ok(read));
    app.open(over);
    let mut rt = snapshot::headless(app);
    frames(&mut rt, 60);
    rt
}

fn hear(rt: &mut Runtime<App>, name: &'static str, payload: Value) {
    rt.update(move |app, tx| app.server_event(name, payload, tx));
    frames(rt, 60);
}

fn ask(rt: &mut Runtime<App>, of: &str, payload: Value) {
    hear(rt, "agent_event", event_json(of, "the-ask", 99, payload));
}

fn question() -> Value {
    let long = "Which way should the export go out, given that the one we have writes the whole table \
        to memory first and the reader of the largest account has already seen it fail twice this week, \
        once with nothing said about why it had stopped, and that a second release is a day away?";
    let option = |label: &str| {
        json!({ "label": label, "description": "It takes a day longer, and the largest accounts \
            stop failing: rows go out as they are read, so memory stays flat however many there are.", "preview": null })
    };
    json!({ "type": "questions_asked", "requestId": "r", "toolUseId": "t", "questions": [{
        "question": long, "header": "Export", "multiSelect": false, "freeText": true,
        "options": [option("Stream the rows"), option("Keep the cap at ten thousand")],
    }] })
}

fn permission() -> Value {
    let option = |id: &str, label: &str, behavior: &str| json!({ "id": id, "label": label, "kind": "once", "behavior": behavior });
    json!({ "type": "permission_requested", "requestId": "r", "toolUseId": "t", "toolName": "Bash",
        "description": "Delete the branches that were merged", "input": { "command": "git branch -D old\n".repeat(12) },
        "options": [option("allow", "Allow once", "allow"), option("deny", "Deny", "deny")] })
}

fn secret(signin: Value) -> Value {
    json!({ "type": "secret_requested", "requestId": "r", "name": "TOKEN", "reason": "To publish the release",
        "url": "https://example.com/tokens", "signin": signin })
}

fn waiting(rt: &mut Runtime<App>, n: usize) {
    let all: Vec<_> = (0..n)
        .map(|i| {
            json!({ "id": format!("q{i}"), "sessionId": BOT, "text": format!("Ship it on day {i}?"),
                "requestId": null, "source": "filed", "askedAt": "2026-01-01T11:00:00Z" })
        })
        .collect();
    hear(rt, "questions_changed", json!({ "sessionId": BOT, "questions": all }));
}

fn write(rt: &mut Runtime<App>, session: &str, text: &str) {
    let to = Action::Compose {
        session: Some(session.into()),
        text: text.into(),
        caret: text.len(),
    };
    rt.update(move |app, tx| app.act(to, tx));
    frames(rt, 5);
}

fn drawn(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    let mut all = rt.elements().into_iter();
    all.find(|e| e.key.as_deref() == Some(key) && !e.exiting && e.rect[2] > 0.0)
}

fn span(e: &ElementInfo) -> [f32; 2] {
    [e.rect[1], e.rect[1] + e.rect[3]]
}

/// What is wrong at the foot, said for `name`.
fn wrong(rt: &mut Runtime<App>, name: &str, card: bool) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut say = |bad: bool, what: String| wrong.extend(bad.then(|| format!("{name}: {what}")));
    let near = |a: f32, b: f32| (a - b).abs() < 1.0;
    let column = span(&drawn(rt, "contents").expect("the main column"));
    let bar = span(&drawn(rt, "composer/toolbar").expect("the toolbar"));
    let form = span(&drawn(rt, "composer/task").expect("the composer"));
    say(
        !near(bar[1] + UNDER, column[1]),
        format!(
            "the composer ends at {}, in a column that ends at {}",
            bar[1], column[1]
        ),
    );
    let chat = span(&drawn(rt, "layers").expect("the chat"));
    let up = drawn(rt, &format!("crew/{TASK}"));
    say(up.is_some() != card, format!("the task's card is up: {}", up.is_some()));
    let foot = match &up {
        Some(up) => {
            let at = span(up);
            say(
                at[1] > form[0],
                format!("the card ends at {}, under the composer at {}", at[1], form[0]),
            );
            at[0] - 12.0
        }
        None => form[0],
    };
    say(
        chat[1] > foot + 1.0,
        format!("the chat ends at {}, under what is at {foot}", chat[1]),
    );
    if let Some(up) = up {
        // To its end, which a card with room for all of itself is at already.
        let [x, y, w, h] = up.rect;
        rt.wheel(x + w / 2.0, y + h / 2.0, -4000.0);
        frames(rt, 30);
        // A path spells a key's own slash so.
        let inside = |e: &ElementInfo| e.path.contains("crew%2F") && e.role == "button";
        let last = rt.elements().into_iter().rfind(inside).expect("a button");
        say(
            !near(last.visible[3], last.rect[3]) || span(&last)[1] > form[0],
            format!(
                "its last button is at {:?}, shown {:?}, composer at {}",
                last.rect, last.visible, form[0]
            ),
        );
    }
    wrong
}

fn none(wrong: Vec<String>) {
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// As it was seen: a tall question over a one-line composer holding a guess.
#[test]
fn a_tasks_question_leaves_the_composer_at_the_bottom() {
    let mut rt = window(BOT);
    waiting(&mut rt, 1);
    hear(
        &mut rt,
        "prompt_suggestion",
        json!({ "sessionId": BOT, "text": "Stream them" }),
    );
    let before = drawn(&rt, "composer/task").expect("the composer").rect;
    none(wrong(&mut rt, "nothing asked", false));
    ask(&mut rt, TASK, question());
    none(wrong(&mut rt, "asked", true));
    assert_eq!(
        drawn(&rt, "composer/task").expect("the composer").rect,
        before,
        "it never moved"
    );
    let answered = json!({ "type": "permission_decided", "requestId": "r", "toolUseId": "t", "behavior": "allow",
        "label": "Answered", "automatic": false });
    hear(&mut rt, "agent_event", event_json(TASK, "said", 100, answered));
    none(wrong(&mut rt, "answered", false));
    assert_eq!(
        drawn(&rt, "composer/task").expect("the composer").rect,
        before,
        "nor then"
    );
}

/// Its end is a scroll away, but what is asked is what the reader has to see first.
#[test]
fn a_card_too_tall_for_its_room_opens_on_its_question() {
    let mut rt = window(BOT);
    rt.set_viewport((1200.0, 480.0), 1.0);
    let top = |rt: &Runtime<App>, card: &str| {
        let list = drawn(rt, &format!("crew/{TASK}")).expect("the task's own").rect;
        let card = drawn(rt, &format!("crew-card/{card}")).expect("the card").rect;
        assert!(card[1] > list[1], "{card:?} in {list:?}");
        list
    };
    ask(&mut rt, TASK, question());
    let [x, y, w, h] = top(&rt, "the-ask");
    // One asked meanwhile starts over as the first is answered.
    let mut next = question();
    next["requestId"] = json!("r2");
    hear(&mut rt, "agent_event", event_json(TASK, "again", 100, next));
    rt.wheel(x + w / 2.0, y + h / 2.0, -4000.0);
    frames(&mut rt, 60);
    let answered = json!({ "type": "permission_decided", "requestId": "r", "toolUseId": "t", "behavior": "allow",
        "label": "Answered", "automatic": false });
    hear(&mut rt, "agent_event", event_json(TASK, "said", 101, answered));
    top(&rt, "again");
}

#[test]
fn every_card_stands_whole_above_the_composer() {
    let device = json!({ "service": "GitHub", "code": "2F14-494A" });
    let cards = [
        ("question", question()),
        ("permission", permission()),
        ("secret", secret(Value::Null)),
        ("sign-in", secret(device)),
        (
            "vault",
            json!({ "type": "vault_unlock_requested", "requestId": "r", "names": ["TOKEN"] }),
        ),
    ];
    let mut bad = Vec::new();
    for (name, card) in cards {
        let mut rt = window(BOT);
        waiting(&mut rt, 2);
        ask(&mut rt, TASK, card);
        for size in [(1200.0, 800.0), (1200.0, 480.0), (760.0, 600.0), (1600.0, 1100.0)] {
            rt.set_viewport(size, 1.0);
            for lines in [0, 1, 4, 14] {
                write(&mut rt, BOT, &vec!["a line"; lines].join("\n"));
                bad.extend(wrong(&mut rt, &format!("{name}, {size:?}, {lines} lines"), true));
            }
        }
    }
    none(bad);
}

/// A task's chat has its subtasks there too, and what the composer has to say.
#[test]
fn a_card_shares_the_foot_with_subtasks_and_a_notice() {
    let mut rt = window("done");
    rt.update(|app, _| {
        let mut rows = serde_json::to_value(&app.store.sessions).expect("the list");
        let own = rows
            .as_array_mut()
            .expect("rows")
            .iter_mut()
            .find(|r| r["sessionId"] == "done");
        own.expect("the task")["continueAt"] = json!("2026-01-01T15:00:00Z");
        app.store.land_sessions(rows);
        app.store.error = Some("Couldn't send it".into());
    });
    ask(&mut rt, TASK, question());
    let mut bad = Vec::new();
    for size in [(1200.0, 800.0), (1200.0, 560.0), (760.0, 700.0)] {
        rt.set_viewport(size, 1.0);
        for lines in [0, 4] {
            write(&mut rt, "done", &vec!["a line"; lines].join("\n"));
            let name = format!("{size:?}, {lines} lines");
            bad.extend(wrong(&mut rt, &name, true));
            let of = |key: &str| {
                let all = rt.elements().into_iter();
                let mut all = all.filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(key)));
                all.next()
                    .map(|e| span(&e))
                    .unwrap_or_else(|| panic!("{name}: no {key}"))
            };
            let down = ["crew/", "subtasks", "composer-notice/", "composer/error", "anchor"].map(of);
            let over = down.windows(2).any(|two| two[0][1] > two[1][0]);
            bad.extend(over.then(|| format!("{name}: one lies over the next: {down:?}")));
        }
    }
    none(bad);
}
