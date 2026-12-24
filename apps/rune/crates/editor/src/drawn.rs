//! What the field holds, against the string it stands for (`lib/richDom.ts`).
//!
//! Each chip is one of Rune's pills: its label is the face, its id the whole
//! run. So reading the field back is the string that built it, exactly, and an
//! offset in one is found in the other by walking the pills.

use rune::{Mark, MarkRange, TextEdit};

use crate::chip::Placed;

/// A pill can't be empty, and `@src/` has a chip with nothing to say.
const NO_FACE: &str = "\u{200b}";

/// The field's text for these runs, and its chips.
pub fn draw(placed: &[Placed]) -> (String, Vec<MarkRange>) {
    let mut text = String::new();
    let mut marks = Vec::new();
    for p in placed {
        let Some(label) = &p.label else {
            text.push_str(&p.run.text);
            continue;
        };
        let start = text.len();
        text.push_str(if label.is_empty() { NO_FACE } else { label });
        marks.push(MarkRange {
            start,
            end: text.len(),
            mark: Mark::Pill(p.run.text.clone()),
        });
    }
    (text, marks)
}

/// The field as the string that built it.
pub fn read(edit: &TextEdit) -> String {
    let mut out = String::new();
    let mut at = 0;
    for (face, run) in edit.pills() {
        out.push_str(&edit.text[at..face.start]);
        out.push_str(run);
        at = face.end;
    }
    out + &edit.text[at..]
}

/// An offset in the field as one in the string. Inside a chip is its end.
pub fn value_at(edit: &TextEdit, at: usize) -> usize {
    let mut hidden = 0isize;
    for (face, run) in edit.pills() {
        if at <= face.start {
            break;
        }
        let end = (face.end as isize + hidden) + run.len() as isize - face.len() as isize;
        if at < face.end {
            return end as usize;
        }
        hidden += run.len() as isize - face.len() as isize;
    }
    (at as isize + hidden) as usize
}

/// An offset in the string as one in the field. Inside a chip is its start, as
/// it has no inside a caret can reach.
pub fn drawn_at(edit: &TextEdit, at: usize) -> usize {
    // How far the field has fallen behind the string, past the chips so far.
    let mut hidden = 0isize;
    for (face, run) in edit.pills() {
        let start = (face.start as isize + hidden) as usize;
        if at <= start {
            break;
        }
        if at < start + run.len() {
            return face.start;
        }
        hidden += run.len() as isize - face.len() as isize;
    }
    ((at as isize - hidden).max(0) as usize).min(edit.text.len())
}
