//! The parser a composer would give its editor, with the issues it has picked.

use ui_text::highlight::{Known, Segment, highlight_segments, with_issue_titles};

const TITLES: &[(&str, &str)] = &[
    ("DRA-269", "Composer chips"),
    ("DRA-900", "Replace the mirrored overlay with real inline chips"),
    ("DRA-1", "Fix"),
    ("DRA-2", "Fix"),
];

pub fn parse(text: &str) -> Vec<Segment> {
    let title = |id: &str| TITLES.iter().find(|t| t.0 == id).map(|t| t.1.to_string());
    with_issue_titles(highlight_segments(text, &Known::default()), title)
}
