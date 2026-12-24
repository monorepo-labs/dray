//! Which runs are drawn as chips, and what each says (`lib/richText.ts`).

use ui_text::highlight::{Kind, Segment, issue_face, split_mention};
use ui_text::mention::mention_path;

/// An issue's title is somebody else's sentence, so it takes the tighter cap.
/// The `#` is on top of it.
const ISSUE_LABEL_MAX: usize = 28;

/// A chip never wraps, so an unbounded name would run off the box.
const LABEL_MAX: usize = 40;

/// Counts code points, so a cut never splits an emoji.
fn elide(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

/// What a chip says on its face, or `None` where the run is not one.
///
/// A command is left out: `/caveman` is already its own short form, and a chip
/// would stop the reader editing a name half typed.
pub fn chip_label(run: &Segment) -> Option<String> {
    match run.kind {
        Kind::Mention => Some(elide(&split_mention(&run.text).1, LABEL_MAX)),
        Kind::Session | Kind::Bot => {
            let tag = run.inner.as_deref().unwrap_or(&run.text);
            Some(elide(tag.get(1..).unwrap_or_default(), LABEL_MAX))
        }
        Kind::Issue => Some(elide(&issue_face(run), ISSUE_LABEL_MAX + 1)),
        _ => None,
    }
}

/// One run, where it starts, and its chip's face where it is drawn as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub run: Segment,
    pub start: usize,
    pub label: Option<String>,
}

impl Placed {
    pub fn end(&self) -> usize {
        self.start + self.run.text.len()
    }

    /// The file whose glyph the chip carries: a mention's, and nothing else's.
    pub fn file(&self) -> Option<String> {
        (self.label.is_some() && self.run.kind == Kind::Mention).then(|| mention_path(&self.run.text))
    }
}

/// The runs with their offsets, and the chip decision made for each.
///
/// A tag becomes a chip only once the caret has left it, or it would change
/// shape under the reader on every letter of a path. Either edge counts as in
/// it: the end is where the caret sits while a tag is typed. A `caret` of
/// `None` is a box without focus, where every tag is a chip.
pub fn place(runs: Vec<Segment>, caret: Option<usize>) -> Vec<Placed> {
    let mut start = 0;
    runs.into_iter()
        .map(|run| {
            let end = start + run.text.len();
            let editing = caret.is_some_and(|at| (start..=end).contains(&at));
            let label = if editing { None } else { chip_label(&run) };
            let placed = Placed { run, start, label };
            start = end;
            placed
        })
        .collect()
}
