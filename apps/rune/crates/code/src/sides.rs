//! What an edit or a read acted on, read off its call (`lib/diff.ts`).

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use rune_kit_core::diff::FileDiff;
use serde_json::Value;

/// Lines around a change that are drawn with it, as `@pierre/diffs` keeps.
const CONTEXT: u32 = 4;

/// The two texts an edit's diff compares. No `old` is a file that was not there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides<'a> {
    pub path: &'a str,
    pub old: Option<Cow<'a, str>>,
    pub new: Cow<'a, str>,
}

/// Lines a change added and took away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Changes {
    pub added: usize,
    pub removed: usize,
}

impl std::ops::Add for Changes {
    type Output = Changes;
    fn add(self, more: Changes) -> Changes {
        Changes {
            added: self.added + more.added,
            removed: self.removed + more.removed,
        }
    }
}

fn str_of<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| input.get(k)?.as_str())
}

/// The replaced region of one edit, as Claude Code or pi spells it.
fn pair(edit: &Value) -> Option<(&str, &str)> {
    let old = str_of(edit, &["old_string", "oldText"]).unwrap_or_default();
    let new = str_of(edit, &["new_string", "newText"]).unwrap_or_default();
    (!old.is_empty() || !new.is_empty()).then_some((old, new))
}

/// The two sides of an edit call, or `None` where it carries nothing to compare.
/// Several edits in one call are joined; a whole file written is all new, since
/// the call never says what it replaced.
pub fn edit_sides(input: &Value) -> Option<Sides<'_>> {
    let path = str_of(input, &["file_path", "path", "notebook_path"]).filter(|p| !p.is_empty())?;
    if let Some(edits) = input.get("edits").and_then(Value::as_array) {
        let pairs: Vec<_> = edits.iter().filter_map(pair).collect();
        let side = |of: fn(&(&str, &str)) -> String| pairs.iter().map(of).collect::<Vec<_>>().join("\n");
        return (!pairs.is_empty()).then(|| Sides {
            path,
            old: Some(side(|p| p.0.into()).into()),
            new: side(|p| p.1.into()).into(),
        });
    }
    if let Some((old, new)) = pair(input) {
        return Some(Sides {
            path,
            old: Some(old.into()),
            new: new.into(),
        });
    }
    let new = str_of(input, &["content", "new_source"])?;
    Some(Sides {
        path,
        old: None,
        new: new.into(),
    })
}

impl Sides<'_> {
    /// The diff that is drawn, and so the one that is counted.
    pub fn diff(&self) -> FileDiff {
        let path = Some(self.path.to_string());
        let before = self.old.as_ref().and(path.clone());
        let old = self.old.as_deref().unwrap_or_default();
        FileDiff::between_with_context(before, path, old, &self.new, CONTEXT)
    }
}

/// `+N -M` for a row, off the same hunks its diff draws, so the two never disagree.
pub fn count_changes(sides: &Sides) -> Changes {
    let diff = sides.diff();
    Changes {
        added: diff.additions(),
        removed: diff.deletions(),
    }
}

/// The same for a harness that hands over a unified diff. Only ahead of the first
/// hunk are `+++` and `---` a file's name: inside one, `--- x` is a removed `-- x`.
pub fn count_unified<'a>(diffs: impl IntoIterator<Item = Option<&'a str>>) -> Changes {
    let mut n = Changes::default();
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
            n.added += usize::from(line.starts_with('+'));
            n.removed += usize::from(line.starts_with('-'));
        }
    }
    n
}

/// Part of a file, as a ranged read returned it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadRange<'a> {
    pub path: &'a str,
    pub text: Cow<'a, str>,
    /// The number of its first line in the file.
    pub start: u32,
}

/// The slice a read returned, or `None` where it took the whole file: that is the
/// agent loading a file, not showing one.
pub fn read_range<'a>(input: &'a Value, output: &'a str) -> Option<ReadRange<'a>> {
    let path = str_of(input, &["file_path", "path"]).filter(|p| !p.is_empty())?;
    let number = |key| input.get(key).filter(|v| v.is_number());
    let offset = number("offset");
    offset.or_else(|| number("limit"))?;
    let text = strip_numbers(output);
    (!text.trim().is_empty()).then_some(ReadRange {
        path,
        text,
        start: offset.map_or(1, |v| v.as_f64().unwrap_or(1.0) as u32),
    })
}

/// `cat -n`'s numbers off every line, only where every line with words has one:
/// a file may open its own lines with digits and a tab.
fn strip_numbers(output: &str) -> Cow<'_, str> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\d+\t").unwrap());
    let mut said = output.split('\n').filter(|l| !l.trim().is_empty()).peekable();
    if said.peek().is_none() || !said.all(|l| NUMBER.is_match(l)) {
        return output.into();
    }
    let lines: Vec<_> = output.split('\n').map(|l| NUMBER.replace(l, "")).collect();
    lines.join("\n").into()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sides<'a>(old: Option<&'a str>, new: &'a str) -> Option<Sides<'a>> {
        Some(Sides {
            path: "x.ts",
            old: old.map(Into::into),
            new: new.into(),
        })
    }

    #[test]
    fn reads_claude_codes_spelling_single_and_multi() {
        let one = json!({ "file_path": "x.ts", "old_string": "a", "new_string": "b" });
        assert_eq!(edit_sides(&one), sides(Some("a"), "b"));
        let many = json!({ "file_path": "x.ts", "edits": [
            { "old_string": "a", "new_string": "b" }, { "old_string": "c", "new_string": "d" }] });
        assert_eq!(edit_sides(&many), sides(Some("a\nc"), "b\nd"));
    }

    #[test]
    fn reads_pis_spelling_single_and_multi() {
        let one = json!({ "path": "x.ts", "oldText": "a", "newText": "b" });
        assert_eq!(edit_sides(&one), sides(Some("a"), "b"));
        let many = json!({ "path": "x.ts", "edits": [
            { "oldText": "a", "newText": "b" }, { "oldText": "c", "newText": "d" }] });
        assert_eq!(edit_sides(&many), sides(Some("a\nc"), "b\nd"));
    }

    #[test]
    fn still_reads_a_whole_file_write_as_a_creation() {
        assert_eq!(edit_sides(&json!({ "path": "x.ts", "content": "n" })), sides(None, "n"));
        assert_eq!(edit_sides(&json!({ "path": "x.ts" })), None);
    }

    fn unified(diff: &str) -> (usize, usize) {
        let n = count_unified([Some(diff)]);
        (n.added, n.removed)
    }

    #[test]
    fn counts_a_unified_diffs_own_prefixes() {
        assert_eq!(
            unified("@@ -1 +1,2 @@\n Small steps.\n+Curiosity turns.\n-Gone.\n"),
            (1, 1)
        );
    }

    #[test]
    fn does_not_count_file_headers_as_content() {
        assert_eq!(unified("--- a/x.ts\n+++ b/x.ts\n@@ -0,0 +1 @@\n+one\n"), (1, 0));
    }

    #[test]
    fn counts_a_content_line_that_only_looks_like_a_header() {
        assert_eq!(
            unified("--- a/x.sql\n+++ b/x.sql\n@@ -1,2 +1,2 @@\n--- gone\n+++i;\n"),
            (1, 1)
        );
    }

    #[test]
    fn sums_across_files_and_skips_a_side_with_no_diff() {
        let n = count_unified([Some("@@\n+a\n+b\n"), None, Some("@@\n-c\n")]);
        assert_eq!((n.added, n.removed), (2, 1));
    }

    /// What `countChanges` answers for each, run in Node over `@pierre/diffs`.
    #[test]
    fn counts_what_the_diff_draws() {
        let n = |old: Option<&str>, new: &str| {
            let n = count_changes(&sides(old, new).unwrap());
            (n.added, n.removed)
        };
        assert_eq!(n(Some("a\nb"), "a\nb\nc\nd"), (3, 1));
        assert_eq!(n(Some("a\nb\n"), "a\nb\nc\nd\n"), (2, 0));
        assert_eq!(n(None, "one\ntwo\n"), (2, 0));
        assert_eq!(n(None, "one\ntwo"), (2, 0));
        assert_eq!(n(Some("a"), "b"), (1, 1));
        assert_eq!(n(Some("a\nb\nc"), ""), (0, 3));
        assert_eq!(n(None, ""), (0, 0));
    }

    #[test]
    fn a_range_starts_at_its_offset_with_the_numbers_off() {
        let input = json!({ "file_path": "/x.ts", "offset": 420, "limit": 2 });
        let read = read_range(&input, "   420\tlet a;\n\n   421\t\tlet b;").unwrap();
        assert_eq!((read.text.as_ref(), read.start), ("let a;\n\n\tlet b;", 420));
        let only = json!({ "file_path": "/x.ts", "limit": 2 });
        assert_eq!(read_range(&only, "1\ta").unwrap().start, 1);
        assert_eq!(read_range(&json!({ "file_path": "/x.ts" }), "1\ta"), None);
        assert_eq!(read_range(&input, "  \n"), None);
    }

    #[test]
    fn a_file_of_its_own_numbers_keeps_them() {
        let input = json!({ "file_path": "/x.tsv", "limit": 2 });
        assert_eq!(read_range(&input, "1\tone\ntwo").unwrap().text, "1\tone\ntwo");
    }
}
