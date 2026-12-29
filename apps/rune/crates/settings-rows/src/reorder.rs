use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use rune::{Anim, Cursor, Curve, Drag, Easing, El, Key, KeyEvent, Phase, Spring, Tx, icon, row};
use ui_base::icons::lucide;
use ui_base::kit::{Look, shadows};
use ui_base::{App, fade, radius};

use crate::card::{ROW, divided};
use crate::slide::{Slide, moved};

/// Tailwind's `duration-150 ease-out`, for the rows making room.
const GLIDE: Curve = Curve::tween(0.15, Easing::cubic(0.0, 0.0, 0.2, 1.0));

/// What was dropped, and where.
pub struct Moved {
    pub key: String,
    /// Places it moved, down positive.
    pub delta: i32,
    /// Its new index, for a store that takes a place over a step.
    pub to: usize,
    pub writing: Writing,
}

/// Holds the list in its dropped order. Move it into the write's reply, so the
/// rows do not snap back for the frame it takes: dropping it lets the list go,
/// whether the write landed, failed or never went.
#[must_use]
pub struct Writing(#[allow(dead_code)] Arc<()>);

/// One list's memory.
#[derive(Default)]
struct List {
    /// Where layout last put each row.
    rects: HashMap<String, [f32; 2]>,
    drag: Option<(Slide, Rc<[String]>)>,
    order: Option<(Vec<String>, Weak<()>)>,
}

impl List {
    /// The dropped order, while its write is out.
    fn held(&self) -> Option<&[String]> {
        self.order
            .as_ref()
            .filter(|(_, writing)| writing.strong_count() > 0)
            .map(|(order, _)| &order[..])
    }

    fn sliding(&self) -> Option<&Slide> {
        self.drag.as_ref().map(|(slide, _)| slide).filter(|s| s.moved)
    }
}

#[derive(Default)]
struct Lists(HashMap<&'static str, List>);

type OnMove = Rc<dyn Fn(&mut App, Moved, &mut Tx)>;

/// A settings list whose rows drag into a new order, with arrow keys on the
/// grip. Built afresh each time the list is drawn; `id` is what it remembers
/// itself by. Shared by Spaces and Composer, so the two drag and look alike.
///
/// Draw a row for each of [`shown`](Self::shown), and give them to [`list`](Self::list).
#[derive(Clone)]
pub struct RowReorder {
    id: &'static str,
    keys: Rc<[String]>,
    shown: Vec<usize>,
    /// Each row's shift, while one is in hand.
    offsets: Option<(usize, Vec<f32>)>,
    on_move: OnMove,
}

impl RowReorder {
    /// `keys` name the rows, in the order the store has them.
    pub fn new(
        app: &App,
        id: &'static str,
        keys: impl IntoIterator<Item = String>,
        on_move: impl Fn(&mut App, Moved, &mut Tx) + 'static,
    ) -> RowReorder {
        let keys: Rc<[String]> = keys.into_iter().collect();
        let list = app.part::<Lists>().and_then(|l| l.0.get(id));
        let shown = match list.and_then(List::held) {
            Some(order) => order
                .iter()
                .filter_map(|k| keys.iter().position(|key| key == k))
                .collect(),
            None => (0..keys.len()).collect(),
        };
        let offsets = list
            .and_then(List::sliding)
            .map(|s| (s.from, (0..keys.len()).map(|i| s.offset(i)).collect()));
        RowReorder {
            id,
            keys,
            shown,
            offsets,
            on_move: Rc::new(on_move),
        }
    }

    /// The rows as drawn, each by its place in the `keys` given.
    pub fn shown(&self) -> &[usize] {
        &self.shown
    }

    /// Row `i` of [`shown`](Self::shown), holding `children`.
    pub fn row(&self, look: &Look, i: usize, children: impl IntoIterator<Item = El>) -> El {
        let in_hand = self.in_hand(i);
        // A card's row: no border or fill of its own, the card draws both.
        let mut e = row()
            .w_full()
            .min_h(ROW)
            .padding(8.0)
            .gap(8.0)
            .items_center()
            .justify_between()
            .cursor(self.cursor(i))
            .children(children);
        if in_hand {
            // Lifted out of the card while held, or it draws its text over the rows it passes.
            e = shadows(e, look.shadow("--shadow-button"))
                .paint_order(10)
                .radius(radius::LG)
                .fill(look.c.popover)
                .outline(1.0, 0.0, fade(look.c.foreground, 0.1));
        }
        // Only the rows making room glide; the one in hand tracks the pointer
        // exactly. Nothing glides outside a drag, or the drop would animate
        // rows back from where they were drawn.
        let glides = self.offsets.is_some() && !in_hand;
        let e = self.place(i, e);
        let e = match glides {
            true => ui_base::kit::moves(e).offset_motion(GLIDE),
            false => e.offset_motion(Anim::INSTANT),
        };
        self.drags(i, e)
    }

    /// Any other element in row `i`'s place, a name field say. It cannot be
    /// picked up, but still moves aside for a drag, so the rows' places stay true.
    pub fn slot(&self, i: usize, e: El) -> El {
        self.place(i, e.w_full()).offset_motion(Anim::INSTANT)
    }

    /// The handle at the start of row `i`, called `label`.
    pub fn grip(&self, look: &Look, i: usize, label: impl Into<String>) -> El {
        let c = &look.c;
        let e = row()
            .key("grip")
            .role("button")
            .label(label)
            .focusable(true)
            .size(16.0, 28.0)
            .center()
            .radius(radius::SM)
            .cursor(self.cursor(i))
            .hover_group_pointer()
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .focus_ring(2.0, 0.0, c.ring)
            .child(
                icon(&lucide::GRIP_VERTICAL, 14.0)
                    .color(c.muted_foreground)
                    .group_color(c.foreground),
            );
        let list = self.clone();
        // It takes presses for itself, being focusable, so it passes the row's drag on.
        self.drags(i, e)
            .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
                let to = match key.key {
                    Key::Up => i.checked_sub(1),
                    Key::Down => Some(i + 1),
                    _ => return false,
                };
                let lists = app.part_mut::<Lists>();
                let dragging = lists.0.get(list.id).is_some_and(|l| l.sliding().is_some());
                if let Some(to) = to.filter(|_| !dragging) {
                    list.commit(app, i, to, tx);
                }
                true
            })
    }

    /// The list itself, its rows split by the page's colour.
    pub fn list(&self, look: &Look, rows: impl IntoIterator<Item = El>) -> El {
        divided(rows, look.c.background).key(self.id)
    }

    fn in_hand(&self, i: usize) -> bool {
        self.offsets.as_ref().is_some_and(|(from, _)| *from == i)
    }

    fn cursor(&self, i: usize) -> Cursor {
        if self.in_hand(i) {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        }
    }

    /// Keys `e` by its item, shifts it, and remembers where it was laid out.
    fn place(&self, i: usize, e: El) -> El {
        let offset = self
            .offsets
            .as_ref()
            .and_then(|(_, by)| by.get(i))
            .copied()
            .unwrap_or(0.0);
        let Some(key) = self.shown.get(i).map(|&at| self.keys[at].clone()) else {
            return e;
        };
        let id = self.id;
        e.key(key.clone())
            .motion(Spring::NONE)
            .offset(0.0, offset)
            .on_layout_tx(move |app: &mut App, [_, y, _, h]: [f32; 4], tx: &mut Tx| {
                let list = app.part_mut::<Lists>().0.entry(id).or_default();
                list.rects.insert(key.clone(), [y, y + h]);
                tx.live_only();
            })
    }

    /// Lets row `i` be picked up by `e` too, a child that takes presses for
    /// itself: a label that flips its row's switch. A press that goes nowhere is still `e`'s.
    pub fn drags(&self, i: usize, e: El) -> El {
        let list = self.clone();
        e.on_drag(move |app: &mut App, d: &mut Drag, tx: &mut Tx| list.drag(app, i, d, tx))
    }

    fn drag(&self, app: &mut App, i: usize, d: &Drag, tx: &mut Tx) {
        let list = app.part_mut::<Lists>().0.entry(self.id).or_default();
        match d.phase {
            Phase::Down => {
                // Not while the last drop is still being written: a move is a
                // relative step, so one measured against an unconfirmed order
                // lands wrong if that write fails.
                list.drag = match list.held() {
                    Some(_) => None,
                    None => self
                        .keys
                        .iter()
                        .map(|k| list.rects.get(k).copied())
                        .collect::<Option<Vec<_>>>()
                        .and_then(|rows| Slide::new(rows, i))
                        .map(|slide| (slide, self.keys.clone())),
                };
                tx.live_only();
            }
            Phase::Move => {
                let Some((slide, _)) = &mut list.drag else {
                    return tx.live_only();
                };
                let before = slide.clone();
                slide.follow(d.dy);
                if *slide == before {
                    tx.live_only();
                } else {
                    tx.animated();
                }
            }
            Phase::Up => {
                let Some((slide, before)) = list.drag.take() else {
                    return;
                };
                // A cancelled press (focus lost, the system taking the pointer) is
                // not a drop, and a list that changed mid-drag no longer matches.
                if slide.moved && !d.cancelled() && before == self.keys {
                    self.commit(app, slide.from, slide.to, tx);
                }
            }
        }
    }

    /// Draws the move at once and writes it. Both the drag and the keyboard
    /// come through here, so neither can start one while another is out.
    fn commit(&self, app: &mut App, from: usize, to: usize, tx: &mut Tx) {
        let list = app.part_mut::<Lists>().0.entry(self.id).or_default();
        let len = self.keys.len();
        if list.held().is_some() || to == from || to >= len || from >= len {
            return;
        }
        let writing = Arc::new(());
        list.order = Some((moved(self.keys.to_vec(), from, to), Arc::downgrade(&writing)));
        let drop = Moved {
            key: self.keys[from].clone(),
            delta: to as i32 - from as i32,
            to,
            writing: Writing(writing),
        };
        (self.on_move)(app, drop, tx);
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Mods, Runtime, col};
    use ui_base::kit::{Button, Size};

    use super::*;

    #[derive(Default)]
    struct Test {
        names: Vec<String>,
        moves: Vec<(String, i32, usize)>,
        /// Keeps each write out rather than landing it at once.
        slow: bool,
        out: Vec<Writing>,
        pressed: u32,
        labels: u32,
    }

    fn view(app: &App, _: &mut Cx<App>) -> El {
        let look = app.look();
        let test = app.part::<Test>().unwrap();
        let list = RowReorder::new(app, "list", test.names.clone(), |app, moved: Moved, _| {
            let test = app.part_mut::<Test>();
            test.moves.push((moved.key, moved.delta, moved.to));
            if test.slow {
                test.out.push(moved.writing);
            }
        });
        let rows: Vec<El> = (0..list.shown().len())
            .map(|i| {
                let button = Button::new("remove")
                    .label("Remove")
                    .size(Size::Sm)
                    .build(look)
                    .on_press(|app: &mut App, _: &mut Tx| app.part_mut::<Test>().pressed += 1);
                let label = rune::el()
                    .key("label")
                    .size(60.0, 28.0)
                    .on_press(|app: &mut App, _: &mut Tx| app.part_mut::<Test>().labels += 1);
                let label = list.drags(i, label);
                list.row(
                    look,
                    i,
                    [
                        list.grip(look, i, "Reorder"),
                        rune::el().h(32.0).grow(1.0),
                        label,
                        button,
                    ],
                )
            })
            .collect();
        col().w_full().child(list.list(look, rows))
    }

    /// "a" to "d", each 49px tall bar the last, from the window's top.
    fn start(slow: bool) -> Runtime<App> {
        let mut app = App::bare();
        let test = app.part_mut::<Test>();
        test.names = ["a", "b", "c", "d"].map(String::from).to_vec();
        test.slow = slow;
        let mut rt = Runtime::new(app, view, (400.0, 300.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut Runtime<App>) {
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
    }

    /// Goes down at (`x`, `from`) and moves to `to`, leaving the button held.
    fn pull(rt: &mut Runtime<App>, x: f32, from: f32, to: f32) {
        rt.pointer_move(x, from);
        rt.pointer_down(x, from);
        rt.frame(1.0 / 60.0);
        for step in 1..=10 {
            rt.pointer_move(x, from + (to - from) * step as f32 / 10.0);
            rt.frame(1.0 / 60.0);
        }
    }

    fn drag(rt: &mut Runtime<App>, x: f32, from: f32, to: f32) {
        pull(rt, x, from, to);
        rt.pointer_up(x, to);
        rt.frame(1.0 / 60.0);
    }

    fn moves(rt: &mut Runtime<App>) -> Vec<(String, i32, usize)> {
        std::mem::take(&mut rt.state.part_mut::<Test>().moves)
    }

    fn shown(rt: &Runtime<App>) -> Vec<usize> {
        let names = rt.state.part::<Test>().unwrap().names.clone();
        RowReorder::new(&rt.state, "list", names, |_, _, _| {}).shown
    }

    #[test]
    fn a_row_dragged_past_two_others_is_written_once_on_release() {
        let mut rt = start(false);
        pull(&mut rt, 200.0, 20.0, 110.0);
        assert!(moves(&mut rt).is_empty());
        rt.pointer_up(200.0, 110.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(moves(&mut rt), [("a".into(), 2, 2)]);
    }

    #[test]
    fn a_label_that_takes_presses_still_drags_its_row() {
        let mut rt = start(false);
        // Just ahead of the button.
        let x = 290.0;
        drag(&mut rt, x, 20.0, 60.0);
        assert_eq!(moves(&mut rt), [("a".into(), 1, 1)]);
        assert_eq!(rt.state.part::<Test>().unwrap().labels, 0);
        drag(&mut rt, x, 20.0, 20.0);
        assert!(moves(&mut rt).is_empty());
        assert_eq!(rt.state.part::<Test>().unwrap().labels, 1);
    }

    #[test]
    fn the_grip_drags_its_row_too() {
        let mut rt = start(false);
        drag(&mut rt, 16.0, 170.0, 10.0);
        assert_eq!(moves(&mut rt), [("d".into(), -3, 0)]);
    }

    #[test]
    fn a_press_on_a_rows_own_button_drags_nothing() {
        let mut rt = start(false);
        drag(&mut rt, 380.0, 24.0, 130.0);
        assert!(moves(&mut rt).is_empty());
        drag(&mut rt, 380.0, 24.0, 25.0);
        assert_eq!(rt.state.part::<Test>().unwrap().pressed, 1);
    }

    #[test]
    fn a_click_or_a_drag_back_home_writes_nothing() {
        let mut rt = start(false);
        drag(&mut rt, 200.0, 20.0, 22.0);
        drag(&mut rt, 200.0, 20.0, 30.0);
        assert!(moves(&mut rt).is_empty());
    }

    #[test]
    fn a_list_that_changed_under_the_drag_keeps_its_order() {
        let mut rt = start(false);
        pull(&mut rt, 200.0, 20.0, 110.0);
        rt.update(|app, _| app.part_mut::<Test>().names.push("e".into()));
        rt.frame(1.0 / 60.0);
        rt.pointer_up(200.0, 110.0);
        rt.frame(1.0 / 60.0);
        assert!(moves(&mut rt).is_empty());
    }

    #[test]
    fn arrows_on_a_focused_grip_step_its_row_and_stop_at_the_ends() {
        let mut rt = start(false);
        let mut press = |key: Key| {
            let mods = Mods::default();
            rt.key(KeyEvent { key, mods });
            rt.frame(1.0 / 60.0);
            moves(&mut rt)
        };
        press(Key::Tab);
        assert!(press(Key::Up).is_empty());
        assert_eq!(press(Key::Down), [("a".into(), 1, 1)]);
        assert!(press(Key::Left).is_empty());
    }

    #[test]
    fn the_dropped_order_holds_until_the_write_is_answered() {
        let mut rt = start(true);
        drag(&mut rt, 200.0, 20.0, 110.0);
        assert_eq!(moves(&mut rt).len(), 1);
        assert_eq!(shown(&rt), [1, 2, 0, 3]);
        // Nothing else moves meanwhile: its step would be off an unconfirmed order.
        drag(&mut rt, 200.0, 20.0, 110.0);
        assert!(moves(&mut rt).is_empty());
        // The write failed, so the rows go back and can be moved again.
        rt.update(|app, _| app.part_mut::<Test>().out.clear());
        settle(&mut rt);
        assert_eq!(shown(&rt), [0, 1, 2, 3]);
        drag(&mut rt, 200.0, 20.0, 60.0);
        assert_eq!(moves(&mut rt), [("a".into(), 1, 1)]);
    }

    #[test]
    fn the_row_in_hand_follows_the_pointer_while_its_neighbours_step_aside() {
        let mut rt = start(false);
        pull(&mut rt, 200.0, 20.0, 110.0);
        settle(&mut rt);
        let list = RowReorder::new(&rt.state, "list", ["a", "b", "c", "d"].map(String::from), |_, _, _| {});
        let (from, offsets) = list.offsets.unwrap();
        assert_eq!(from, 0);
        assert_eq!(offsets, [90.0, -49.0, -49.0, 0.0]);
    }
}
