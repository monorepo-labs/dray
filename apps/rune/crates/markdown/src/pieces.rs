//! Long blocks drawn in pieces, each kept as it is while the words after it go
//! on arriving. Rune lays a text out whole for any change to it, so a paragraph,
//! list or table thousands of lines long would cost its whole length each frame.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use rune::{El, SelectedText, TextSelection, TextStyle, memo};

use crate::render::Draw;
use crate::run::{Ink, JOINER, Run};
use crate::tree::Node;

/// Items of a list, or rows of a table, in one piece.
pub const GROUP: usize = 32;
/// Lines of a paragraph in one piece.
const LINES: usize = 32;
/// Lines that must stand after a cut: the last ones still move as words arrive.
const LOOSE: usize = 2;
/// The most text measured to find one cut.
const SPAN: usize = 5000;
/// No fewer bytes than this fill a piece's lines, so less is not measured.
const SHORT: usize = 1000;
const KEPT: usize = 8192;

/// How many columns a cell lies over, and how wide it asks to be.
pub type Asked = Vec<Vec<(usize, f32)>>;

thread_local! {
    /// The first cut in a text at a width, by a hash of both.
    static CUTS: RefCell<HashMap<u64, Option<usize>>> = RefCell::default();
    static ASKED: RefCell<HashMap<u64, Rc<Asked>>> = RefCell::default();
    /// How wide a piece of a list would like to be.
    static WIDEST: RefCell<HashMap<u64, f32>> = RefCell::default();
}

fn kept<T: Clone>(all: &RefCell<HashMap<u64, T>>, key: u64, make: impl FnOnce() -> T) -> T {
    if let Some(found) = all.borrow().get(&key) {
        return found.clone();
    }
    let made = make();
    let mut all = all.borrow_mut();
    if all.len() >= KEPT {
        all.clear();
    }
    all.insert(key, made.clone());
    made
}

/// What names a message's texts and pieces, one after another within a piece.
pub struct Names {
    scope: RefCell<String>,
    count: Cell<usize>,
}

impl Names {
    pub fn new(key: &str) -> Names {
        Names {
            scope: RefCell::new(format!("{key}/t")),
            count: Cell::new(0),
        }
    }

    pub fn next(&self) -> String {
        let n = self.count.replace(self.count.get() + 1);
        format!("{}/{n}", self.scope.borrow())
    }

    /// Names what `f` draws within `scope`, from the first on. One kept instead of
    /// drawn then leaves the names after it as they were.
    pub fn within<T>(&self, scope: &str, f: impl FnOnce() -> T) -> T {
        let outer = (self.scope.replace(scope.into()), self.count.replace(0));
        let out = f();
        self.scope.replace(outer.0);
        self.count.set(outer.1);
        out
    }
}

/// Whether some paragraph of `source` may be long enough to cut, for which the
/// message has to say how wide it is.
pub fn may_cut(source: &str) -> bool {
    source.len() >= SHORT && source.split("\n\n").any(|p| p.len() >= SHORT)
}

impl Draw<'_> {
    /// Whether `node` draws the same whatever else the message holds and whatever
    /// the reader did. Tables, folds and fences are numbered through the message
    /// and turn over, and a picture arrives.
    pub fn steady(&self, node: &Node) -> bool {
        match node {
            Node::Text(_) => true,
            Node::Picture { .. } | Node::Pictures(_) => false,
            Node::Path { path, kids, .. } => {
                self.absolute(path).is_none_or(|p| self.shows(&p).is_none()) && self.steady_all(kids)
            }
            Node::El(e) => {
                !matches!(e.tag.as_str(), "table" | "details" | "pre" | "img" | "video") && self.steady_all(&e.kids)
            }
        }
    }

    pub fn steady_all(&self, nodes: &[Node]) -> bool {
        nodes.iter().all(|n| self.steady(n))
    }

    /// Everything but its own words that a piece here reads.
    pub fn stamp(&self, ink: Ink) -> u64 {
        let place = self.place.get();
        let mut hash = DefaultHasher::new();
        (self.base, rune::text::font_epoch(), place.room.to_bits()).hash(&mut hash);
        (place.item, place.column, place.indent.to_bits()).hash(&mut hash);
        ink.hash(&mut hash);
        hash.finish()
    }

    /// The piece `name`, drawn again only when `version` says so.
    pub fn piece(&self, name: String, version: Option<u64>, draw: impl FnOnce() -> El) -> El {
        let build = || self.names.within(&name, draw);
        match version.filter(|_| self.swaps.is_none()) {
            Some(version) => memo(name.as_str(), version, build),
            None => build().key(name.clone()),
        }
    }

    /// The same, for a piece whose texts say how wide they would like to be: one
    /// kept says what it said when it was drawn.
    pub fn asking_piece(&self, name: String, version: Option<u64>, draw: impl FnOnce() -> El) -> El {
        let Some(version) = version.filter(|_| self.place.get().column) else {
            return self.piece(name, version, draw);
        };
        let outer = self.widest.replace(0.0);
        let known = WIDEST.with_borrow(|all| all.get(&version).copied());
        let e = self.piece(name, known.map(|_| version), draw);
        let own = WIDEST.with(|all| kept(all, version, || self.widest.get()));
        self.widest.set(outer.max(own));
        e
    }

    /// What the rows hashed as `version` ask for, from `measure` the first time.
    pub fn asked(&self, version: Option<u64>, measure: impl FnOnce() -> Asked) -> Rc<Asked> {
        match version {
            Some(version) => ASKED.with(|all| kept(all, version, || Rc::new(measure()))),
            None => Rc::new(measure()),
        }
    }
}

/// Where to cut `run`, set in `font` and `width` wide, so that each piece starts a
/// line that started there anyway. Told by the text alone: however it arrived,
/// it is cut in the same places.
pub fn cuts(run: &Run, font: TextStyle, width: f32) -> Vec<usize> {
    let mut out = Vec::new();
    if !run.may_cut() || !width.is_finite() {
        return out;
    }
    let mut from = 0;
    while run.at() - from >= SHORT {
        let to = run.floor(from + SPAN);
        let mut hash = DefaultHasher::new();
        run.stamp(from..to, &mut hash);
        (
            width.to_bits(),
            font.size.to_bits(),
            font.weight.to_bits(),
            rune::text::font_epoch(),
        )
            .hash(&mut hash);
        let cut = CUTS.with(|all| kept(all, hash.finish(), || cut(run, from, to, font, width)));
        let Some(cut) = cut else { break };
        from += cut;
        out.push(from);
    }
    out
}

/// How far past `from` the next piece starts.
fn cut(run: &Run, from: usize, to: usize, font: TextStyle, width: f32) -> Option<usize> {
    let lines = run.lines(from..to, font, width);
    // A span with fewer lines than a piece holds is cut near its end instead.
    let last = match lines.len() {
        n if n >= LINES + LOOSE => LINES,
        n if to < run.at() && n > 2 * LOOSE => n - LOOSE,
        _ => return None,
    };
    // Not through a link or code, which would come apart, where there is a choice.
    let whole = (last / 2 + 1..=last).rev().find(|i| run.parts_at(lines[*i], false));
    let at = whole.or_else(|| run.parts_at(lines[last], true).then_some(last))?;
    Some(lines[at] - from).filter(|n| *n > 0)
}

/// Has a selection inside `e` copy a paragraph set in pieces as one. Rune puts a
/// new line between any two texts, and in rich text a paragraph: such a copy is
/// plain.
pub fn copies_whole(e: El) -> El {
    e.selection_copy(joined).selection_copy_html(|_| None)
}

fn joined(selection: &TextSelection) -> Option<String> {
    let texts: Vec<_> = selection.texts().iter().filter(|t| t.is_selected()).collect();
    // Two pieces of one paragraph, and whether no new line stood between them.
    let pieces = |a: &SelectedText, b: &SelectedText| -> bool {
        let part = |t: &SelectedText| {
            let (name, nth) = t.key()?.rsplit_once('/')?;
            Some((name.to_string(), nth.parse::<usize>().ok()?))
        };
        let next = part(a).zip(part(b)).is_some_and(|(a, b)| a.0 == b.0 && a.1 + 1 == b.1);
        next && a.range().end == a.len()
    };
    let runs_on = |a: &SelectedText, b: &SelectedText| pieces(a, b) && !a.content.ends_with(JOINER);
    if !texts.windows(2).any(|t| pieces(t[0], t[1])) {
        return None;
    }
    let mut out = String::with_capacity(selection.text().len());
    let mut rest = selection.text();
    for (i, text) in texts.iter().enumerate() {
        // What stands before it parts it from the last: new lines, a tab.
        let Some(at) = rest.find(text.text()) else { break };
        if i == 0 || !runs_on(texts[i - 1], text) {
            out.push_str(&rest[..at]);
        }
        out.push_str(text.text());
        rest = &rest[at + text.text().len()..];
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
#[path = "pieces_tests.rs"]
mod tests;
