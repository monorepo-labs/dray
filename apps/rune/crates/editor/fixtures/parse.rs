//! Enough of `lib/highlight.ts` to test and draw the editor with, until the
//! `text` crate has the real one: commands, mentions, tasks and issues.

use ui_editor::{Kind, Run};

/// Issue titles as the composer remembers them from its picker.
pub const TITLES: &[(&str, &str)] = &[
    ("DRA-269", "Composer chips"),
    ("DRA-900", "Replace the mirrored overlay with real inline chips"),
    ("DRA-1", "Fix"),
    ("DRA-2", "Fix"),
];

pub fn parse(text: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let opens = text[..at].chars().next_back().is_none_or(char::is_whitespace);
        let tag = opens.then(|| tag_at(rest, at == 0)).flatten();
        let run = tag.unwrap_or_else(|| Run::new(Kind::Text, &rest[..rest.chars().next().map_or(0, char::len_utf8)]));
        at += run.text.len();
        match runs.last_mut() {
            Some(last) if last.kind == Kind::Text && run.kind == Kind::Text => last.text += &run.text,
            _ => runs.push(run),
        }
    }
    runs
}

fn word(text: &str) -> &str {
    text.split(char::is_whitespace).next().unwrap_or_default()
}

fn tag_at(rest: &str, first: bool) -> Option<Run> {
    match rest.chars().next()? {
        '/' if first && word(rest).len() > 1 => Some(Run::new(Kind::Command, word(rest))),
        '@' => {
            let quoted = rest.strip_prefix("@\"").map(|s| s.find('"'));
            let text = match quoted {
                Some(end) => &rest[..end? + 3],
                None => word(rest),
            };
            (text.len() > 1).then(|| Run::new(Kind::Mention, text))
        }
        '&' => {
            let line = rest.lines().next()?;
            let open = line.find(" (")?;
            let end = open + line[open..].find(')')? + 1;
            (end - open == 39).then(|| Run::new(Kind::Session, &rest[..end]).inner(&rest[..open]))
        }
        '#' => {
            let id = word(rest).trim_end_matches(|c: char| !c.is_ascii_digit());
            let (team, number) = id[1.min(id.len())..].split_once('-')?;
            if team.is_empty() || number.is_empty() {
                return None;
            }
            let title = TITLES.iter().find(|t| t.0 == &id[1..]).map(|t| t.1);
            let titled = title
                .and_then(|t| rest[id.len()..].strip_prefix(' ')?.strip_prefix(t))
                .is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '-'));
            Some(match title.filter(|_| titled) {
                Some(title) => Run::new(Kind::Issue, &rest[..id.len() + 1 + title.len()]).inner(id),
                None => Run::new(Kind::Issue, id),
            })
        }
        _ => None,
    }
}
