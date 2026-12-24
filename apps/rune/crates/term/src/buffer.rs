//! Lines of the screen and its scrollback as text by the column, for selecting,
//! linking and moving about in them.

use std::rc::Rc;
use terminal::TerminalRow;

/// One row of cells. An empty cell was never written; a space was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    text: String,
    /// Where each cell's text ends.
    ends: Vec<u32>,
    widths: Vec<u8>,
    /// This row carries on the one above.
    pub wrapped: bool,
}

/// Rows counted from the top of the scrollback.
pub trait Buffer {
    fn cols(&self) -> usize;
    /// Rows on screen.
    fn rows(&self) -> usize;
    /// Rows in all.
    fn len(&self) -> usize;
    /// Row `y`, or `None` outside.
    fn line(&mut self, y: isize) -> Option<Rc<Line>>;

    /// `y` carries on the row above it.
    fn wrapped(&mut self, y: isize) -> bool {
        self.line(y).is_some_and(|l| l.wrapped)
    }

    /// The rows that hold `y`'s whole line.
    fn wrapped_range(&mut self, y: isize) -> (isize, isize) {
        let (mut first, mut last) = (y, y);
        while first > 0 && self.wrapped(first) {
            first -= 1;
        }
        while last + 1 < self.len() as isize && self.wrapped(last + 1) {
            last += 1;
        }
        (first, last)
    }
}

impl Line {
    /// Reads the emulator's row, whose blank tail it leaves off.
    pub fn read(row: &TerminalRow, cols: usize, wrapped: bool) -> Line {
        let mut line = Line {
            wrapped,
            ..Line::default()
        };
        let mut room = 0;
        for cell in row.cells.iter().take(cols) {
            let mut text = String::new();
            cell.grapheme.push_to(&row.text, &mut text);
            // A last column too narrow for the wide character that wrapped is empty, and one wide.
            let width = match cell.width {
                0 if room == 0 => 1,
                width => width,
            };
            room = (width as usize + room).saturating_sub(1);
            line.push(&text, width);
        }
        // One that carries on was written to its end, in blanks where it says nothing.
        let tail = if row.wrapped { " " } else { "" };
        while line.widths.len() < cols {
            line.push(tail, 1);
        }
        line
    }

    fn push(&mut self, text: &str, width: u8) {
        self.text.push_str(text);
        self.ends.push(self.text.len() as u32);
        self.widths.push(width);
    }

    /// Columns in the row.
    pub fn cols(&self) -> usize {
        self.widths.len()
    }

    /// What `col` holds: nothing for a cell never written, or a wide character's second half.
    pub fn cell(&self, col: usize) -> &str {
        let Some(&end) = self.ends.get(col) else {
            return "";
        };
        let start = col.checked_sub(1).map_or(0, |i| self.ends[i]);
        &self.text[start as usize..end as usize]
    }

    /// Columns the character at `col` takes, 0 for a second half.
    pub fn width(&self, col: usize) -> usize {
        self.widths.get(col).copied().unwrap_or(0) as usize
    }

    fn trimmed(&self) -> usize {
        (0..self.cols())
            .rev()
            .find(|&i| !self.cell(i).is_empty())
            .map_or(0, |i| i + self.width(i))
    }

    /// The text from `start` up to `end`, `trim` leaving off cells never written at the end.
    pub fn slice(&self, trim: bool, start: usize, end: usize) -> String {
        let mut out = String::new();
        self.each(trim, start, end, |_, text| out.push_str(text));
        out
    }

    /// Calls `f` with each character of [`Line::slice`] and its column.
    pub fn each(&self, trim: bool, start: usize, end: usize, mut f: impl FnMut(usize, &str)) {
        let end = end.min(if trim { self.trimmed() } else { self.cols() });
        let mut col = start;
        while col < end {
            f(col, Some(self.cell(col)).filter(|c| !c.is_empty()).unwrap_or(" "));
            col += self.width(col).max(1);
        }
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;

    /// Lines typed out in a test, wrapped as a terminal wraps them.
    pub struct Fake {
        pub cols: usize,
        pub rows: usize,
        pub lines: Vec<Rc<Line>>,
    }

    /// `text` in cells, a CJK character taking two.
    pub fn line(text: &str, cols: usize, wrapped: bool) -> Rc<Line> {
        let mut line = Line {
            wrapped,
            ..Line::default()
        };
        for c in text.chars() {
            let wide = ('\u{1100}'..='\u{ffef}').contains(&c) && c > '\u{2e80}';
            line.push(&c.to_string(), if wide { 2 } else { 1 });
            if wide {
                line.push("", 0);
            }
        }
        while line.cols() < cols {
            line.push("", 1);
        }
        Rc::new(line)
    }

    impl Fake {
        /// A line starting with `↳` wraps the one above it.
        pub fn new(cols: usize, rows: usize, lines: &[&str]) -> Fake {
            let lines = lines
                .iter()
                .map(|l| match l.strip_prefix('↳') {
                    Some(l) => line(l, cols, true),
                    None => line(l, cols, false),
                })
                .collect();
            Fake { cols, rows, lines }
        }
    }

    impl Buffer for Fake {
        fn cols(&self) -> usize {
            self.cols
        }
        fn rows(&self) -> usize {
            self.rows
        }
        fn len(&self) -> usize {
            self.lines.len()
        }
        fn line(&mut self, y: isize) -> Option<Rc<Line>> {
            self.lines.get(usize::try_from(y).ok()?).cloned()
        }
    }
}
