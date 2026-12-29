//! Against `@pierre/diffs` itself: fixtures/diffs.json is what it made of each
//! pair, written by scripts/diffs.mjs.

use serde_json::Value;

use crate::hunks::{Change, FileDiff};
use crate::rows::{Cell, Kind, Opened, Row, Way, rows};
use crate::words::marks;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../fixtures/diffs.json")).unwrap()
}

/// The rows as the script spells the library's cursor. Its blanks and "No
/// newline" rows are the layout's own, so they are left out here.
fn spelled(diff: &FileDiff, split: bool, opened: &Opened) -> String {
    let number = |at: Option<usize>| at.map_or("-".into(), |n| (n + 1).to_string());
    let line = |old: Cell, new: Cell| {
        let (Cell::Line(old), Cell::Line(new)) = (old, new) else {
            let ((Cell::Line(one), _) | (_, Cell::Line(one))) = (old, new) else {
                return None;
            };
            return Some(format!("change {} {}", number(one.old), number(one.new)));
        };
        let kind = if old.kind == Kind::Same { "same" } else { "change" };
        Some(format!(
            "{kind} {} {}",
            number(old.old.or(new.old)),
            number(new.new.or(old.new))
        ))
    };
    let rows = rows(diff, split, opened);
    let spelled = rows.iter().filter_map(|row| match *row {
        Row::Fold(fold) => Some(format!("fold {} {}", fold.index, fold.hidden)),
        Row::One(cell) => line(cell, cell),
        Row::Two(old, new) => line(old, new),
    });
    spelled.collect::<Vec<_>>().join("\n")
}

#[test]
fn cuts_the_hunks_the_library_cuts() {
    for (i, case) in fixture()["cases"].as_array().unwrap().iter().enumerate() {
        let diff = FileDiff::new(case["old"].as_str(), case["new"].as_str().unwrap());
        let counts = diff.counts();
        assert_eq!(counts.added as u64, case["added"], "case {i}: {case}");
        assert_eq!(counts.removed as u64, case["removed"], "case {i}");
        let change = match case["type"].as_str().unwrap() {
            "new" => Change::New,
            "deleted" => Change::Deleted,
            _ => Change::Edited,
        };
        assert_eq!(diff.change, change, "case {i}");
        let open: Vec<_> = diff.hunks.iter().map(|h| (h.old_open, h.new_open)).collect();
        assert_eq!(serde_json::json!(open), case["open"], "case {i}");
    }
}

#[test]
fn lays_out_the_rows_the_library_lays_out() {
    for (i, case) in fixture()["cases"].as_array().unwrap().iter().enumerate() {
        let diff = FileDiff::new(case["old"].as_str(), case["new"].as_str().unwrap());
        let shut = Opened::default();
        assert_eq!(spelled(&diff, false, &shut), case["unified"], "case {i}, one column");
        assert_eq!(spelled(&diff, true, &shut), case["split"], "case {i}, two columns");
        let mut opened = Opened::default();
        for press in case["presses"].as_array().unwrap() {
            let way = match press[1].as_str().unwrap() {
                "up" => Way::Up,
                "down" => Way::Down,
                "both" => Way::Both,
                _ => Way::All,
            };
            opened.open(press[0].as_u64().unwrap() as usize, way);
        }
        assert_eq!(spelled(&diff, true, &opened), case["opened"], "case {i}, opened");
    }
}

#[test]
fn marks_the_words_the_library_marks() {
    let units = |text: &str, ranges: Vec<std::ops::Range<usize>>| -> Vec<[usize; 2]> {
        let at = |byte| text[..byte].encode_utf16().count();
        ranges.into_iter().map(|r| [at(r.start), at(r.end)]).collect()
    };
    for case in fixture()["marks"].as_array().unwrap() {
        let (old, new) = (case["old"].as_str().unwrap(), case["new"].as_str().unwrap());
        let (removed, added) = marks(old, new);
        assert_eq!(
            serde_json::json!(units(old, removed)),
            case["removed"],
            "{old:?} -> {new:?}"
        );
        assert_eq!(
            serde_json::json!(units(new, added)),
            case["added"],
            "{old:?} -> {new:?}"
        );
    }
}
