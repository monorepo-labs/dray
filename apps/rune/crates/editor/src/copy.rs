//! Copying a chip drawn over prose — a path in a reply shown as `@name` —
//! carries the text it stands for, not its face (`lib/chipCopy.ts`).
//!
//! The editor's own chips are not these: React copies their faces, and so do we.

use std::ops::Range;

/// A chip's face, and the text it stands for.
#[derive(Clone, Copy, Debug)]
pub struct Chip<'a> {
    pub face: &'a str,
    pub text: &'a str,
}

/// `selected` with each chip's face, in order, spelled as its text.
///
/// For a selection that is only text, with no offsets to splice at: a literal
/// `@name` typed ahead of a chip of the same face takes its place.
pub fn spell_chips(selected: &str, chips: &[Chip]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for chip in chips {
        let Some(i) = selected[at..].find(chip.face) else {
            continue;
        };
        out.push_str(&selected[at..at + i]);
        out.push_str(chip.text);
        at += i + chip.face.len();
    }
    out + &selected[at..]
}

/// Bytes `selected` of `drawn`, with every chip wholly inside spelled as its
/// text. A chip the selection cuts in half copies the half the reader took.
///
/// `chips` are in order, each with where its face is drawn.
pub fn text_with_chips(drawn: &str, selected: Range<usize>, chips: &[(Range<usize>, &str)]) -> String {
    let mut out = String::new();
    let mut at = selected.start;
    for (face, text) in chips {
        if face.start < at || face.end > selected.end {
            continue;
        }
        out.push_str(&drawn[at..face.start]);
        out.push_str(text);
        at = face.end;
    }
    out + &drawn[at..selected.end]
}
