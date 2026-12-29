//! A whole file's colours, for a list that lays its own lines out.

use std::ops::Range;

use rune::Span;

use crate::highlight::{MAX_LINES, Paint, of_file};
use crate::look::CodeLook;

/// The colours of a file, in every theme at once.
pub struct FileColours(Paint);

impl FileColours {
    /// Reads the whole of `text`, which takes a while for a long one.
    pub fn new(path: &str, text: &str) -> FileColours {
        let lang = of_file(path).filter(|_| text.split('\n').count() <= MAX_LINES);
        FileColours(Paint::of_file(lang, text))
    }

    /// `line`'s own, counted from its start. `line` is a range of the text's bytes.
    pub fn spans(&self, look: &CodeLook, line: Range<usize>) -> Vec<Span> {
        self.0.on(line).map(|(run, ink)| look.inks.paint(run, ink)).collect()
    }
}
