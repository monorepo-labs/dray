//! `lib/botTranscript.test.ts`, case for case.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{SecondsFormat, TimeZone};
use ui_base::json;
use ui_base::store::fixture::event_json;

use super::*;

const ID: &str = "01a1c02b-16de-76cb-a29f-11a928a113f8";
/// When `event_json` says everything happened.
const TS: &str = "2026-01-01T00:00:00Z";

fn items(events: &[Event]) -> Vec<Item> {
    super::items(events, &mut Commands::default())
}

fn rows(items: Vec<Item>) -> Vec<Row> {
    super::rows(items, &HashSet::new())
}

fn ev_by(payload: Value, subagent: Option<&str>) -> Event {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut event = event_json("s", &format!("e{seq}"), seq, payload);
    event["subagent"] = subagent.map_or(Value::Null, |id| json!({ "id": id, "label": null }));
    Arc::new(serde_json::from_value(event).expect("an event"))
}

fn ev(payload: Value) -> Event {
    ev_by(payload, None)
}

fn user(text: &str) -> Event {
    ev(json!({ "type": "user_message", "text": text }))
}

fn kickoff(text: &str) -> Event {
    ev(json!({ "type": "user_message", "text": text, "kickoff": true }))
}

fn from(text: &str, sender: Value) -> Event {
    ev(json!({ "type": "user_message", "text": text, "from": sender }))
}

fn said_by(text: &str, subagent: Option<&str>) -> Event {
    ev_by(json!({ "type": "assistant_text", "text": text }), subagent)
}

fn said(text: &str) -> Event {
    said_by(text, None)
}

fn done() -> Event {
    ev(json!({ "type": "turn_completed", "status": "success" }))
}

fn call(id: &str, cmd: &str) -> Event {
    let input = json!({ "command": cmd });
    ev(json!({ "type": "tool_call_started", "callId": id, "name": "Bash", "toolType": "shell", "input": input }))
}

fn answered(id: &str, text: &str, is_error: bool) -> Event {
    let result = json!({ "text": text, "isError": is_error });
    ev(json!({ "type": "tool_call_completed", "callId": id, "result": result }))
}

fn result(id: &str, text: &str) -> Event {
    answered(id, text, false)
}

fn kind(item: &Item) -> &'static str {
    match item {
        Item::User { .. } => "user",
        Item::Assistant { .. } => "assistant",
        Item::Notice(_) => "notice",
        Item::Card(_) => "card",
        Item::Task { .. } => "task",
        Item::Report { .. } => "report",
        Item::Sent { .. } => "sent",
        Item::BotMessage { .. } => "botMessage",
        Item::BotSent { .. } => "botSent",
        Item::Learned { .. } => "learned",
        Item::Routine { .. } => "routine",
    }
}

fn kinds(items: &[Item]) -> Vec<&'static str> {
    items.iter().map(kind).collect()
}

/// What a bubble says, or the kind of any other row.
fn words(item: &Item) -> &str {
    match item {
        Item::Assistant { event, .. } => match &event.payload {
            P::AssistantText { text, .. } => text,
            _ => "assistant",
        },
        _ => kind(item),
    }
}

fn session_of(item: &Item) -> &str {
    match item {
        Item::Task { session, .. } | Item::Report { session, .. } | Item::Learned { session, .. } => session,
        _ => panic!("{} names no session", kind(item)),
    }
}

fn reaction_of(item: &Item) -> Option<&str> {
    match item {
        Item::User { reaction, .. } => reaction.as_deref(),
        _ => panic!("{} takes no reaction", kind(item)),
    }
}

fn sent_row(key: &str, text: &str) -> Item {
    Item::Sent {
        key: key.into(),
        target: ID.into(),
        text: text.into(),
        ts: TS.into(),
    }
}

fn to_task(target: &str, text: &str) -> Sent {
    Sent {
        target: target.into(),
        text: text.into(),
        bot: false,
    }
}

fn to_bot(target: &str, text: &str) -> Sent {
    Sent {
        bot: true,
        ..to_task(target, text)
    }
}

#[test]
fn keeps_the_conversation_and_the_tasks_nothing_else() {
    let drawn = items(&[
        kickoff("start"),
        said("Hi Yogesh"),
        user("ship the pricing page"),
        call("c1", "ls -la"),
        result("c1", "a b c"),
        call("c2", r#"dray session new --project /repo "Build the pricing page""#),
        result("c2", &format!("{ID}\nStarted \"Pricing page\" in worktree calm-owl")),
        said_by("Started it", Some("agent-1")),
        said("On it."),
    ]);
    assert_eq!(kinds(&drawn), ["assistant", "user", "task", "assistant"]);
    assert_eq!(session_of(&drawn[2]), ID);
}

#[test]
fn draws_a_task_from_the_servers_task_started_whatever_the_bots_call_printed() {
    let started = ev(json!({ "type": "task_started", "taskId": ID, "title": "Pricing" }));
    let piped = items(&[
        call("c1", r#"dray session new "Pricing" | tail -1"#),
        started.clone(),
        result("c1", "Started"),
    ]);
    let task = Item::Task {
        key: started.id.clone(),
        session: ID.into(),
        ts: TS.into(),
        title: Some("Pricing".into()),
    };
    assert_eq!(piped, [task]);
    // The call printed the id too: still one row.
    let plain = items(&[
        call("c2", r#"dray session new "Pricing""#),
        started,
        result("c2", &format!("{ID}\nStarted")),
    ]);
    assert_eq!(kinds(&plain), ["task"]);
}

#[test]
fn names_a_task_from_its_merge_card_which_outlives_the_settled_task() {
    let drawn = items(&[
        call("c1", r#"dray session new --project /repo "Write the changelog""#),
        result("c1", &format!("{ID}\n")),
        ev(json!({
            "type": "merge_card", "taskId": ID, "title": "Write the changelog",
            "projectPath": "/repo", "branch": "b", "number": 7, "url": "u",
        })),
    ]);
    let Item::Task { session, title, .. } = &drawn[0] else {
        panic!("{:?}", drawn[0]);
    };
    assert_eq!((session.as_str(), title.as_deref()), (ID, Some("Write the changelog")));
}

#[test]
fn puts_the_bots_newest_reaction_on_the_message_it_names_and_draws_no_row_for_it() {
    let fix = user("fix the login bug");
    let thanks = user("thanks!");
    let react = |to: &Event, emoji: &str| ev(json!({ "type": "reaction", "messageId": to.id, "emoji": emoji }));
    let drawn = items(&[
        fix.clone(),
        react(&fix, "👀"),
        said("Fixed, PR is up."),
        react(&fix, "✅"),
        thanks.clone(),
        react(&thanks, "🎉"),
    ]);
    assert_eq!(kinds(&drawn), ["user", "assistant", "user"]);
    assert_eq!(reaction_of(&drawn[0]), Some("✅"));
    assert_eq!(reaction_of(&drawn[2]), Some("🎉"));
    assert_eq!(reaction_of(&items(&[user("hi")])[0]), None);
}

#[test]
fn draws_no_bubble_for_a_reply_of_whitespace_and_zero_width_characters() {
    let drawn = items(&[
        user("hi"),
        said("\u{200b}"),
        said(" \u{feff}\u{200d}\n"),
        said("\u{200b}ok"),
    ]);
    assert_eq!(kinds(&drawn), ["user", "assistant"]);
    assert!(!has_text("\u{a0}\u{2060}\u{ad}\u{85}"));
    assert!(has_text("\u{200d}👍"));
}

#[test]
fn marks_unread_from_the_first_reply_after_the_readers_last_message() {
    let first = said("one");
    let drawn = items(&[user("hi"), said("old"), user("next"), first.clone(), said("two")]);
    assert_eq!(first_unread(&drawn), Some(first.id.as_str()));
    assert_eq!(first_unread(&items(&[said("x"), user("read it")])), None);
}

#[test]
fn names_a_tasks_report_back_without_its_text_and_keeps_the_bots_reply() {
    let report = from("done", json!({ "sessionId": ID, "title": "Pricing page" }));
    let on_it = said("On it.");
    let drawn = items(&[user("ship it"), on_it.clone(), report, said("The pricing page is up.")]);
    assert_eq!(kinds(&drawn), ["user", "assistant", "report", "assistant"]);
    let Item::Report { session, .. } = &drawn[2] else {
        panic!("{:?}", drawn[2]);
    };
    assert_eq!(session, ID);
    assert_eq!(first_unread(&drawn), Some(on_it.id.as_str()));
}

#[test]
fn draws_a_message_the_bot_sent_a_task_and_none_for_a_send_that_failed() {
    let drawn = items(&[
        call("s1", &format!(r#"dray session send {ID} "Use the \"plain\" tone""#)),
        result("s1", "sent"),
        call("s2", &format!("dray session send {ID} 'nope'")),
        answered("s2", "no such session", true),
    ]);
    assert_eq!(drawn, [sent_row("s1:0", r#"Use the "plain" tone"#)]);
}

#[test]
fn reads_a_sent_message_out_of_each_shell_quoting() {
    for (cmd, want) in [
        (
            r"dray send abc12345 'it'\''s done'",
            vec![to_task("abc12345", "it's done")],
        ),
        (
            "dray session send abc12345 \"$(cat <<'EOF'\nline one\nline two\nEOF\n)\"",
            vec![to_task("abc12345", "line one\nline two")],
        ),
        ("dray session ls", vec![]),
        (
            r#"dray bot send --ask Ops "is CI green?""#,
            vec![to_bot("Ops", "is CI green?")],
        ),
        (
            r#"dray bot send Ops --ask "is CI green?""#,
            vec![to_bot("Ops", "is CI green?")],
        ),
    ] {
        assert_eq!(sent_messages(cmd), want, "{cmd}");
    }
}

#[test]
fn reads_a_send_past_its_options_wherever_they_sit() {
    // A task on another machine is reached with `--machine`, before or after the target.
    for cmd in [
        r#"dray session send --machine vps abc12345 "hi there""#,
        r#"dray session send --machine=vps abc12345 "hi there""#,
        r#"dray session send abc12345 --machine vps "hi there""#,
        r#"dray session send abc12345 "hi there" --machine vps"#,
        r#"dray --machine vps session send abc12345 "hi there""#,
        r#"dray session --machine=vps send abc12345 "hi there""#,
        r#"dray --machine "my vps" send abc12345 "hi there""#,
        r#"dray session send --machine="my vps" abc12345 "hi there""#,
        "dray session send --machine vps \\\n  abc12345 \"hi there\"",
        r#"dray session send -- abc12345 "hi there""#,
    ] {
        assert_eq!(sent_messages(cmd), [to_task("abc12345", "hi there")], "{cmd}");
    }
    for (cmd, want) in [
        // After `--` a dash is the message.
        (
            "dray session send abc12345 -- --ask",
            vec![to_task("abc12345", "--ask")],
        ),
        (
            r#"dray bot send --machine vps --ask Ops "is CI green?""#,
            vec![to_bot("Ops", "is CI green?")],
        ),
        (
            r#"dray --machine vps bot send Ops --ask "is CI green?""#,
            vec![to_bot("Ops", "is CI green?")],
        ),
        // The flag's value is no target, and `--help` sends nothing.
        ("dray session send --machine vps", vec![]),
        (r#"dray session send --machine abc12345 "hi""#, vec![]),
        (r#"dray session send --help abc12345 "hi""#, vec![]),
        // A command ends at its line, so the next one is no message.
        ("dray session send abc12345\nls", vec![]),
        (
            "dray session send --machine vps abc12345 hi; dray session send --machine vps bbbb2222 yo",
            vec![to_task("abc12345", "hi"), to_task("bbbb2222", "yo")],
        ),
    ] {
        assert_eq!(sent_messages(cmd), want, "{cmd}");
    }
}

#[test]
fn draws_a_send_to_a_task_on_another_machine() {
    let drawn = items(&[
        call("m", &format!(r#"dray session send --machine vps {ID} "ship it""#)),
        result("m", "Delivered."),
    ]);
    assert_eq!(drawn, [sent_row("m:0", "ship it")]);
}

#[test]
fn reads_every_send_out_of_one_command() {
    assert_eq!(
        sent_messages(r#"dray session send aaaa1111 "hello" && dray session send bbbb2222 'hello'"#),
        [to_task("aaaa1111", "hello"), to_task("bbbb2222", "hello")]
    );
}

#[test]
fn reads_a_send_to_a_bot_its_name_quoted_or_bare() {
    assert_eq!(
        sent_messages(r#"dray bot send "Release Ops" "ship it" && dray bot send Research 'look'"#),
        [to_bot("Release Ops", "ship it"), to_bot("Research", "look")]
    );
    assert_eq!(sent_messages("dray bot send Ops"), []);
    // A send spelled out in a message is text, not a second send.
    assert_eq!(
        sent_messages(r#"dray bot send Ops 'Reply with dray bot send Research "done"' && dray bot send Keeper hi"#),
        [
            to_bot("Ops", r#"Reply with dray bot send Research "done""#),
            to_bot("Keeper", "hi")
        ]
    );
    assert_eq!(sent_messages("dray bot ls"), []);
}

#[test]
fn draws_messages_to_and_from_other_bots_and_never_folds_them() {
    let drawn = items(&[
        from(
            "[message from the Dray bot \"Ops\" (s1)]\n\nhi",
            json!({ "sessionId": "s1", "title": "Ops", "machine": null, "botId": "b1" }),
        ),
        // A bot made in the same command prints an id too, and is not the one
        // the message went to.
        call("a", r#"dray bot new Scout && dray bot send Ops "thanks, on it""#),
        result(
            "a",
            &format!("01a1cf3a-0000-7000-8000-000000000000\nMade \"Scout\".\nSent to bot \"Ops\" ({ID})."),
        ),
        call("b", &format!(r#"dray session send {ID} "one""#)),
        result("b", "sent"),
    ]);
    assert_eq!(kinds(&drawn), ["botMessage", "botSent", "sent"]);
    let Item::BotMessage { bot_id, title, .. } = &drawn[0] else {
        panic!("{:?}", drawn[0]);
    };
    assert_eq!((bot_id.as_str(), title.as_str()), ("b1", "Ops"));
    let Item::BotSent { bot, bot_id, text, .. } = &drawn[1] else {
        panic!("{:?}", drawn[1]);
    };
    let said = (bot.as_str(), bot_id.as_deref(), text.as_str());
    assert_eq!(said, ("Ops", Some(ID), "thanks, on it"));
    let folded = rows(drawn);
    let folded: Vec<_> = folded.iter().map(row_kind).collect();
    assert_eq!(folded, ["botMessage", "botSent", "talk 1"]);
}

/// A row's kind, or how many messages it folds.
fn row_kind(row: &Row) -> String {
    match row {
        Row::One(item) => kind(item).into(),
        Row::Talk { items, .. } => format!("talk {}", items.len()),
        Row::Learned { items, .. } => format!("learned {}", items.len()),
        Row::Started { items, .. } => format!("started {}", items.len()),
        Row::Routine { items, .. } => format!("routine {}", items.len()),
    }
}

fn outcome(id: &str, outcome: &str, minutes: Option<u32>) -> Event {
    ev(json!({
        "type": "routine_outcome", "routineId": id, "name": "Morning scan", "outcome": outcome, "minutes": minutes,
    }))
}

#[test]
fn says_what_became_of_a_routine_that_did_not_get_through() {
    let drawn = items(&[
        outcome("a", "missed", None),
        outcome("a", "timed_out", Some(30)),
        outcome("a", "failed", None),
        // One a later server adds.
        outcome("a", "skipped", None),
    ]);
    let said: Vec<_> = drawn
        .iter()
        .map(|item| match item {
            Item::Routine { name, fate, .. } => {
                let (before, after) = fate.words();
                [before.unwrap_or_default(), name, &after.unwrap_or_default()]
                    .join(" ")
                    .trim()
                    .to_string()
            }
            _ => panic!("{item:?}"),
        })
        .collect();
    assert_eq!(
        said,
        [
            "Missed Morning scan",
            "Stopped Morning scan after 30m",
            "Morning scan failed"
        ]
    );
}

#[test]
fn counts_the_same_thing_happening_to_a_routine_until_anything_else_is_written() {
    let shown = |events: &[Event]| rows(items(events)).iter().map(row_kind).collect::<Vec<_>>();
    let missed = |id: &str| outcome(id, "missed", None);
    let failed = |id: &str| outcome(id, "failed", None);
    assert_eq!(shown(&[missed("a")]), ["routine 1"]);
    assert_eq!(shown(&[missed("a"), missed("a"), missed("a")]), ["routine 3"]);
    assert_eq!(
        shown(&[missed("a"), missed("b"), missed("a")]),
        ["routine 1", "routine 1", "routine 1"]
    );
    assert_eq!(
        shown(&[failed("a"), missed("a"), missed("a")]),
        ["routine 1", "routine 2"]
    );
    assert_eq!(
        shown(&[failed("a"), user("hi"), failed("a")]),
        ["routine 1", "user", "routine 1"]
    );
}

#[test]
fn a_growing_count_keeps_its_row() {
    let first = outcome("a", "failed", None);
    let key = |events: &[Event]| rows(items(events))[0].key().to_string();
    let one = key(std::slice::from_ref(&first));
    assert_eq!(one, key(&[first, outcome("a", "failed", None)]));
}

#[test]
fn marks_the_reply_dray_passes_back_to_a_bot_that_asked_and_no_other() {
    const CHAT: &str = "01a2bb00-0000-7000-8000-00000000c4a7";
    let wrote = |bot: &str, title: &str, ask: Value| {
        let text = format!("[message from the Dray bot \"{title}\" ({CHAT})]\n\nstatus?");
        let sender = json!({ "sessionId": CHAT, "title": title, "machine": null, "botId": bot, "ask": ask });
        from(&text, sender)
    };
    let asked = |bot: &str, title: &str| wrote(bot, title, json!(true));
    let drawn = items(&[
        asked("b1", "Ops"),
        said("Looking"),
        said("All green"),
        done(),
        user("and you?"),
        said("Fine"),
        done(),
        // A plain message from a bot asks nothing back.
        wrote("b1", "Ops", Value::Null),
        said("Noted"),
        done(),
        // Answered by hand with `bot send`: nothing is passed back.
        asked(ID, "Keeper"),
        call("a", r#"dray bot send Keeper "done""#),
        result("a", &format!("Sent to bot \"Keeper\" ({ID}).")),
        said("Told Keeper"),
        done(),
        // Or into the asker's chat by its id, which the server counts the same.
        asked("b1", "Ops"),
        call("b", &format!(r#"dray session send {} "green""#, &CHAT[..8])),
        result("b", "sent"),
        said("Told Ops"),
        done(),
    ]);
    let replies = drawn.iter().filter_map(|item| match item {
        Item::Assistant { replied_to, .. } => Some((words(item), replied_to.clone())),
        _ => None,
    });
    let ops = AskingBot {
        bot_id: "b1".into(),
        title: "Ops".into(),
    };
    assert_eq!(
        replies.collect::<Vec<_>>(),
        [
            ("Looking", vec![]),
            ("All green", vec![ops]),
            ("Fine", vec![]),
            ("Noted", vec![]),
            ("Told Keeper", vec![]),
            ("Told Ops", vec![]),
        ]
    );
}

#[test]
fn folds_a_run_of_messages_with_tasks_into_one_row_broken_by_anything_else() {
    let folded = rows(items(&[
        call("a", &format!(r#"dray session send {ID} "one""#)),
        result("a", "sent"),
        call("b", r#"dray session send 01a1d052 "two""#),
        result("b", "sent"),
        said("Sent both."),
        call("c", &format!(r#"dray session send {ID} "three""#)),
        result("c", "sent"),
    ]));
    let folded: Vec<_> = folded.iter().map(row_kind).collect();
    assert_eq!(folded, ["talk 2", "assistant", "talk 1"]);
}

fn learned(files: &[(&str, &str, &str)]) -> Event {
    let file = |(path, kind, change): &(&str, &str, &str)| json!({ "path": path, "kind": kind, "change": change, "summary": "" });
    let files: Vec<Value> = files.iter().map(file).collect();
    ev(json!({ "type": "learned", "commit": "c", "files": files }))
}

fn started(id: &str) -> Event {
    ev(json!({ "type": "task_started", "taskId": id, "title": "Docs" }))
}

const NOTE: (&str, &str, &str) = ("memory/a.md", "memory", "added");

fn row_kinds(events: &[Event]) -> Vec<String> {
    rows(items(events)).iter().map(row_kind).collect()
}

#[test]
fn folds_a_run_of_lessons_and_leaves_one_alone() {
    assert_eq!(row_kinds(&[learned(&[NOTE])]), ["learned"]);
    // Over two turns, whose ends draw nothing.
    let run = [
        learned(&[NOTE]),
        done(),
        learned(&[NOTE, ("AGENTS.md", "instructions", "changed")]),
    ];
    assert_eq!(row_kinds(&run), ["learned 3"], "one file twice is two");
    let broken = [learned(&[NOTE]), said("Noted."), learned(&[NOTE])];
    assert_eq!(row_kinds(&broken), ["learned", "assistant", "learned"]);
}

#[test]
fn folds_a_run_of_started_tasks_and_leaves_one_alone() {
    assert_eq!(row_kinds(&[started("t1")]), ["task"]);
    assert_eq!(row_kinds(&[started("t1"), started("t2"), started("t3")]), ["started 3"]);
}

#[test]
fn never_folds_two_sorts_into_one() {
    let sent = [
        call("a", &format!(r#"dray session send {ID} "one""#)),
        result("a", "sent"),
    ];
    let mut log = vec![started("t1"), learned(&[NOTE]), started("t2"), started("t3")];
    log.extend(sent);
    log.push(learned(&[NOTE, NOTE]));
    let want = ["task", "learned", "started 2", "talk 1", "learned 2"];
    assert_eq!(row_kinds(&log), want);
}

#[test]
fn a_run_keeps_its_key_as_it_grows_at_either_end() {
    let log = [started("t1"), started("t2"), started("t3")];
    let key_of = |log: &[Event], held: &HashSet<String>| {
        let rows = super::rows(items(log), held);
        assert_eq!(rows.len(), 1);
        rows[0].key().to_string()
    };
    let alone = key_of(&log[1..2], &HashSet::new());
    let held = HashSet::from([alone.clone()]);
    assert_eq!(key_of(&log[1..], &held), alone, "one landed after it");
    assert_eq!(key_of(&log, &held), alone, "an older page landed before it");
}

#[test]
fn names_a_run_of_lessons_by_the_kind_they_all_are() {
    let of = |files: &[(&str, &str, &str)]| run_kind(&items(&[learned(files)]));
    let gone = ("memory/b.md", "memory", "removed");
    assert_eq!(of(&[NOTE, gone, ("memory/c.md", "memory", "changed")]), "Memory");
    let rule = ("AGENTS.md", "instructions", "changed");
    assert_eq!(of(&[rule, rule]), "Rule");
    let skill = (".claude/skills/a", "skill", "added");
    assert_eq!(of(&[skill, skill]), "Skill");
    assert_eq!(of(&[("x", "later", "added"), ("y", "later", "changed")]), "Lesson");
    assert_eq!(of(&[NOTE, rule]), "Learned");
}

#[test]
fn says_the_time_again_only_after_a_pause() {
    assert!(starts_time_run(None, "2026-11-11T10:00:00Z"));
    assert!(!starts_time_run(Some("2026-11-11T10:00:00Z"), "2026-11-11T10:14:59Z"));
    assert!(starts_time_run(Some("2026-11-11T10:00:00Z"), "2026-11-11T10:15:00Z"));
}

#[test]
fn labels_time_vaguer_with_age() {
    let local = |y, m, d, h, min| Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap();
    let now = local(2026, 11, 11, 20, 0).timestamp_millis();
    for (at, want) in [
        (local(2026, 11, 11, 18, 44), "Today 18:44"),
        (local(2026, 11, 10, 9, 5), "Yesterday 09:05"),
        (local(2026, 11, 8, 18, 21), "Sunday 18:21"),
        (local(2026, 11, 1, 18, 21), "Sun, Nov 1 18:21"),
        (local(2025, 11, 1, 18, 21), "Sat, Nov 1, 2025 18:21"),
    ] {
        let iso = at.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true);
        assert_eq!(chat_time(&iso, now), want);
    }
}

#[test]
fn keeps_errors_and_a_failed_turn_dropping_the_text_the_failure_repeats() {
    let failed = ev(json!({
        "type": "turn_completed", "status": "error", "stopReason": "stop_sequence", "finalText": "Not logged in",
    }));
    let error = ev(json!({ "type": "error", "source": "harness", "message": "boom", "fatal": false }));
    let drawn = items(&[user("hi"), said("Not logged in"), failed, error]);
    assert_eq!(kinds(&drawn), ["user", "notice", "notice"]);
}

#[test]
fn keeps_a_task_and_a_send_made_in_one_command() {
    let bot = "01a1cf3a-0000-7000-8000-000000000000";
    let drawn = items(&[
        call(
            "c",
            r#"dray bot send Ops "starting" && dray session new --project /repo "Investigate""#,
        ),
        result(
            "c",
            &format!("Sent to bot \"Ops\" ({bot}).\n{ID}\nStarted \"Investigate\""),
        ),
    ]);
    assert_eq!(kinds(&drawn), ["task", "botSent"]);
    assert_eq!(session_of(&drawn[0]), ID);
    assert!(matches!(&drawn[1], Item::BotSent { bot_id: Some(id), .. } if id == bot));
}

#[test]
fn reads_no_send_out_of_a_new_tasks_brief_that_names_one() {
    let sent = "01a1d052-e620-74d4-8ef2-aa9965929e13";
    let started = "01a1d06c-7868-719b-b026-8ad0a260666b";
    let cmd = [
        "D=/private/tmp/images; dray session send ",
        sent,
        r#" "User feedback on the sidebar bot rows, screenshot at $D/8.png: make bot rows line up.""#,
        "\n",
        r#"dray session new --project /Users/yogesh/Documents/ade --hidden --title "Bot prompt: relay feedback without adding steps" "#,
        r#""Edit the Dray bot system prompt. Problem: when a bot passes the user's feedback to one of its tasks with 'dray session send', "#,
        r#"it adds instructions the user never gave, like 'push to the PR'.""#,
    ];
    let printed = format!(
        "Delivered.\n{started}\nStarted \"Bot prompt: relay feedback without adding steps\" in worktree gentle-ochre-meadow"
    );
    let drawn = items(&[call("c", &cmd.concat()), result("c", &printed)]);
    assert_eq!(kinds(&drawn), ["task", "sent"]);
    assert_eq!(session_of(&drawn[0]), started);
    assert!(matches!(&drawn[1], Item::Sent { target, text, .. } if target == sent && text.contains("$D/8.png")));
}

#[test]
fn skips_a_session_send_whose_target_is_no_session_id() {
    assert_eq!(sent_messages("dray session send ', it adds' 'push'"), []);
    assert_eq!(
        sent_messages(r#"for id in aaa bbb; do dray session send "$id" "hello"; done"#),
        []
    );
    assert_eq!(
        sent_messages("dray session send $ID hi && dray session send abc12345 'yo'"),
        [to_task("abc12345", "yo")]
    );
}

#[test]
fn reads_past_a_heredoc_that_spells_a_send() {
    for (cmd, want) in [
        (
            "dray session send aaaa1111 \"$(cat <<'EOF'\nthen run dray session send bbbb2222 \"x\"\nEOF\n)\" && dray session send cccc3333 ok",
            vec![
                to_task("aaaa1111", r#"then run dray session send bbbb2222 "x""#),
                to_task("cccc3333", "ok"),
            ],
        ),
        // The rest of a heredoc's opening line is still commands.
        (
            "cat <<'EOF' >/tmp/brief; dray session send aaaa1111 hi\nsay dray session send bbbb2222 no\nEOF\ndray session send cccc3333 ok",
            vec![to_task("aaaa1111", "hi"), to_task("cccc3333", "ok")],
        ),
        // A herestring opens no body; a delimiter may carry a dash.
        (
            "cat <<< \"hello\"\ndray session send aaaa1111 hi",
            vec![to_task("aaaa1111", "hi")],
        ),
        (
            "cat <<END-TEXT\ndray session send bbbb2222 no\nEND-TEXT\ndray session send cccc3333 ok",
            vec![to_task("cccc3333", "ok")],
        ),
        ("printf '' <<EOF\ndray session send aaaa1111 \"example only\"", vec![]),
        // A `<<` inside quotes is text, and opens no heredoc to swallow what follows.
        (
            "dray send aaaa1111 \"Explain <<EOF\nsyntax\"; dray send bbbb2222 hi\ncat <<EOF\nbody\nEOF",
            vec![to_task("aaaa1111", "Explain <<EOF\nsyntax"), to_task("bbbb2222", "hi")],
        ),
    ] {
        assert_eq!(sent_messages(cmd), want, "{cmd}");
    }
}

#[test]
fn survives_characters_of_many_bytes() {
    for (cmd, want) in [
        (
            r#"echo 🎉 "é🎉" '日本' \🎉; dray send abc12345 "ship \🎉 it 👍🏽""#,
            vec![to_task("abc12345", "ship 🎉 it 👍🏽")],
        ),
        ("dray send abc12345 '🎉", vec![to_task("abc12345", "🎉")]),
        ("dray send abc12345 \"🎉", vec![to_task("abc12345", "🎉")]),
        ("dray send abc12345 \"🎉\\", vec![to_task("abc12345", "🎉\\")]),
        ("dray send abc12345 🎉\\", vec![to_task("abc12345", "🎉\\")]),
        (
            "cat <<🎉\ndray send bbbb2222 no\n🎉\ndray send abc12345 é",
            vec![to_task("abc12345", "é")],
        ),
        ("dray 🎉", vec![]),
        ("🎉 \\", vec![]),
        ("\"$(cat <<EOF\n🎉", vec![]),
    ] {
        assert_eq!(sent_messages(cmd), want, "{cmd}");
    }
}

#[test]
fn draws_a_hidden_review_as_nothing_and_each_lesson_as_its_own_row_undone_once_taken_back() {
    let skill = ".claude/skills/fork/SKILL.md";
    let drawn = items(&[
        kickoff("Review: The user just corrected you."),
        said("Nothing to keep; that was a one-off."),
        ev(json!({ "type": "learned", "commit": "abc1234", "files": [
            { "path": "AGENTS.md", "kind": "instructions", "change": "changed", "summary": "Check the login first" },
            { "path": skill, "kind": "skill", "change": "added", "summary": "Fork a sandbox" },
        ] })),
        ev(json!({ "type": "learned_undone", "commit": "abc1234", "path": skill })),
    ]);
    let lessons = drawn.iter().map(|item| match item {
        Item::Learned { file, undone, .. } => (file.path.as_str(), *undone),
        _ => panic!("{item:?}"),
    });
    assert_eq!(lessons.collect::<Vec<_>>(), [("AGENTS.md", false), (skill, true)]);
}

#[test]
fn knows_a_turn_a_review_opened_while_it_streams() {
    assert!(in_review_turn(&[user("hi"), said("hello"), kickoff("Review: x")]));
    assert!(!in_review_turn(&[kickoff("Review: x"), said("…"), user("thanks")]));
    assert!(!in_review_turn(&[kickoff("start")]));
    // A subagent's hand-back opens a turn with no prompt logged (#2239).
    let handed_back = [kickoff("Review: x"), said("…"), done(), said("Subagent says: 42")];
    assert!(!in_review_turn(&handed_back));
}

#[test]
fn draws_a_reply_in_a_turn_a_hand_back_opened_after_a_reviews_turn() {
    let drawn = items(&[
        user("Launch it"),
        said("Started it."),
        done(),
        kickoff("Review: Your task failed."),
        said("Nothing to keep."),
        done(),
        said("Subagent says: 42"),
        done(),
    ]);
    let drawn: Vec<_> = drawn.iter().map(words).collect();
    assert_eq!(drawn, ["user", "Started it.", "Subagent says: 42"]);
}

#[test]
fn names_each_lessons_kind_and_a_new_or_removed_one_as_such() {
    for (kind, change, want) in [
        ("instructions", "changed", "Rule"),
        ("skill", "added", "New skill"),
        ("memory", "removed", "Removed memory"),
        ("routine", "changed", "Lesson"),
    ] {
        let file = LearnedFile {
            path: "p".into(),
            kind: kind.into(),
            change: change.into(),
            summary: "s".into(),
        };
        assert_eq!(lesson_kind(&file), want);
    }
}

#[test]
fn draws_no_task_for_a_create_that_failed() {
    let drawn = items(&[
        call("c", "dray session new x"),
        answered("c", &format!("no project {ID}"), true),
    ]);
    assert_eq!(drawn, []);
}

/// React's `chatItems`: each session's rows, one session after another.
fn chat_items(sessions: &[Vec<Event>]) -> Vec<Item> {
    sessions.iter().flat_map(|events| items(events)).collect()
}

#[test]
fn draws_every_session_in_order_with_no_line_where_the_agent_changed() {
    let drawn = chat_items(&[vec![user("hi"), said("hello")], vec![user("still there?"), said("yes")]]);
    assert_eq!(kinds(&drawn), ["user", "assistant", "user", "assistant"]);
}

#[test]
fn draws_no_line_between_two_sessions_on_the_same_agent() {
    let drawn = chat_items(&[vec![said("one")], vec![said("two")]]);
    assert_eq!(kinds(&drawn), ["assistant", "assistant"]);
}

fn report(text: &str) -> Event {
    from(
        text,
        json!({ "sessionId": ID, "title": "Pricing page", "machine": null }),
    )
}

#[test]
fn finds_the_tasks_last_report_and_the_bots_words_after_it_past_a_stall_nudge() {
    let reply = said("Pricing is up as #908.");
    let drawn = items(&[
        report("first try"),
        said("noted"),
        report("PR is up"),
        reply.clone(),
        report("Stall nudge: this task has sat idle for 20m, waiting on the user."),
        said("Need line written."),
        user("next thing"),
    ]);
    assert_eq!(task_context(&drawn, ID), HashSet::from([reply.id.clone()]));
}

#[test]
fn finds_nothing_for_a_task_with_no_reply_to_point_at() {
    let mut events = vec![
        call("c1", r#"dray session new "Pricing""#),
        result("c1", &format!("{ID}\nStarted")),
    ];
    assert!(task_context(&items(&events), ID).is_empty());
    events.push(report("done"));
    assert!(task_context(&items(&events), ID).is_empty());
}

type Seg = (&'static str, Option<u64>);

fn drawn_ids(segments: &[Seg]) -> Vec<&'static str> {
    let drawn = drawn_segments(segments, |(_, older)| older.is_some());
    drawn.iter().map(|(id, _)| *id).collect()
}

#[test]
fn draws_the_newest_alone_while_it_is_not_read_back_to_its_start() {
    assert_eq!(drawn_ids(&[("a", None), ("b", Some(120))]), ["b"]);
}

#[test]
fn draws_each_earlier_session_once_the_one_after_it_is_whole() {
    assert_eq!(drawn_ids(&[("a", Some(40)), ("b", None), ("c", None)]), ["a", "b", "c"]);
    assert_eq!(drawn_ids(&[("a", None), ("b", Some(40)), ("c", None)]), ["b", "c"]);
}

#[test]
fn draws_nothing_for_no_sessions() {
    assert!(drawn_ids(&[]).is_empty());
}

#[test]
fn unread_starts_at_the_first_reply_after_the_readers_last_message_among_what_was_there_on_opening() {
    let first = said("one");
    let mut events = vec![user("hi"), first.clone(), said("two")];
    let opened = items(&events);
    events.extend([user("thanks"), said("welcome")]);
    let later = items(&events);
    // A reply that came in after opening is not where unread began.
    let up_to = opened.last().map(Item::key);
    assert_eq!(unread_start(&later, up_to, false), Some(Some(first.id.clone())));
}

#[test]
fn unread_waits_while_the_readers_last_message_may_sit_above_what_is_loaded() {
    let old = said("old");
    let drawn = items(&[old.clone(), said("new")]);
    let up_to = drawn.last().map(Item::key);
    assert_eq!(unread_start(&drawn, up_to, false), None);
    // The whole chat loaded and no message of theirs: every reply is unread.
    assert_eq!(unread_start(&drawn, up_to, true), Some(Some(old.id.clone())));
}

#[test]
fn unread_marks_nothing_for_a_chat_opened_read() {
    assert_eq!(unread_start(&items(&[said("x")]), None, false), Some(None));
}

/// `lib/reactions.test.ts`'s other case.
#[test]
fn draws_neither_the_readers_reaction_nor_the_note_it_sent_the_bot() {
    let (ask, done) = (user("fix it"), said("Fixed."));
    let mine = ev(json!({ "type": "reaction", "messageId": done.id, "emoji": "🎉", "byUser": true }));
    let log = [
        ask,
        done,
        mine,
        kickoff("The user reacted 🎉 …"),
        said("Glad it works!"),
    ];
    let items = items(&log);
    assert_eq!(kinds(&items), ["user", "assistant", "assistant"]);
    assert_eq!(reaction_of(&items[0]), None);
}

#[test]
fn a_command_is_read_once_while_it_is_held() {
    let events = [call("c1", "dray session new x"), result("c1", ID)];
    let mut commands = Commands::default();
    assert_eq!(super::items(&events, &mut commands).len(), 1);
    let read = |commands: &Commands| Rc::as_ptr(&commands.0[&events[0].id].1);
    let first = read(&commands);
    super::items(&events, &mut commands);
    assert_eq!(read(&commands), first);
    commands.keep(&events[1..]);
    assert!(commands.0.is_empty());
}

#[test]
fn a_heredoc_ends_at_its_word_alone_on_a_line() {
    let after = |body: &str| sent_messages(&format!("cat <<'E F'\n{body}\ndray session send {ID} hi")).len();
    assert_eq!(after("E Fx\n x E F\n \tE F \t"), 1);
    assert_eq!(after("E F\r"), 1);
    assert_eq!(after("E  F"), 0, "never closed");
}
