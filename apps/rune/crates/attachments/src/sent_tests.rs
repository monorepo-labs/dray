//! `sentFiles.test.ts`, case for case.

use ui_text::highlight::{Known, highlight_segments, with_paths};

use super::*;

const CLIP: &str = "/up/0192/CleanShot 2026-12-23 at 13.54.58.mp4";

/// The files drawn, with `disk` the only files there are.
fn files(text: &str, disk: &[&str]) -> Vec<(Kind, String)> {
    let guesses = mention_guesses(text, Some("/repo"));
    let claims = sent_file_claims(text, &guesses, |path| disk.contains(&path));
    let known = Known {
        claims: &claims,
        ..Known::default()
    };
    let drawn = with_paths(highlight_segments(text, &known));
    assert_eq!(drawn.iter().map(|s| s.text.as_str()).collect::<String>(), text);
    let kept = drawn.into_iter().filter(|s| matches!(s.kind, Mention | Path));
    kept.map(|s| (s.kind, s.text)).collect()
}

fn mention(text: impl Into<String>) -> (Kind, String) {
    (Mention, text.into())
}

fn paths(text: &str) -> Vec<String> {
    let guesses = mention_guesses(text, Some("/repo"));
    guesses.into_iter().flat_map(|g| g.readings).map(|r| r.path).collect()
}

use Kind::{Mention, Path};

#[test]
fn an_old_mention_reads_to_the_end_of_its_name_where_the_file_exists() {
    let at = format!("@{CLIP}");
    assert_eq!(files(&format!("watch this\n@{CLIP}"), &[CLIP]), [mention(&at)]);
    assert_eq!(
        files(&format!("@{CLIP} @/up/b c.txt"), &[CLIP, "/up/b c.txt"]),
        [mention(&at), mention("@/up/b c.txt")]
    );
}

#[test]
fn an_old_mention_takes_any_name_a_disk_holds() {
    let names = [
        "Shot 1.54.58\u{202f}PM.mp4",
        "a [b] (1).txt",
        "a \"b\".txt",
        "at @home.txt",
        "файл имя",
        "two  spaces",
    ];
    for name in names {
        let (text, path) = (format!("@/up/{name}"), format!("/up/{name}"));
        assert_eq!(files(&text, &[&path]), [mention(&text)]);
    }
}

#[test]
fn an_old_mention_stays_as_it_was_where_the_file_is_gone() {
    assert_eq!(files(&format!("@{CLIP}"), &[]), [mention("@/up/0192/CleanShot")]);
}

#[test]
fn an_old_mention_keeps_the_words_after_a_picked_file_as_words() {
    let found = files("fix @docs/my file.md please", &["/repo/docs/my file.md"]);
    assert_eq!(found, [mention("@docs/my file.md")]);
}

#[test]
fn an_ordinary_sentence_asks_nothing() {
    assert_eq!(
        paths("fix @src/a.ts please\n@/up/b.txt @/up/c.txt"),
        ["/up/b.txt @/up/c.txt"]
    );
    assert!(paths(&format!("see @\"{CLIP}\" now.md and me@x.com hi.md")).is_empty());
}

#[test]
fn a_long_line_costs_a_bounded_number_of_lookups() {
    let line = format!("@/a{}", " b.md".repeat(100));
    assert_eq!(paths(&line).len(), MAX_READINGS);
}

#[test]
fn a_file_named_in_prose_is_the_whole_line() {
    let hashed = "/up/take #2 *final* [x].mp4";
    let text = format!("look\n@/up/a.txt\nAttached file: {hashed}\nAttached file: {CLIP}");
    let named = |path: &str| (Path, path.to_string());
    assert_eq!(files(&text, &[]), [mention("@/up/a.txt"), named(hashed), named(CLIP)]);
}

#[test]
fn a_message_asks_once_and_a_machine_out_of_reach_again() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let asks = std::sync::Arc::new(AtomicUsize::new(0));
    let seen = asks.clone();
    let mut app = App::bare();
    let answer = move |_: &ui_base::Value| match seen.fetch_add(1, Ordering::Relaxed) {
        0 => Err("the server closed the connection".into()),
        _ => Ok(json!([{ "path": "/up/b c.txt" }])),
    };
    app.answer_with(&["read_attachments"], move |_, args| answer(args));
    let text = "@/up/b c.txt";
    for claimed in [0, 1, 1] {
        ask_sent_files(&mut app, text, None, "local", &mut Tx::default());
        assert_eq!(sent_files(&app, text, None, "local").len(), claimed);
    }
    assert_eq!(asks.load(Ordering::Relaxed), 2);
    ask_sent_files(&mut app, text, None, "vps", &mut Tx::default());
    assert!(
        sent_files(&app, text, None, "vps").is_empty(),
        "never judged by this machine's disk"
    );
}
