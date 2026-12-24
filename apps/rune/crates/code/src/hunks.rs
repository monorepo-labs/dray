//! A diff the way `@pierre/diffs` cuts one: `parseDiffFromFile`'s hunks and
//! its pairing of changed lines. [`crate::rows`] lays them out.

use std::collections::HashMap;
use std::ops::Range;

use crate::myers::{Kind as Run, diff};
use crate::sides::{Counts, js_space};

/// Unchanged lines kept each side of a change (jsdiff's default).
const CONTEXT: usize = 4;
/// Most line pairs compared when a block's sides differ in length.
const MAX_COMPARISONS: usize = 4096;
/// How much closer, per pair, another alignment must be to be taken.
const MIN_GAIN: f64 = 0.5;

/// A text and where its lines are, each with its own newline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    lines: Vec<Range<usize>>,
}

impl Text {
    /// `text`, cut after each newline.
    pub fn new(text: &str) -> Text {
        let mut lines = Vec::new();
        let mut start = 0;
        for (at, _) in text.match_indices('\n') {
            lines.push(start..at + 1);
            start = at + 1;
        }
        if start < text.len() {
            lines.push(start..text.len());
        }
        Text {
            text: text.into(),
            lines,
        }
    }

    /// How many lines it has.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Whether it has no line.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Line `at` without its newline, and where it starts in the text.
    pub fn line(&self, at: usize) -> (usize, &str) {
        let line = self.raw(at);
        let line = match line.strip_suffix('\n') {
            Some(line) => line.strip_suffix('\r').unwrap_or(line),
            None => line,
        };
        (self.lines.get(at).map_or(0, |r| r.start), line)
    }

    fn raw(&self, at: usize) -> &str {
        self.lines.get(at).map_or("", |r| &self.text[r.clone()])
    }

    /// `end` is past the last line, and that line has no newline.
    fn open_at(&self, end: usize) -> bool {
        end == self.len() && end > 0 && !self.raw(end - 1).ends_with('\n')
    }
}

/// Lines inside a hunk that are all unchanged, or all changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Same(usize),
    Change { removed: usize, added: usize },
}

/// A change and the unchanged lines round it. Lines count from 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    /// Unchanged lines hidden between the hunk before and this one.
    pub hidden: usize,
    pub blocks: Vec<Block>,
    pub removed: usize,
    pub added: usize,
    /// The hunk holds that side's last line, and it has no newline.
    pub old_open: bool,
    pub new_open: bool,
}

/// A split view of a new or deleted file is one column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Edited,
    New,
    Deleted,
}

/// Two texts and what lies between them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    pub old: Text,
    pub new: Text,
    pub change: Change,
    pub hunks: Vec<Hunk>,
}

impl FileDiff {
    /// `old` is `None` where the file did not exist.
    pub fn new(old: Option<&str>, new: &str) -> FileDiff {
        let change = match (old, new) {
            (None, _) => Change::New,
            (Some(""), new) if !new.is_empty() => Change::New,
            (Some(old), "") if !old.is_empty() => Change::Deleted,
            _ => Change::Edited,
        };
        let (old, new) = (Text::new(old.unwrap_or("")), Text::new(new));
        let mut hunks = cut(&old, &new);
        let mut end = 0;
        for hunk in &mut hunks {
            hunk.hidden = hunk.new_start - end;
            end = hunk.new_start + hunk.new_count;
            realign(hunk, &old, &new);
        }
        FileDiff {
            old,
            new,
            change,
            hunks,
        }
    }

    /// Lines added and removed.
    pub fn counts(&self) -> Counts {
        self.hunks.iter().fold(Counts::default(), |c, h| Counts {
            added: c.added + h.added,
            removed: c.removed + h.removed,
        })
    }

    /// The longer side's lines: what the number column is sized for.
    pub fn total_lines(&self) -> usize {
        self.old.len().max(self.new.len())
    }

    /// Unchanged lines after the last hunk.
    pub fn tail(&self) -> usize {
        match self.hunks.last() {
            Some(h) if !self.old.is_empty() => self.new.len().saturating_sub(h.new_start + h.new_count),
            _ => 0,
        }
    }
}

/// jsdiff's `structuredPatch` over its `diffLines`.
fn cut(old: &Text, new: &Text) -> Vec<Hunk> {
    // The walk compares lines many times over, and numbers compare faster than text.
    let mut seen: HashMap<&str, u32> = HashMap::new();
    let mut number = |line| {
        let next = seen.len() as u32;
        *seen.entry(line).or_insert(next)
    };
    let old_ids: Vec<u32> = (0..old.len()).map(|i| number(old.raw(i))).collect();
    let new_ids: Vec<u32> = (0..new.len()).map(|i| number(new.raw(i))).collect();
    let runs = diff(&old_ids, &new_ids);

    let mut hunks = Vec::new();
    let mut open: Option<Hunk> = None;
    let (mut old_at, mut new_at, mut before) = (0, 0, 0);
    for (i, run) in runs.iter().enumerate() {
        let n = run.count;
        if run.kind == Run::Same {
            if let Some(mut hunk) = open.take() {
                let joins = n <= CONTEXT * 2 && i + 1 < runs.len();
                let keep = if joins { n } else { n.min(CONTEXT) };
                hunk.keep(keep);
                hunk.old_open |= old.open_at(old_at + keep);
                hunk.new_open |= new.open_at(new_at + keep);
                if joins {
                    open = Some(hunk);
                } else {
                    hunks.push(hunk);
                }
            }
            (old_at, new_at, before) = (old_at + n, new_at + n, n);
            continue;
        }
        let hunk = open.get_or_insert_with(|| {
            let lead = before.min(CONTEXT);
            let mut hunk = Hunk {
                old_start: old_at - lead,
                new_start: new_at - lead,
                ..Hunk::default()
            };
            if lead > 0 {
                hunk.keep(lead);
            }
            hunk
        });
        if run.kind == Run::Added {
            hunk.change(0, n);
            new_at += n;
            hunk.new_open |= new.open_at(new_at);
        } else {
            hunk.change(n, 0);
            old_at += n;
            hunk.old_open |= old.open_at(old_at);
        }
        before = 0;
    }
    hunks.extend(open);
    hunks
}

impl Hunk {
    fn keep(&mut self, n: usize) {
        self.blocks.push(Block::Same(n));
        self.old_count += n;
        self.new_count += n;
    }

    fn change(&mut self, old: usize, new: usize) {
        if let Some(Block::Change { removed, added }) = self.blocks.last_mut() {
            *removed += old;
            *added += new;
        } else {
            self.blocks.push(Block::Change {
                removed: old,
                added: new,
            });
        }
        self.removed += old;
        self.old_count += old;
        self.added += new;
        self.new_count += new;
    }
}

/// Splits a block whose sides differ in length so the lines it pairs are the
/// ones alike, not the ones that happen to stand level.
fn realign(hunk: &mut Hunk, old: &Text, new: &Text) {
    let (mut old_at, mut new_at) = (hunk.old_start, hunk.new_start);
    let mut blocks = Vec::with_capacity(hunk.blocks.len());
    for &block in &hunk.blocks {
        let (removed, added) = match block {
            Block::Same(n) => (n, n),
            Block::Change { removed, added } => (removed, added),
        };
        let shift = match block {
            Block::Same(_) => 0,
            Block::Change { .. } => best_shift(removed, added, old_at, new_at, old, new),
        };
        if shift == 0 {
            blocks.push(block);
        } else {
            let pairs = removed.min(added);
            let alone = |n| match added > removed {
                true => Block::Change { removed: 0, added: n },
                false => Block::Change { removed: n, added: 0 },
            };
            blocks.push(alone(shift));
            blocks.push(Block::Change {
                removed: pairs,
                added: pairs,
            });
            let rest = removed.max(added) - pairs - shift;
            blocks.extend((rest > 0).then(|| alone(rest)));
        }
        (old_at, new_at) = (old_at + removed, new_at + added);
    }
    hunk.blocks = blocks;
}

/// How far down the longer side the shorter one lines up best.
fn best_shift(removed: usize, added: usize, old_at: usize, new_at: usize, old: &Text, new: &Text) -> usize {
    let (pairs, spare) = (removed.min(added), removed.abs_diff(added));
    if pairs == 0 || spare == 0 || pairs * (spare + 1) > MAX_COMPARISONS {
        return 0;
    }
    let bare = |text: &Text, at: usize, n: usize| -> Vec<Vec<u16>> {
        (at..at + n)
            .map(|i| {
                let line: String = text.raw(i).chars().filter(|c| !js_space(*c)).collect();
                line.encode_utf16().collect()
            })
            .collect()
    };
    let (old, new) = (bare(old, old_at, removed), bare(new, new_at, added));
    let score = |shift: usize| -> f64 {
        let (a, b) = if added > removed { (0, shift) } else { (shift, 0) };
        (0..pairs).map(|p| likeness(&old[p + a], &new[p + b])).sum()
    };
    let (mut best, mut most) = (0, score(0) + pairs as f64 * MIN_GAIN);
    for shift in 1..=spare {
        let score = score(shift);
        if score > most {
            (best, most) = (shift, score);
        }
    }
    best
}

/// How much of the longer line the two share at their ends, from 0 to 1.
fn likeness(a: &[u16], b: &[u16]) -> f64 {
    if a == b {
        return 1.0;
    }
    let (long, short) = (a.len().max(b.len()), a.len().min(b.len()));
    if short == 0 {
        return 0.0;
    }
    let head = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let back = a.iter().rev().zip(b.iter().rev());
    let tail = back.take(short - head).take_while(|(a, b)| a == b).count();
    (head + tail) as f64 / long as f64
}
