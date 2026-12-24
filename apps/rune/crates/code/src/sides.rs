//! What a file tool's call says it changed or read (`lib/diff.ts`).

use serde_json::{Map, Value};

use crate::hunks::FileDiff;

/// The two texts an edit's diff compares. `old` is `None` for a file that did
/// not exist before, which draws as an addition.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sides {
    pub path: String,
    pub old: Option<String>,
    pub new: String,
}

/// A range read: the source it returned, and the line that starts at.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReadRange {
    pub path: String,
    pub text: String,
    /// From 1, so the gutter matches the file.
    pub start_line: i64,
}

/// `+N -M`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
}

fn text<'a>(input: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    input.get(key)?.as_str()
}

fn path(input: &Map<String, Value>) -> Option<&str> {
    text(input, "file_path").or_else(|| text(input, "path"))
}

/// The replaced region of one edit: Claude Code writes `old_string`, pi `oldText`.
fn pair(edit: &Map<String, Value>) -> (&str, &str) {
    let side = |a, b| text(edit, a).or_else(|| text(edit, b)).unwrap_or("");
    (side("old_string", "oldText"), side("new_string", "newText"))
}

/// The sides of a `file_edit` call, or `None` where it carries nothing to compare.
///
/// `Edit` sends one replaced region and `MultiEdit` a list of them, joined
/// here; `Write` sends the content alone, which reads as a new file even over
/// an old one, since the call never says what it replaced.
pub fn edit_sides(input: &Value) -> Option<Sides> {
    let root = input.as_object()?;
    let path = path(root)
        .or_else(|| text(root, "notebook_path"))
        .filter(|p| !p.is_empty())?
        .to_string();

    if let Some(Value::Array(edits)) = root.get("edits") {
        let pairs: Vec<_> = edits
            .iter()
            .filter_map(Value::as_object)
            .map(pair)
            .filter(|(old, new)| !old.is_empty() || !new.is_empty())
            .collect();
        if pairs.is_empty() {
            return None;
        }
        let join = |side: fn(&(&str, &str)) -> String| pairs.iter().map(side).collect::<Vec<_>>().join("\n");
        return Some(Sides {
            path,
            old: Some(join(|p| p.0.into())),
            new: join(|p| p.1.into()),
        });
    }

    let (old, new) = pair(root);
    if !old.is_empty() || !new.is_empty() {
        return Some(Sides {
            path,
            old: Some(old.into()),
            new: new.into(),
        });
    }

    let content = text(root, "content").or_else(|| text(root, "new_source"))?;
    Some(Sides {
        path,
        old: None,
        new: content.into(),
    })
}

/// Lines added and removed, off the very hunks the diff draws, so a row and
/// the diff under it never disagree: appending two lines to `a\nb` is `+3 -1`,
/// the last line having gained its newline.
pub fn count_changes(sides: &Sides) -> Counts {
    FileDiff::new(sides.old.as_deref(), &sides.new).counts()
}

/// The same for a harness that hands over unified diffs. `+++` and `---` are
/// headers only ahead of the first hunk; inside one, `--- x` is a removed `-- x`.
pub fn count_unified_changes<'a>(diffs: impl IntoIterator<Item = Option<&'a str>>) -> Counts {
    let mut counts = Counts::default();
    for diff in diffs.into_iter().flatten() {
        let mut in_hunk = false;
        for line in diff.split('\n') {
            if line.starts_with("@@") {
                in_hunk = true;
            } else if line.starts_with("diff --git ") {
                in_hunk = false;
            }
            if !in_hunk && (line.starts_with("+++") || line.starts_with("---")) {
                continue;
            }
            match line.as_bytes().first() {
                Some(b'+') => counts.added += 1,
                Some(b'-') => counts.removed += 1,
                _ => {}
            }
        }
    }
    counts
}

/// The slice a `file_read` call returned, or `None` when it read the whole
/// file: that is the agent taking a file in, not showing it.
pub fn read_range(input: &Value, output: &str) -> Option<ReadRange> {
    let root = input.as_object()?;
    let path = path(root).filter(|p| !p.is_empty())?;
    let number = |key| root.get(key).and_then(Value::as_f64);
    let offset = number("offset");
    if offset.is_none() && number("limit").is_none() {
        return None;
    }
    let text = strip_line_numbers(output);
    if text.chars().all(js_space) {
        return None;
    }
    Some(ReadRange {
        path: path.into(),
        text,
        start_line: offset.unwrap_or(1.0) as i64,
    })
}

/// JavaScript's `\s`, which is not Rust's: a byte order mark is one and U+0085 is not.
pub(crate) fn js_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// `line` past a `cat -n` number and its tab.
fn numbered(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(js_space);
    let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    (after.len() < rest.len()).then_some(after)?.strip_prefix('\t')
}

/// Takes the numbers off only where every line with content has one, or a file
/// whose own lines start with digits and a tab would lose them.
fn strip_line_numbers(output: &str) -> String {
    let mut lines = output.split('\n').filter(|l| !l.chars().all(js_space)).peekable();
    if lines.peek().is_none() || !lines.all(|l| numbered(l).is_some()) {
        return output.into();
    }
    let stripped: Vec<_> = output.split('\n').map(|l| numbered(l).unwrap_or(l)).collect();
    stripped.join("\n")
}
