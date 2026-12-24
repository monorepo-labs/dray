//! The rows a diff draws: which lines show, what is folded, which halves are
//! blank (`@pierre/diffs`' `DiffRowCursor` and `DiffLayout`).

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::hunks::{Block, FileDiff, Hunk};
use crate::lines::Press;

/// A fold no longer than this is drawn open.
const FOLD_MIN: usize = 1;
/// Lines one press of a fold's arrow shows.
pub const FOLD_STEP: usize = 100;

/// Which arrow of a fold was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// More of the lines after the hunk above.
    Up,
    /// More of the lines before the hunk below.
    Down,
    Both,
    /// Everything the fold hides.
    All,
}

/// What a reader has opened in one diff: hidden lines, and long lines shown
/// whole. Whoever draws the diff keeps one of these for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Opened {
    folds: BTreeMap<usize, (usize, usize)>,
    old: BTreeSet<usize>,
    new: BTreeSet<usize>,
    /// The text those lines are of.
    of: u64,
}

impl Opened {
    /// Does what the press asks.
    pub fn press(&mut self, press: Press) {
        match press {
            Press::Fold(index, way) => self.open(index, way),
            Press::Line(line, of) => self.show_line(line, of),
        }
    }

    /// Opens fold `index` that way.
    pub(crate) fn open(&mut self, index: usize, way: Way) {
        let n = if way == Way::All { usize::MAX } else { FOLD_STEP };
        let (start, end) = self.folds.entry(index).or_default();
        if way != Way::Down {
            *start = start.saturating_add(n);
        }
        if way != Way::Up {
            *end = end.saturating_add(n);
        }
    }

    /// Shows a line past the length lines are cut at whole, on each side it stands on.
    /// `of` names the text; those of another are forgotten.
    pub(crate) fn show_line(&mut self, line: Line, of: u64) {
        if self.of != of {
            self.old.clear();
            self.new.clear();
            self.of = of;
        }
        self.old.extend(line.old);
        self.new.extend(line.new);
    }

    /// Changes with what is open: part of a `memo` version.
    pub fn version(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        self.hash(&mut hash);
        hash.finish()
    }

    /// Whether `line` of that text was asked for whole.
    pub(crate) fn shows(&self, line: Line, of: u64) -> bool {
        self.of == of
            && match line.kind {
                Kind::Removed => line.old.is_some_and(|at| self.old.contains(&at)),
                _ => line.new.is_some_and(|at| self.new.contains(&at)),
            }
    }

    /// Lines shown at each end of a fold of `range`.
    fn ends(&self, index: usize, range: usize) -> (usize, usize) {
        let (start, end) = self.folds.get(&index).copied().unwrap_or_default();
        if range <= FOLD_MIN || start.saturating_add(end) >= range {
            return (range, 0);
        }
        (start, end)
    }
}

/// What happened to a line, for its colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Same,
    Added,
    Removed,
}

/// A line of either side, or of both where nothing changed. Counts from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub old: Option<usize>,
    pub new: Option<usize>,
    /// The other side's line it is paired with, whose words it is marked against.
    pub partner: Option<usize>,
}

/// Where a fold stands, which decides its arrows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    First,
    Middle,
    Last,
}

/// Unchanged lines not shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    /// What [`Opened::open`] knows it by.
    pub index: usize,
    pub hidden: usize,
    /// How many there were before any were opened.
    pub range: usize,
    pub place: Place,
}

/// What stands in one column of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Line(Line),
    /// Nothing on this side, and how many blanks stand over it in one run.
    Blank(usize),
    /// "No newline at end of file".
    Open(Kind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Fold(Fold),
    One(Cell),
    /// The old side, then the new.
    Two(Cell, Cell),
}

/// The diff's rows from the top, in one column or, `split`, in two.
pub fn rows(diff: &FileDiff, split: bool, opened: &Opened) -> Vec<Row> {
    let mut out = Rows {
        split,
        rows: Vec::new(),
    };
    for (index, hunk) in diff.hunks.iter().enumerate() {
        let (start, end) = opened.ends(index, hunk.hidden);
        out.same(hunk.old_start - hunk.hidden, hunk.new_start - hunk.hidden, start);
        out.fold(Fold {
            index,
            hidden: hunk.hidden - start - end,
            range: hunk.hidden,
            place: if index == 0 { Place::First } else { Place::Middle },
        });
        out.same(hunk.old_start - end, hunk.new_start - end, end);
        out.hunk(hunk);
    }
    if let Some(hunk) = diff.hunks.last() {
        let (index, range) = (diff.hunks.len(), diff.tail());
        // Nothing below it to open from, so only its start counts.
        let start = match opened.folds.get(&index) {
            _ if range <= FOLD_MIN => range,
            Some((start, _)) => range.min(*start),
            None => 0,
        };
        out.same(hunk.old_start + hunk.old_count, hunk.new_start + hunk.new_count, start);
        out.fold(Fold {
            index,
            hidden: range - start,
            range,
            place: Place::Last,
        });
    }
    out.rows
}

struct Rows {
    split: bool,
    rows: Vec<Row>,
}

impl Rows {
    fn fold(&mut self, fold: Fold) {
        if fold.hidden > 0 {
            self.rows.push(Row::Fold(fold));
        }
    }

    fn same(&mut self, old: usize, new: usize, n: usize) {
        for i in 0..n {
            let cell = Cell::Line(Line {
                kind: Kind::Same,
                old: Some(old + i),
                new: Some(new + i),
                partner: None,
            });
            let row = if self.split {
                Row::Two(cell, cell)
            } else {
                Row::One(cell)
            };
            self.rows.push(row);
        }
    }

    fn hunk(&mut self, hunk: &Hunk) {
        let (mut old, mut new) = (hunk.old_start, hunk.new_start);
        // One run of blanks can go on through the blocks a realigned change was split into.
        let (mut left, mut right) = (0, 0);
        for (i, block) in hunk.blocks.iter().enumerate() {
            let last = i + 1 == hunk.blocks.len();
            match *block {
                Block::Same(n) => {
                    self.same(old, new, n);
                    (left, right) = (0, 0);
                    if last {
                        self.end(Kind::Same, hunk);
                    }
                    (old, new) = (old + n, new + n);
                }
                Block::Change { removed, added } => {
                    let pairs = removed.min(added);
                    let gone = |i| {
                        Cell::Line(Line {
                            kind: Kind::Removed,
                            old: Some(old + i),
                            new: None,
                            partner: (i < pairs).then_some(new + i),
                        })
                    };
                    let come = |i| {
                        Cell::Line(Line {
                            kind: Kind::Added,
                            old: None,
                            new: Some(new + i),
                            partner: (i < pairs).then_some(old + i),
                        })
                    };
                    if self.split {
                        for i in 0..removed.max(added) {
                            let row = match (i < removed, i < added) {
                                (true, true) => {
                                    (left, right) = (0, 0);
                                    Row::Two(gone(i), come(i))
                                }
                                (true, false) => {
                                    (left, right) = (0, right + 1);
                                    Row::Two(gone(i), Cell::Blank(right - 1))
                                }
                                _ => {
                                    (left, right) = (left + 1, 0);
                                    Row::Two(Cell::Blank(left - 1), come(i))
                                }
                            };
                            self.rows.push(row);
                        }
                        if last {
                            self.end(Kind::Removed, hunk);
                        }
                    } else {
                        self.rows.extend((0..removed).map(|i| Row::One(gone(i))));
                        if last && hunk.old_open && removed > 0 {
                            self.rows.push(Row::One(Cell::Open(Kind::Removed)));
                        }
                        self.rows.extend((0..added).map(|i| Row::One(come(i))));
                        if last && hunk.new_open && added > 0 {
                            self.rows.push(Row::One(Cell::Open(Kind::Added)));
                        }
                    }
                    (old, new) = (old + removed, new + added);
                }
            }
        }
    }

    /// Marks each side whose file ends in this hunk without a newline.
    fn end(&mut self, kind: Kind, hunk: &Hunk) {
        if !hunk.old_open && !hunk.new_open {
            return;
        }
        if !self.split {
            // Unchanged, so the one line stands for both sides.
            self.rows.push(Row::One(Cell::Open(kind)));
            return;
        }
        let side = |open, kind| if open { Cell::Open(kind) } else { Cell::Blank(0) };
        let new = if kind == Kind::Same { kind } else { Kind::Added };
        self.rows
            .push(Row::Two(side(hunk.old_open, kind), side(hunk.new_open, new)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each row as `old|new`, or one cell: a line's number, `/` for a blank, `!` for no newline.
    fn drawn(old: &str, new: &str, split: bool) -> String {
        let cell = |cell: Cell| match cell {
            Cell::Line(line) => line.new.or(line.old).map_or(String::new(), |at| (at + 1).to_string()),
            Cell::Blank(over) => "/".repeat(over + 1),
            Cell::Open(_) => "!".into(),
        };
        let rows = rows(&FileDiff::new(Some(old), new), split, &Opened::default());
        let spelled = rows.into_iter().map(|row| match row {
            Row::Fold(_) => "~".into(),
            Row::One(one) => cell(one),
            Row::Two(old, new) => format!("{}|{}", cell(old), cell(new)),
        });
        spelled.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_missing_newline_has_a_row_and_blanks_fill_the_other_side() {
        assert_eq!(drawn("a\nb", "a\nb\n", false), "1 2 ! 2");
        assert_eq!(drawn("a\nb", "a\nb\n", true), "1|1 2|2 !|/");
        assert_eq!(drawn("a\nb\n", "a\nc", false), "1 2 2 !");
        assert_eq!(drawn("a\nb\n", "a\nc", true), "1|1 2|2 /|!");
        assert_eq!(drawn("a\nz", "b\nz", false), "1 1 2 !");
        assert_eq!(drawn("a\nz", "b\nz", true), "1|1 2|2 !|!");
        assert_eq!(drawn("a\n", "a\nb\nc\n", true), "1|1 /|2 //|3");
        assert_eq!(drawn("a\nb\nc\n", "a\n", true), "1|1 2|/ 3|//");
    }

    #[test]
    fn a_line_shown_whole_is_cut_again_once_the_text_changes() {
        let line = |at| Line {
            kind: Kind::Added,
            old: None,
            new: Some(at),
            partner: None,
        };
        let mut opened = Opened::default();
        opened.press(Press::Fold(0, Way::Up));
        let folds = opened.folds.clone();
        opened.press(Press::Line(line(3), 1));
        opened.press(Press::Line(line(4), 1));
        assert!(opened.shows(line(3), 1) && opened.shows(line(4), 1));
        assert!(!opened.shows(line(3), 2));
        opened.press(Press::Line(line(5), 2));
        assert!(opened.shows(line(5), 2) && !opened.shows(line(3), 2));
        assert_eq!(opened.folds, folds, "folds stay as the reader left them");
    }
}
