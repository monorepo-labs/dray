//! `lib/diff.test.ts`, case for case, then what else port/code.md asks of it.

use serde_json::{Value, json};

use crate::sides::*;

fn sides(path: &str, old: Option<&str>, new: &str) -> Option<Sides> {
    Some(Sides {
        path: path.into(),
        old: old.map(Into::into),
        new: new.into(),
    })
}

fn unified(diffs: &[Option<&str>]) -> (usize, usize) {
    let counts = count_unified_changes(diffs.iter().copied());
    (counts.added, counts.removed)
}

#[test]
fn reads_claude_codes_spelling_single_and_multi() {
    let one = json!({ "file_path": "x.ts", "old_string": "a", "new_string": "b" });
    assert_eq!(edit_sides(&one), sides("x.ts", Some("a"), "b"));
    let many = json!({
        "file_path": "x.ts",
        "edits": [{ "old_string": "a", "new_string": "b" }, { "old_string": "c", "new_string": "d" }],
    });
    assert_eq!(edit_sides(&many), sides("x.ts", Some("a\nc"), "b\nd"));
}

#[test]
fn reads_pis_spelling_single_and_multi() {
    let one = json!({ "path": "x.ts", "oldText": "a", "newText": "b" });
    assert_eq!(edit_sides(&one), sides("x.ts", Some("a"), "b"));
    let many = json!({
        "path": "x.ts",
        "edits": [{ "oldText": "a", "newText": "b" }, { "oldText": "c", "newText": "d" }],
    });
    assert_eq!(edit_sides(&many), sides("x.ts", Some("a\nc"), "b\nd"));
}

#[test]
fn still_reads_a_whole_file_write_as_a_creation() {
    assert_eq!(
        edit_sides(&json!({ "path": "x.ts", "content": "n" })),
        sides("x.ts", None, "n")
    );
    assert_eq!(edit_sides(&json!({ "path": "x.ts" })), None);
    let cell = json!({ "notebook_path": "x.ipynb", "new_source": "n" });
    assert_eq!(edit_sides(&cell), sides("x.ipynb", None, "n"));
}

#[test]
fn reads_nothing_from_a_call_with_nothing_to_compare() {
    for input in [
        json!(null),
        json!([1]),
        json!("x.ts"),
        json!({ "old_string": "a", "new_string": "b" }),
        json!({ "path": "", "content": "n" }),
        json!({ "path": "x.ts", "edits": [] }),
        json!({ "path": "x.ts", "edits": [null, 3, { "old_string": "", "new_string": "" }] }),
        json!({ "path": "x.ts", "old_string": 1, "content": 2 }),
    ] {
        assert_eq!(edit_sides(&input), None, "{input}");
    }
}

#[test]
fn counts_a_unified_diffs_own_prefixes() {
    let diff = "@@ -1 +1,2 @@\n Small steps.\n+Curiosity turns.\n-Gone.\n";
    assert_eq!(unified(&[Some(diff)]), (1, 1));
}

#[test]
fn does_not_count_file_headers_as_content() {
    assert_eq!(
        unified(&[Some("--- a/x.ts\n+++ b/x.ts\n@@ -0,0 +1 @@\n+one\n")]),
        (1, 0)
    );
}

#[test]
fn counts_a_content_line_that_only_looks_like_a_header() {
    let diff = "--- a/x.sql\n+++ b/x.sql\n@@ -1,2 +1,2 @@\n--- gone\n+++i;\n";
    assert_eq!(unified(&[Some(diff)]), (1, 1));
}

#[test]
fn sums_across_files_and_skips_a_side_with_no_diff() {
    assert_eq!(unified(&[Some("@@\n+a\n+b\n"), None, Some("@@\n-c\n")]), (2, 1));
    let two = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -0,0 +1 @@\n+c\n";
    assert_eq!(unified(&[Some(two)]), (2, 1));
}

#[test]
fn counts_what_the_diff_draws() {
    let count = |old: Option<&str>, new: &str| {
        let counts = count_changes(&sides("x.ts", old, new).unwrap());
        (counts.added, counts.removed)
    };
    // The last line gains its newline, so it counts on both sides.
    assert_eq!(count(Some("a\nb"), "a\nb\nc\nd"), (3, 1));
    assert_eq!(count(None, "a\nb\n"), (2, 0));
    assert_eq!(count(Some("a"), "a"), (0, 0));
}

fn read(input: Value, output: &str) -> Option<(String, i64)> {
    read_range(&input, output).map(|r| (r.text, r.start_line))
}

#[test]
fn only_a_ranged_read_is_shown() {
    assert_eq!(read(json!({ "file_path": "x.ts" }), "     1\ta\n"), None);
    let whole = Some(("a\n".into(), 1));
    assert_eq!(read(json!({ "file_path": "x.ts", "limit": 1 }), "     1\ta\n"), whole);
    let numbered = "   420\tlet a;\n   421\t\n\n   422\t  b\t1";
    let text = "let a;\n\n\n  b\t1".to_string();
    assert_eq!(
        read(json!({ "path": "x.ts", "offset": 420 }), numbered),
        Some((text, 420))
    );
    assert_eq!(read(json!({ "path": "x.ts", "offset": 4 }), "  \n\n"), None);
    assert_eq!(read(json!({ "offset": 4 }), "a"), None);
}

#[test]
fn a_file_of_its_own_numbers_keeps_them() {
    let output = "1\tone\ntwo";
    assert_eq!(
        read(json!({ "path": "x.tsv", "offset": 1 }), output),
        Some((output.into(), 1))
    );
}
