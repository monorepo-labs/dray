//! `useDragReorder.ts`: drag to reorder one list.
//!
//! The item follows the pointer and the ones it passes slide aside, drawn
//! moved rather than laid out again, so the drop is judged against where items
//! sat when the drag began. One move is written on release.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use rune::{Anim, Cursor, Curve, Drag, Easing, El, Live, Phase, Tx};

/// Pointer travel before a press becomes a drag.
const DEAD_ZONE: f32 = 4.0;
/// How near an overflowing list's edge the pointer scrolls it, and how far a frame.
const EDGE: f32 = 24.0;
const SPEED: f32 = 8.0;
/// How far past the list's far edge counts as dragged out of it.
const LEAVE: f32 = 12.0;

/// The way a list runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    X,
    #[default]
    Y,
}

impl Axis {
    fn of(self, at: [f32; 2]) -> f32 {
        at[self as usize]
    }

    /// Where a rect starts and ends along this axis.
    fn span(self, rect: [f32; 4]) -> Span {
        let i = self as usize;
        Span {
            lo: rect[i],
            hi: rect[i] + rect[i + 2],
        }
    }

    /// Whether `at` is out past the far side of `list`, across the axis.
    fn left(self, at: [f32; 2], list: [f32; 4]) -> bool {
        match self {
            Axis::X => at[1] > list[1] + list[3] + LEAVE,
            Axis::Y => at[0] > list[0] + list[2] + LEAVE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    lo: f32,
    hi: f32,
}

/// Where every item sat when the drag began, and which one is held.
#[derive(Clone, Debug)]
struct Track {
    items: Vec<Span>,
    from: usize,
    /// How far an item moves to make room.
    step: f32,
}

impl Track {
    fn new(items: Vec<Span>, from: usize) -> Track {
        let gap = if items.len() > 1 {
            items[1].lo - items[0].hi
        } else {
            0.0
        };
        let step = items[from].hi - items[from].lo + gap;
        Track { items, from, step }
    }

    /// The travel held inside the list, and the place a drop there takes.
    ///
    /// The leading edge crossing a neighbour's middle is past the neighbour. The
    /// item's own middle stops exactly on the end items', so it could never pass
    /// them.
    fn at(&self, travel: f32) -> (f32, usize) {
        let own = self.items[self.from];
        let last = self.items.len() - 1;
        let d = travel.max(self.items[0].lo - own.lo).min(self.items[last].hi - own.hi);
        let mid = |i: usize| (self.items[i].lo + self.items[i].hi) / 2.0;
        let mut to = self.from;
        while to < last && own.hi + d > mid(to + 1) {
            to += 1;
        }
        while to > 0 && own.lo + d < mid(to - 1) {
            to -= 1;
        }
        (d, to)
    }

    fn offset(&self, i: usize, d: f32, to: usize) -> f32 {
        match i {
            _ if i == self.from => d,
            _ if self.from < i && i <= to => -self.step,
            _ if to <= i && i < self.from => self.step,
            _ => 0.0,
        }
    }
}

#[derive(Clone, Debug)]
struct Held {
    track: Track,
    /// The list as it was, so a drop on a changed one moves nothing.
    keys: Rc<[String]>,
    origin: f32,
    scroll: f32,
    d: f32,
    to: usize,
    moved: bool,
    /// Whether a release now would drop the item off the list.
    out: bool,
    ticked: u64,
}

/// One list's drag, kept in the app's state.
#[derive(Default)]
pub struct Reorder {
    axis: Axis,
    rects: RefCell<HashMap<String, Live<[f32; 4]>>>,
    list: Rc<ListBox>,
    held: Option<Held>,
    /// The frame a drag was let go in, whose own click opens nothing. Not a flag:
    /// a release beside the item sends no click, and would eat the next press.
    dragged: Option<u64>,
    /// The order after a drop, held until the write answers so the items don't
    /// snap back meanwhile. There for exactly as long as one is being written.
    order: Option<Vec<String>>,
}

struct ListBox {
    rect: Live<[f32; 4]>,
    /// The scroll offset and its end, along the axis.
    scroll: Cell<(f32, f32)>,
}

impl Default for ListBox {
    fn default() -> Self {
        ListBox {
            rect: Live::new([0.0; 4]),
            scroll: Cell::default(),
        }
    }
}

impl Reorder {
    /// A list running along `axis`.
    pub fn new(axis: Axis) -> Reorder {
        Reorder {
            axis,
            ..Reorder::default()
        }
    }

    /// The items in the order to draw them: as the last drop left them until its
    /// write answers.
    pub fn shown<'a, T>(&self, items: &'a [T], key: impl Fn(&T) -> String) -> Vec<&'a T> {
        let mut shown: Vec<&T> = items.iter().collect();
        if let Some(order) = &self.order {
            let place = |item: &T| order.iter().position(|k| *k == key(item)).unwrap_or(usize::MAX);
            shown.sort_by_key(|item| place(item));
        }
        shown
    }

    /// The write answered, well or not: the list's own order is drawn again.
    pub fn done(&mut self) {
        self.order = None;
    }

    /// Which item is in hand, once it has moved.
    pub fn dragging(&self) -> Option<usize> {
        self.held.as_ref().filter(|h| h.moved).map(|h| h.track.from)
    }

    /// How far item `i` is drawn from its place.
    pub fn offset(&self, i: usize) -> f32 {
        match &self.held {
            Some(h) if h.moved => h.track.offset(i, h.d, h.to),
            _ => 0.0,
        }
    }

    /// Marks the element whose children are the items. If it scrolls itself, a
    /// drag held near its edge scrolls it, so give it the key `Drags` was given.
    pub fn list(&self, e: El) -> El {
        let (list, axis) = (self.list.clone(), self.axis);
        e.drawn_rect_into(&self.list.rect).chain_scroll_offset(move |at| {
            list.scroll.set((axis.of(at.offset), axis.of(at.max)));
        })
    }

    /// Draws item `i` where the drag has it, over the others while it is in hand.
    pub fn item(&self, i: usize, key: &str, e: El) -> El {
        let mut rects = self.rects.borrow_mut();
        let rect = rects.entry(key.to_owned()).or_insert_with(|| Live::new([0.0; 4]));
        let d = self.offset(i);
        let e = e.drawn_rect_into(rect);
        let e = match self.axis {
            Axis::X => e.offset(d, 0.0),
            Axis::Y => e.offset(0.0, d),
        };
        match self.dragging() {
            None => e.offset_motion(Anim::INSTANT),
            Some(from) if from == i => e.offset_motion(Anim::INSTANT).paint_order(10),
            Some(_) => crate::moves(e).offset_motion(Curve::tween(0.15, Easing::cubic(0.0, 0.0, 0.2, 1.0))),
        }
    }

    fn begin(&mut self, keys: &Rc<[String]>, from: usize, at: [f32; 2]) -> bool {
        // Not while the last drop is still being written: the move is relative,
        // so one measured against an unconfirmed order lands wrong if it fails.
        self.held = None;
        if self.order.is_some() || from >= keys.len() {
            return false;
        }
        let mut rects = self.rects.borrow_mut();
        rects.retain(|key, _| keys.contains(key));
        let Some(spans) = keys
            .iter()
            .map(|key| rects.get(key).map(|r| self.axis.span(r.get())))
            .collect::<Option<Vec<Span>>>()
        else {
            return false;
        };
        self.held = Some(Held {
            track: Track::new(spans, from),
            keys: keys.clone(),
            origin: self.axis.of(at),
            scroll: self.list.scroll.get().0,
            d: 0.0,
            to: from,
            moved: false,
            out: false,
            ticked: 0,
        });
        true
    }

    /// The pointer is at `at` in frame `frame`. Answers where the list has to
    /// scroll, and whether anything drawn moved.
    fn follow(&mut self, at: [f32; 2], frame: u64) -> (Option<f32>, bool) {
        let (axis, list) = (self.axis, self.list.clone());
        let Some(held) = &mut self.held else {
            return (None, false);
        };
        let pointer = axis.of(at);
        if !held.moved && (pointer - held.origin).abs() < DEAD_ZONE {
            return (None, false);
        }
        held.moved = true;

        let (offset, max) = list.scroll.get();
        let edges = axis.span(list.rect.get());
        let mut scrolled = None;
        if max > 0.0 && held.ticked != frame {
            held.ticked = frame;
            let v = if pointer < edges.lo + EDGE {
                -SPEED
            } else if pointer > edges.hi - EDGE {
                SPEED
            } else {
                0.0
            };
            let next = (offset + v).clamp(0.0, max);
            if next != offset {
                list.scroll.set((next, max));
                scrolled = Some(next);
            }
        }

        // Travel counts the scroll too, which keeps it in the frame the items
        // were measured in.
        let travel = pointer - held.origin + list.scroll.get().0 - held.scroll;
        let (d, to) = held.track.at(travel);
        let changed = held.to != to;
        (held.d, held.to) = (d, to);
        (scrolled, changed)
    }

    /// Lets go: the move a drop makes, or `None` where it makes none.
    fn release(&mut self, keys: &[String], frame: u64) -> Option<(usize, usize)> {
        let held = self.held.take()?;
        self.dragged = held.moved.then_some(frame);
        (held.moved && *held.keys == *keys).then_some((held.track.from, held.to))
    }

    /// Draws a move at once and holds it until [`Reorder::done`]. Refused while
    /// another is unconfirmed, or where it goes nowhere.
    fn place(&mut self, keys: &[String], from: usize, to: usize) -> bool {
        if self.order.is_some() || to == from || to >= keys.len() || from >= keys.len() {
            return false;
        }
        let mut next = keys.to_vec();
        let item = next.remove(from);
        next.insert(to, item);
        self.order = Some(next);
        true
    }
}

/// A finished move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move<'a> {
    pub key: &'a str,
    /// How far it went, for a store that takes a step.
    pub delta: isize,
    /// Its new index, for a store that takes a place.
    pub to: usize,
}

type At<S> = Rc<dyn Fn(&mut S) -> &mut Reorder>;
type OnMove<S> = Rc<dyn Fn(&mut S, &mut Tx, Move) -> bool>;
type Click<S> = Rc<dyn Fn(&mut S, &mut Tx, &str)>;
/// Where the pointer is, while it is past the far edge.
type Past = Option<[f32; 2]>;
type Over<S> = Rc<dyn Fn(&mut S, &mut Tx, &str, Past) -> bool>;

struct Leave<S> {
    over: Over<S>,
    drop: Click<S>,
}

/// What one list's items do when dragged.
pub struct Drags<S: 'static> {
    list: String,
    keys: Rc<[String]>,
    at: At<S>,
    on_move: OnMove<S>,
    leave: Option<Leave<S>>,
    click: Option<Click<S>>,
}

impl<S> Clone for Leave<S> {
    fn clone(&self) -> Self {
        Leave {
            over: self.over.clone(),
            drop: self.drop.clone(),
        }
    }
}

impl<S: 'static> Clone for Drags<S> {
    fn clone(&self) -> Self {
        Drags {
            list: self.list.clone(),
            keys: self.keys.clone(),
            at: self.at.clone(),
            on_move: self.on_move.clone(),
            leave: self.leave.clone(),
            click: self.click.clone(),
        }
    }
}

impl<S: 'static> Drags<S> {
    /// `list` is the key of the element given to [`Reorder::list`] and `keys` the
    /// items as drawn. `on_move` answers whether a write is on its way, which
    /// must call [`Reorder::done`] once it lands or fails.
    pub fn new(
        list: impl Into<String>,
        keys: impl IntoIterator<Item = String>,
        at: impl Fn(&mut S) -> &mut Reorder + 'static,
        on_move: impl Fn(&mut S, &mut Tx, Move) -> bool + 'static,
    ) -> Drags<S> {
        Drags {
            list: list.into(),
            keys: keys.into_iter().collect(),
            at: Rc::new(at),
            on_move: Rc::new(on_move),
            leave: None,
            click: None,
        }
    }

    /// Lets an item be dragged off the list. `over` hears where the pointer is
    /// while it is past the far edge, `None` once it is back or the drag ends,
    /// and answers whether letting go there would drop it. A release while it
    /// does calls `drop` instead of moving anything.
    pub fn leaving(
        mut self,
        over: impl Fn(&mut S, &mut Tx, &str, Option<[f32; 2]>) -> bool + 'static,
        drop: impl Fn(&mut S, &mut Tx, &str) + 'static,
    ) -> Self {
        self.leave = Some(Leave {
            over: Rc::new(over),
            drop: Rc::new(drop),
        });
        self
    }

    /// For items whose press is also a click, as the sidebar's bots: a drag
    /// swallows the one its release would fire, so dropping a bot opens none.
    /// Without this an `on_press` of the item's own still hears it, which is how a
    /// dragged tab ends up picked.
    pub fn clicks(mut self, click: impl Fn(&mut S, &mut Tx, &str) + 'static) -> Self {
        self.click = Some(Rc::new(click));
        self
    }

    /// Makes `e` what item `i` is dragged by. Its own controls answer their own
    /// presses.
    pub fn grip(&self, i: usize, e: El) -> El {
        let this = self.clone();
        let e = match self.click.clone() {
            Some(click) => {
                let (at, key) = (self.at.clone(), self.keys[i].clone());
                e.on_press(move |s: &mut S, tx: &mut Tx| {
                    let state = at(s);
                    if state.dragging().is_some() || state.dragged == Some(tx.frame_id()) {
                        return tx.live_only();
                    }
                    click(s, tx, &key);
                })
            }
            None => e,
        };
        // However far it went, a press is a click too: only `clicks` swallows one.
        e.click_slop(f32::MAX)
            .on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => {
                    (this.at)(s).begin(&this.keys, i, d.window_point());
                    tx.live_only();
                }
                Phase::Move => this.moved(s, d, tx),
                Phase::Up => this.up(s, d, tx),
            })
    }

    fn moved(&self, s: &mut S, d: &Drag, tx: &mut Tx) {
        let at = d.window_point();
        let state = (self.at)(s);
        let (axis, list) = (state.axis, state.list.rect.get());
        let Some(held) = &mut state.held else {
            return tx.live_only();
        };
        let was_moving = held.moved;
        if let Some(leave) = &self.leave {
            let (past, was, key) = (axis.left(at, list), held.out, held.keys[held.track.from].clone());
            held.moved |= past;
            let out = past && (leave.over)(s, tx, &key, Some(at));
            if was && !past {
                (leave.over)(s, tx, &key, None);
            }
            if let Some(held) = &mut (self.at)(s).held {
                held.out = out;
            }
        }
        let state = (self.at)(s);
        let (scroll, made_room) = state.follow(at, d.frame_id());
        let scrolls = state.list.scroll.get().1 > 0.0;
        if state.dragging().is_none() {
            return tx.live_only();
        }
        if !was_moving {
            tx.set_cursor(Some(Cursor::Grabbing));
        }
        if let Some(scroll) = scroll {
            match axis {
                Axis::X => tx.scroll_to_x(self.list.clone(), scroll),
                Axis::Y => tx.scroll_to_y(self.list.clone(), scroll),
            }
        }
        if scrolls {
            tx.drag_repeat_next_frame();
        }
        if made_room {
            tx.animated();
        }
    }

    fn up(&self, s: &mut S, d: &Drag, tx: &mut Tx) {
        let state = (self.at)(s);
        let Some(held) = &state.held else {
            return tx.live_only();
        };
        let (out, key) = (held.out, held.keys[held.track.from].clone());
        if held.moved {
            tx.set_cursor(None);
        }
        // The drop lands where it was drawn, so nothing glides back.
        tx.instant();
        let drop = state.release(&self.keys, d.frame_id());
        if let Some(leave) = &self.leave {
            (leave.over)(s, tx, &key, None);
            if out && !d.cancelled() {
                return (leave.drop)(s, tx, &key);
            }
        }
        if let Some((from, to)) = drop.filter(|_| !d.cancelled()) {
            self.commit(s, tx, from, to);
        }
    }

    /// Moves item `from` to `to`, drawn at once and written. The keyboard comes
    /// through here too, so neither starts a move while another is unconfirmed.
    pub fn commit(&self, s: &mut S, tx: &mut Tx, from: usize, to: usize) {
        let state = (self.at)(s);
        if state.dragging().is_some() || !state.place(&self.keys, from, to) {
            return;
        }
        let moved = Move {
            key: &self.keys[from],
            delta: to as isize - from as isize,
            to,
        };
        if !(self.on_move)(s, tx, moved) {
            (self.at)(s).done();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four 100px tabs, 4 apart.
    fn track(from: usize) -> Track {
        let items = (0..4).map(|i| i as f32 * 104.0).map(|lo| Span { lo, hi: lo + 100.0 });
        Track::new(items.collect(), from)
    }

    #[test]
    fn swaps_when_the_leading_edge_passes_a_middle() {
        let t = track(0);
        assert_eq!(t.at(54.0), (54.0, 0));
        assert_eq!(t.at(54.1).1, 1);
        assert_eq!(t.at(158.1).1, 2);
        assert_eq!(track(3).at(-54.1).1, 2);
    }

    #[test]
    fn reaches_both_ends_and_stops_there() {
        assert_eq!(track(1).at(-900.0), (-104.0, 0));
        assert_eq!(track(1).at(900.0), (208.0, 3));
    }

    #[test]
    fn passed_items_step_aside_by_the_held_ones_width_and_the_gap() {
        let t = track(1);
        let offsets = |d: f32| {
            let (d, to) = t.at(d);
            [0, 1, 2, 3].map(|i| t.offset(i, d, to))
        };
        assert_eq!(offsets(208.0), [0.0, 208.0, -104.0, -104.0]);
        assert_eq!(offsets(-60.0), [104.0, -60.0, 0.0, 0.0]);
    }

    fn keys(names: &str) -> Rc<[String]> {
        names.split(' ').map(str::to_owned).collect()
    }

    /// Three 28px rows, 2 apart, in a list 88 tall.
    fn rows() -> (Reorder, Rc<[String]>) {
        let state = Reorder::new(Axis::Y);
        for (i, key) in ["a", "b", "c"].into_iter().enumerate() {
            let rect = Live::new([0.0, i as f32 * 30.0, 200.0, 28.0]);
            state.rects.borrow_mut().insert(key.into(), rect);
        }
        state.list.rect.set([0.0, 0.0, 200.0, 88.0]);
        (state, keys("a b c"))
    }

    #[test]
    fn a_press_that_barely_moves_is_not_a_drag() {
        let (mut state, keys) = rows();
        assert!(state.begin(&keys, 0, [10.0, 10.0]));
        assert_eq!(state.follow([10.0, 13.9], 1), (None, false));
        assert_eq!(state.dragging(), None);
        assert_eq!(state.release(&keys, 1), None);
    }

    #[test]
    fn a_drop_moves_and_holds_the_order_until_the_write_answers() {
        let (mut state, keys) = rows();
        state.begin(&keys, 0, [10.0, 10.0]);
        assert_eq!(state.follow([10.0, 60.0], 1), (None, true));
        assert_eq!(state.dragging(), Some(0));
        let (from, to) = state.release(&keys, 1).expect("a move");
        assert_eq!((from, to), (0, 2));
        assert!(state.place(&keys, from, to));
        let names = ["a", "b", "c"];
        let shown = |state: &Reorder| {
            state
                .shown(&names, |k| k.to_string())
                .into_iter()
                .copied()
                .collect::<String>()
        };
        assert_eq!(shown(&state), "bca");
        assert!(!state.begin(&keys, 1, [10.0, 10.0]), "not while one is being written");
        assert!(!state.place(&keys, 0, 1));
        state.done();
        assert_eq!(shown(&state), "abc");
    }

    #[test]
    fn a_list_that_changed_under_the_drag_moves_nothing() {
        let (mut state, before) = rows();
        state.begin(&before, 0, [10.0, 10.0]);
        state.follow([10.0, 60.0], 1);
        assert_eq!(state.release(&keys("a c"), 1), None);
    }

    #[test]
    fn a_move_off_the_ends_is_refused() {
        let (mut state, keys) = rows();
        assert!(!state.place(&keys, 2, 3));
        assert!(!state.place(&keys, 1, 1));
        assert!(state.place(&keys, 1, 0));
    }

    #[test]
    fn an_overflowing_list_scrolls_once_a_frame_near_its_edge() {
        let (mut state, keys) = rows();
        state.list.rect.set([0.0, 0.0, 200.0, 50.0]);
        state.list.scroll.set((0.0, 12.0));
        state.begin(&keys, 0, [10.0, 20.0]);
        assert_eq!(state.follow([10.0, 40.0], 1).0, Some(8.0));
        assert_eq!(state.follow([10.0, 40.0], 1).0, None, "the same frame");
        assert_eq!(state.follow([10.0, 40.0], 2).0, Some(12.0));
        assert_eq!(state.follow([10.0, 40.0], 3).0, None, "at the end");
        assert_eq!(state.offset(0), 32.0, "travel counts the scroll");
    }

    #[test]
    fn past_the_far_edge_is_across_the_list() {
        let list = [10.0, 10.0, 200.0, 40.0];
        assert!(Axis::X.left([50.0, 62.1], list));
        assert!(!Axis::X.left([400.0, 62.0], list));
        assert!(Axis::Y.left([222.1, 20.0], list));
        assert!(!Axis::Y.left([222.0, 400.0], list));
    }

    struct App {
        order: Vec<&'static str>,
        drag: Reorder,
        pressed: Vec<String>,
        clicks: bool,
    }

    fn view(s: &App, _: &mut rune::Cx<App>) -> El {
        let drags = Drags::new(
            "tabs",
            s.order.iter().map(|k| k.to_string()),
            |s: &mut App| &mut s.drag,
            |s, _, to| {
                let at = s.order.iter().position(|k| *k == to.key).expect("the item");
                let item = s.order.remove(at);
                s.order.insert(to.to, item);
                false
            },
        );
        let drags = match s.clicks {
            true => drags.clicks(|s: &mut App, _, key| s.pressed.push(key.to_owned())),
            false => drags,
        };
        let tabs = s.order.iter().copied().enumerate().map(|(i, name)| {
            let e = rune::el().key(name).size(100.0, 24.0);
            let e = match s.clicks {
                true => e.focusable(true).press_on_return(),
                false => e.on_press(move |s: &mut App, _: &mut Tx| s.pressed.push(name.to_string())),
            };
            s.drag.item(i, name, drags.grip(i, e))
        });
        s.drag.list(rune::row().key("tabs").w(312.0).gap(4.0)).children(tabs)
    }

    fn pull(clicks: bool, to: [f32; 2]) -> rune::Runtime<App> {
        let state = App {
            order: vec!["a", "b", "c"],
            drag: Reorder::new(Axis::X),
            pressed: Vec::new(),
            clicks,
        };
        let mut rt = rune::Runtime::new(state, view, (400.0, 200.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(50.0, 12.0);
        rt.pointer_down(50.0, 12.0);
        for step in 1..=5 {
            let t = step as f32 / 5.0;
            rt.pointer_move(50.0 + (to[0] - 50.0) * t, 12.0 + (to[1] - 12.0) * t);
            rt.frame(1.0 / 60.0);
        }
        rt.pointer_up(to[0], to[1]);
        rt.frame(1.0 / 60.0);
        rt
    }

    #[test]
    fn a_dragged_tab_is_picked_too_and_a_dragged_bot_is_not() {
        let rt = pull(false, [170.0, 12.0]);
        assert_eq!(rt.state.order, ["b", "a", "c"]);
        assert_eq!(rt.state.pressed, ["a"]);

        let mut rt = pull(true, [170.0, 12.0]);
        assert_eq!(rt.state.order, ["b", "a", "c"]);
        assert!(rt.state.pressed.is_empty());
        rt.pointer_down(150.0, 12.0);
        rt.pointer_up(150.0, 12.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pressed, ["a"], "the next click is one");
    }

    #[test]
    fn a_press_that_slips_across_the_list_is_still_a_click() {
        for clicks in [false, true] {
            let rt = pull(clicks, [51.0, 21.0]);
            assert_eq!(rt.state.order, ["a", "b", "c"]);
            assert_eq!(rt.state.pressed, ["a"]);
        }
    }

    #[test]
    fn a_drag_brought_back_to_its_start_still_swallows_the_click() {
        let mut rt = pull(true, [90.0, 12.0]);
        assert!(rt.state.pressed.is_empty());
        rt.pointer_down(50.0, 12.0);
        rt.pointer_move(80.0, 12.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(50.0, 12.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(50.0, 12.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.pressed.is_empty());
    }

    #[test]
    fn a_drop_beside_the_list_leaves_the_next_key_press_alone() {
        let mut rt = pull(true, [170.0, 120.0]);
        assert!(rt.state.pressed.is_empty());
        for key in [rune::Key::Tab, rune::Key::Enter] {
            let mods = rune::Mods::default();
            rt.key(rune::KeyEvent { key, mods });
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.pressed.len(), 1);
    }
}
