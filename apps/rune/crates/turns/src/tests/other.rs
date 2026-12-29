//! `segmentMedia` and its kin, `relay.test.ts`, `thin.test.ts`, `queueRows.test.ts`.

use dray_core::events::MessageSender;
use serde_json::{Value, json};

use super::*;
use crate::media::{Media, SessionMedia, hidden_in_bot_chat, segment_media, session_media};
use crate::queue::{Queued, rows};
use crate::relay::{clamp_lines, sender_prefix, strip_sender};
use crate::thin::is_cut;

const VIDEO: &str = "/Users/me/.dray/browser/recordings/s1/flow.mp4";

fn shell(seq: u64, id: &str, command: &str) -> Event {
    event(seq, call_json("Bash", id, json!({"command": command})))
}

fn output(seq: u64, id: &str, text: &str) -> Event {
    event(seq, result_json(id, text, 0))
}

fn name(media: &Media) -> String {
    match media {
        Media::Image(image) => image.path.clone().unwrap_or_default(),
        Media::Video(path) => path.clone(),
    }
}

/// What a fold over these events would draw.
fn found(log: &[Event], final_text: Option<&str>) -> Vec<String> {
    let items: Vec<_> = log.iter().cloned().map(Item::Event).collect();
    segment_media(&items, final_text, &build(log, false))
        .iter()
        .map(name)
        .collect()
}

#[test]
fn a_fold_draws_every_picture_and_each_recording_once() {
    let log = [
        prompt(0, "go"),
        call(1, "a"),
        event(2, result_json("a", "", 1)),
        shell(3, "b", "dray browser record stop \"flow\""),
        event(4, result_json("b", &format!("saved {VIDEO}"), 2)),
        said(5, &format!("watch {VIDEO}.")),
        said(6, "done"),
        closed(7, "success", Some("done"), None),
    ];
    let t = build(&log, false);
    let media = segment_media(t.turns[0].segments(&t)[0].items, Some("done"), &t);
    let names: Vec<_> = media.iter().map(name).collect();
    assert_eq!(
        names,
        ["/archived/a-0.png", VIDEO, "/archived/b-0.png", "/archived/b-1.png"]
    );
}

#[test]
fn a_recording_is_read_from_video_add_in_any_home() {
    let moved = "/srv/dray/browser/recordings/s1/screen.mp4";
    let log = [
        shell(1, "add", "dray video add /tmp/screen.mov"),
        output(2, "add", &format!("{moved}\n")),
    ];
    assert_eq!(found(&log, None), [moved]);
}

#[test]
fn a_recording_the_final_message_names_is_left_to_it() {
    assert!(found(&[said(1, &format!("saved {VIDEO}"))], Some(&format!("Proof: @{VIDEO}"))).is_empty());
    let log = [
        output(1, "a", &format!("saved {VIDEO}")),
        said(2, &format!("here: {VIDEO}")),
    ];
    assert!(found(&log, Some(&format!("here: {VIDEO}"))).is_empty());
}

#[test]
fn a_home_relative_path_is_not_an_absolute_one() {
    assert!(found(&[said(1, "see ~/.dray/browser/recordings/s1/a.mp4 for it")], None).is_empty());
}

#[test]
fn recordings_are_read_out_of_record_stops_output_alone() {
    let fixture = format!("const video = \"{VIDEO}\"");
    let read = event(1, call_json("Read", "a", json!({"file_path": "/x/transcript.test.ts"})));
    assert!(found(&[read, output(2, "a", &fixture)], None).is_empty());
    let search = shell(1, "a", "rg -n 'dray browser record stop' src");
    assert!(found(&[search, output(2, "a", &fixture)], None).is_empty());
}

#[test]
fn record_stop_counts_wherever_a_shell_runs_it() {
    for command in [
        "/bin/zsh -lc 'dray browser record stop flow'",
        "cd /x && dray browser record stop",
    ] {
        let log = [shell(1, "a", command), output(2, "a", &format!("saved {VIDEO}"))];
        assert_eq!(found(&log, None), [VIDEO], "{command}");
    }
}

#[test]
fn a_recording_whose_result_landed_after_its_stretch_is_found() {
    let log = [
        shell(1, "a", "dray browser record stop"),
        output(2, "a", &format!("saved {VIDEO}")),
    ];
    let items = [Item::Event(log[0].clone())];
    let media = segment_media(&items, None, &build(&log, false));
    assert_eq!(media.iter().map(name).collect::<Vec<_>>(), [VIDEO]);
}

#[test]
fn recordings_under_any_dev_home_are_found() {
    let paths = [
        "/Users/me/.dray-dev/browser/recordings/s1/a.mp4",
        "/Users/me/.dray-worktrees/opal-plum/browser/recordings/s1/b.mp4",
    ];
    let log = [
        shell(0, "c0", "dray browser record stop"),
        output(1, "c0", &format!("saved {}", paths[0])),
        shell(2, "c1", "dray browser record stop"),
        output(3, "c1", &format!("saved {}", paths[1])),
    ];
    assert_eq!(found(&log, Some("done")), paths);
}

#[test]
fn session_media_lists_the_main_threads_newest_first() {
    let attached = event(
        0,
        json!({"type": "user_message", "text": "look",
            "images": [{"path": "/att/mine.png", "url": null, "mimeType": "image/png"}]}),
    );
    let log = [
        attached,
        shell(1, "a", "dray browser record stop"),
        event(2, result_json("a", &format!("saved {VIDEO}"), 1)),
        call(3, "b"),
        output(4, "b", "read /Users/me/.dray/browser/recordings/s1/other.mp4"),
        inside("t", 5, result_json("c", "", 1)),
    ];
    let media: Vec<_> = session_media(&log).iter().map(|m| (name(&m.media), m.by_you)).collect();
    let of = |s: &str, you| (s.to_string(), you);
    assert_eq!(
        media,
        [
            of(VIDEO, false),
            of("/archived/a-0.png", false),
            of("/att/mine.png", true)
        ]
    );
}

#[test]
fn session_media_names_a_picture_by_the_file_its_tool_read() {
    let read = event(
        1,
        call_json("Read", "a", json!({"file_path": "/tmp/proj/dashboard.png"})),
    );
    let media = session_media(&[read, event(2, result_json("a", "", 1))]);
    assert_eq!(media.len(), 1);
    assert_eq!(
        (media[0].name.as_deref(), media[0].at.as_str()),
        (Some("dashboard.png"), "2026-08-13T00:00:00Z")
    );
}

#[test]
fn a_bot_chat_hides_only_what_it_draws_nowhere() {
    let named = "/Users/me/.dray/browser/recordings/s1/named.mp4";
    let unnamed = "/Users/me/.dray/browser/recordings/s1/unnamed.mp4";
    let tile = |media, by_you| SessionMedia {
        media,
        by_you,
        at: String::new(),
        name: None,
    };
    let image = |path: &str| {
        Media::Image(serde_json::from_value(json!({"path": path, "url": null, "mimeType": "image/png"})).unwrap())
    };
    let media = vec![
        tile(Media::Video(named.into()), false),
        tile(Media::Video(unnamed.into()), false),
        tile(image("/shots/tool.png"), false),
        tile(image("/att/mine.png"), true),
    ];
    let hidden = hidden_in_bot_chat(&[said(0, &format!("Proof: {named}"))], media);
    assert_eq!(
        hidden.iter().map(|m| name(&m.media)).collect::<Vec<_>>(),
        [unnamed, "/shots/tool.png"]
    );
}

fn from(title: &str) -> MessageSender {
    MessageSender {
        session_id: "abc-123".into(),
        title: title.into(),
        ..Default::default()
    }
}

#[test]
fn a_relays_line_is_taken_off() {
    let sender = from("Fix the login redirect");
    let line = sender_prefix(&sender);
    assert_eq!(
        strip_sender(&format!("{line}review is done"), Some(&sender)),
        "review is done"
    );
    assert_eq!(
        strip_sender(&format!("{line}\nreview is done"), Some(&sender)),
        "\nreview is done"
    );
    assert_eq!(
        strip_sender("[not a prefix] just do it", None),
        "[not a prefix] just do it"
    );
    let odd = from("Fix [the \"thing\"] (again)");
    assert_eq!(
        strip_sender(&format!("{}done", sender_prefix(&odd)), Some(&odd)),
        "done"
    );
}

#[test]
fn a_line_naming_another_session_is_left_alone() {
    let other = MessageSender {
        session_id: "def-456".into(),
        ..from("Something else")
    };
    let text = format!("{}hello", sender_prefix(&other));
    assert_eq!(strip_sender(&text, Some(&from("Fix the login redirect"))), text);
}

#[test]
fn a_bots_line_and_its_ask_and_reply_are_worded_as_the_server_does() {
    let bot = MessageSender {
        bot_id: Some("b1".into()),
        ..from("Ops")
    };
    assert_eq!(sender_prefix(&bot), "[message from the Dray bot \"Ops\" (abc-123)]\n\n");
    let ask = MessageSender {
        ask: Some(true),
        ..bot.clone()
    };
    assert_eq!(
        sender_prefix(&ask),
        "[message from the Dray bot \"Ops\" (abc-123); it asks for an answer: end your turn with it, written for that bot, and Dray passes it back]\n\n"
    );
    let reply = MessageSender {
        reply: Some(true),
        ..bot
    };
    let line =
        "[reply from the Dray bot \"Ops\" (abc-123) to your question, passed back by Dray; it needs no answer]\n\n";
    assert_eq!(sender_prefix(&reply), line);
    assert_eq!(strip_sender(&format!("{line}green"), Some(&reply)), "green");
}

#[test]
fn a_remote_senders_line_comes_off_in_either_wording() {
    let remote = MessageSender {
        machine: Some("Yogesh's Mac".into()),
        ..from("Fan out")
    };
    for wording in ["", ", which this machine cannot message back"] {
        let text = format!("[message from the Dray session \"Fan out\" (abc-123) on Yogesh's Mac{wording}]\n\ngo");
        assert_eq!(strip_sender(&text, Some(&remote)), "go");
    }
}

#[test]
fn a_relay_clamps_at_one_line_and_the_readers_own_at_three() {
    assert_eq!(clamp_lines(Some(&from("x"))), 1);
    assert_eq!(
        clamp_lines(Some(&MessageSender {
            bot_id: Some("b".into()),
            ..from("x")
        })),
        1
    );
    assert_eq!(clamp_lines(None), 3);
    assert_eq!(
        clamp_lines(Some(&MessageSender {
            routine: Some(true),
            ..from("x")
        })),
        3
    );
}

#[test]
fn a_cut_body_is_read_by_the_servers_mark_alone() {
    let cut = |v: Value| is_cut(&v);
    assert!(cut(json!({"command": "ls", "_cut": true})) && cut(json!({"_cut": true})));
    for v in [
        json!({"command": "ls"}),
        json!({"_cut": "true"}),
        json!(null),
        json!("_cut"),
    ] {
        assert!(!is_cut(&v), "{v}");
    }
}

#[test]
fn a_queue_keeps_drawn_rows_and_names_the_rest_by_this_apps_files() {
    let held = |id: &str, path: &str| -> dray_core::session::QueuedMessage {
        serde_json::from_value(json!({"id": id, "sessionId": "s", "text": "x", "attachmentPaths": [path]})).unwrap()
    };
    let file = |path: &str| -> dray_core::attachments::Attachment {
        serde_json::from_value(json!({"path": path, "name": "notes.txt", "size": 6, "isImage": false,
            "mimeType": null, "preview": null}))
        .unwrap()
    };
    let drawn = Queued {
        message: held("q1", "/srv/a.txt"),
        attachments: vec![file("/a.txt")],
    };
    let read = [file("/srv/a.txt"), file("/srv/b.txt"), file("/srv/unasked.txt")];
    let queue = vec![held("q1", "/srv/a.txt"), held("q2", "/srv/b.txt")];
    let now = rows(&[drawn], queue, &read, |path| path.replace("/srv", "/mine"));
    let paths: Vec<Vec<_>> = now
        .iter()
        .map(|q| q.attachments.iter().map(|a| a.path.as_str()).collect())
        .collect();
    assert_eq!(paths, [["/a.txt"], ["/mine/b.txt"]]);
}
