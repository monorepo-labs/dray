//! jsdiff's diff, step for step (`diff` 9.0.0, `libesm/diff/base.js`).
//!
//! Which of several equally short diffs comes out depends on the order the
//! paths are walked in, so this keeps that order: another algorithm would draw
//! other hunks and other `+N -M` than the React app does.

use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Same,
    Added,
    Removed,
}

/// A run of tokens that are all one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub kind: Kind,
    pub count: usize,
}

struct Node {
    run: Run,
    before: Option<Rc<Node>>,
}

impl Drop for Node {
    /// A long chain dropped link by link would recurse once per run.
    fn drop(&mut self) {
        let mut next = self.before.take();
        while let Some(mut node) = next.and_then(|n| Rc::try_unwrap(n).ok()) {
            next = node.before.take();
        }
    }
}

#[derive(Clone)]
struct Path {
    old: isize,
    last: Option<Rc<Node>>,
}

impl Path {
    /// This path with one more token added or removed.
    fn step(&self, kind: Kind) -> Path {
        let node = match &self.last {
            Some(last) if last.run.kind == kind => Node {
                run: Run {
                    kind,
                    count: last.run.count + 1,
                },
                before: last.before.clone(),
            },
            last => Node {
                run: Run { kind, count: 1 },
                before: last.clone(),
            },
        };
        Path {
            old: self.old + (kind == Kind::Removed) as isize,
            last: Some(Rc::new(node)),
        }
    }

    /// Follows the tokens both sides share, and answers where the new side stands.
    fn follow<T: PartialEq>(&mut self, old: &[T], new: &[T], diagonal: isize) -> isize {
        let mut at = self.old - diagonal;
        let start = at;
        while ((at + 1) as usize) < new.len()
            && ((self.old + 1) as usize) < old.len()
            && old[(self.old + 1) as usize] == new[(at + 1) as usize]
        {
            at += 1;
            self.old += 1;
        }
        if at > start {
            self.last = Some(Rc::new(Node {
                run: Run {
                    kind: Kind::Same,
                    count: (at - start) as usize,
                },
                before: self.last.take(),
            }));
        }
        at
    }

    fn runs(&self) -> Vec<Run> {
        let mut runs = Vec::new();
        let mut at = self.last.as_ref();
        while let Some(node) = at {
            runs.push(node.run);
            at = node.before.as_ref();
        }
        runs.reverse();
        runs
    }
}

/// The runs that turn `old` into `new`.
pub fn diff<T: PartialEq>(old: &[T], new: &[T]) -> Vec<Run> {
    let (old_len, new_len) = (old.len() as isize, new.len() as isize);
    let done = |path: &Path, at: isize| path.old + 1 >= old_len && at + 1 >= new_len;

    let mut first = Path { old: -1, last: None };
    let at = first.follow(old, new, 0);
    if done(&first, at) {
        return first.runs();
    }
    let most = old_len + new_len;
    // One spare diagonal each side, so reading a neighbour never leaves the vector.
    let slot = |diagonal: isize| (diagonal + most + 1) as usize;
    let mut best: Vec<Option<Path>> = vec![None; (2 * most + 3) as usize];
    best[slot(0)] = Some(first);

    let (mut low, mut high) = (isize::MIN, isize::MAX);
    for edits in 1..=most {
        let mut diagonal = low.max(-edits);
        while diagonal <= high.min(edits) {
            let remove = best[slot(diagonal - 1)].take();
            let add = &best[slot(diagonal + 1)];
            let can_add = add.as_ref().is_some_and(|p| {
                let at = p.old - diagonal;
                0 <= at && at < new_len
            });
            let can_remove = remove.as_ref().is_some_and(|p| p.old + 1 < old_len);
            let mut path = match (add, &remove) {
                (Some(add), remove) if can_add && (!can_remove || remove.as_ref().is_some_and(|r| r.old < add.old)) => {
                    add.step(Kind::Added)
                }
                (_, Some(remove)) if can_remove => remove.step(Kind::Removed),
                _ => {
                    best[slot(diagonal)] = None;
                    diagonal += 2;
                    continue;
                }
            };
            let at = path.follow(old, new, diagonal);
            if done(&path, at) {
                return path.runs();
            }
            if path.old + 1 >= old_len {
                high = high.min(diagonal - 1);
            }
            if at + 1 >= new_len {
                low = low.max(diagonal + 1);
            }
            best[slot(diagonal)] = Some(path);
            diagonal += 2;
        }
    }
    Vec::new()
}
