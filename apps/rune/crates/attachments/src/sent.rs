//! Files a sent message names whose names hold spaces, found where the text
//! alone can't say where one ends.
//!
//! Two shapes. `Attached file: /a/my clip.mp4` is how the core's attachments.rs
//! names a file no `@` mention can carry, and owns its line. A bare
//! `@/a/my clip.mp4` is what Dray sent before it quoted such a path (#2430), and
//! only the disk says which of its readings is the file.

use std::collections::{HashMap, HashSet};

use rune::Tx;
use ui_base::store::place::split;
use ui_base::{App, json};
use ui_text::file_path::absolute_path;
use ui_text::highlight::{FileClaim, Kind, Segment};
use ui_text::is_space;
use ui_text::mention::quoted_mention_at;

/// attachments.rs's own wording.
const NAMED: &str = "Attached file: ";

/// The most readings tried for one mention, so a long line costs a bounded
/// number of lookups.
const MAX_READINGS: usize = 40;

/// One way to read a mention: where it would end, and the file that would be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub end: usize,
    pub path: String,
}

/// A mention that may run on past its first space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guess {
    pub start: usize,
    /// Longest first: the most of the line that is a real file is its name.
    pub readings: Vec<Reading>,
}

/// Whether `run` ends in an extension that opens with a letter.
fn extension(run: &str) -> bool {
    let Some((_, ext)) = run.rsplit_once('.') else {
        return false;
    };
    (1..=10).contains(&ext.len())
        && ext.starts_with(|c: char| c.is_ascii_alphabetic())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Every bare mention that may run on past its first space, and the absolute
/// paths it could be naming. A relative one ends at an extension, or every
/// sentence behind a mention would be asked about.
pub fn mention_guesses(text: &str, cwd: Option<&str>) -> Vec<Guess> {
    let mut guesses = Vec::new();
    let mut before = None;
    for (start, c) in text.char_indices() {
        let opens = c == '@' && before.is_none_or(is_space) && text[start + 1..].starts_with(|c| !is_space(c));
        before = Some(c);
        if !opens || quoted_mention_at(text, start).is_some() {
            continue;
        }
        let line = text[start..]
            .split('\n')
            .next()
            .unwrap_or_default()
            .trim_end_matches(is_space);
        let gaps = line.char_indices().filter(|(_, c)| is_space(*c)).map(|(at, _)| at);
        let ends = gaps
            .chain([line.len()])
            .filter(|end| line[..*end].ends_with(|c| !is_space(c)))
            .filter(|end| line[..*end].contains(is_space));
        let mut readings: Vec<Reading> = ends
            .filter(|end| extension(&line[..*end]) || (*end == line.len() && line.starts_with("@/")))
            .filter_map(|end| {
                let path = absolute_path(&line[1..end], cwd)?;
                Some(Reading { end: start + end, path })
            })
            .take(MAX_READINGS)
            .collect();
        readings.reverse();
        if !readings.is_empty() {
            guesses.push(Guess { start, readings });
        }
    }
    guesses
}

/// The runs of `text` that are one file each, given which guessed paths exist.
pub fn sent_file_claims(text: &str, guesses: &[Guess], exists: impl Fn(&str) -> bool) -> Vec<FileClaim> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in text.split(['\n', '\r', '\u{2028}', '\u{2029}']) {
        // A slash and something after it.
        if line
            .strip_prefix(NAMED)
            .is_some_and(|path| path.len() > 1 && path.starts_with('/'))
        {
            let mut segment = Segment::new(Kind::Path, &line[NAMED.len()..]);
            segment.inner = Some(segment.text.clone());
            found.push(FileClaim {
                start: at + NAMED.len(),
                segment,
            });
        }
        at += line.len();
        at += text[at..].chars().next().map_or(0, char::len_utf8);
    }
    for guess in guesses {
        if let Some(real) = guess.readings.iter().find(|r| exists(&r.path)) {
            found.push(FileClaim {
                start: guess.start,
                segment: Segment::new(Kind::Mention, &text[guess.start..real.end]),
            });
        }
    }
    found.sort_by_key(|c| c.start);
    let mut end = 0;
    found.retain(|c| {
        let clear = c.start >= end;
        if clear {
            end = c.start + c.segment.text.len();
        }
        clear
    });
    found
}

/// Which of the paths asked about are files, by server and paths, so a message
/// scrolled back into view draws right at once.
#[derive(Default)]
struct Asked {
    waiting: HashSet<String>,
    real: HashMap<String, HashSet<String>>,
}

fn question(guesses: &[Guess], server: &str) -> (String, Vec<String>) {
    let readings = guesses.iter().flat_map(|g| &g.readings);
    let paths: Vec<String> = readings.map(|r| split(&r.path).1.to_string()).collect();
    (format!("{server}\n{}", paths.join("\n")), paths)
}

/// Asks `server`, once, which of the files `text` may name are there. A message
/// asks as it comes on screen. `read_attachments` because every server has it,
/// however old, and it leaves out any path that is no file. Nothing is drawn
/// again before the answer.
pub fn ask_sent_files(app: &mut App, text: &str, cwd: Option<&str>, server: &str, tx: &mut Tx) {
    tx.live_only();
    let guesses = mention_guesses(text, cwd);
    if guesses.is_empty() {
        return;
    }
    let (key, paths) = question(&guesses, server);
    let asked = app.part_mut::<Asked>();
    if asked.real.contains_key(&key) || !asked.waiting.insert(key.clone()) {
        return;
    }
    let args = json!({ "paths": paths });
    app.call_to(Some(server), "read_attachments", args, move |app, reply, _| {
        let asked = app.part_mut::<Asked>();
        asked.waiting.remove(&key);
        // A server out of reach is asked again next time.
        let Ok(found) = reply else { return };
        let path = |f: &ui_base::Value| f["path"].as_str().map(str::to_string);
        let real = found.as_array().into_iter().flatten().filter_map(path).collect();
        asked.real.insert(key, real);
    });
}

/// The files `text` names that only its line or the disk can bound, as far as
/// [`ask_sent_files`] has heard.
pub fn sent_files(app: &App, text: &str, cwd: Option<&str>, server: &str) -> Vec<FileClaim> {
    let guesses = mention_guesses(text, cwd);
    let (key, _) = question(&guesses, server);
    let real = app.part::<Asked>().and_then(|a| a.real.get(&key));
    sent_file_claims(text, &guesses, |path| real.is_some_and(|r| r.contains(split(path).1)))
}

#[cfg(test)]
#[path = "sent_tests.rs"]
mod tests;
