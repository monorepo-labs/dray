//! Where a dragged row is and which rows make room for it: `useDragReorder`'s
//! arithmetic for a vertical list that does not scroll.
//!
//! The hook itself is the `kit-lists` job's, with the edge scrolling, the
//! drag out of the list and the swallowed click its tab strips and bots need.
//! Once `ui_kit::reorder` is in, [`RowReorder`](crate::RowReorder) should stand on that.

/// Pointer travel before a press becomes a drag, so a click on a row draws no
/// drag state for the frame between press and release.
const DEAD_ZONE: f32 = 4.0;

/// One press on a row, from down to up. Everything is judged against where the
/// rows sat when it began.
#[derive(Clone, Debug, PartialEq)]
pub struct Slide {
    pub from: usize,
    pub to: usize,
    /// How far the row in hand is drawn from its place.
    pub d: f32,
    /// How far a row moves to make room.
    step: f32,
    /// Past the dead zone, for good.
    pub moved: bool,
    /// Each row's top and bottom.
    rows: Vec<[f32; 2]>,
}

impl Slide {
    /// `rows` are the tops and bottoms in drawn order. `None` where `from` is not one of them.
    pub fn new(rows: Vec<[f32; 2]>, from: usize) -> Option<Slide> {
        let [top, foot] = *rows.get(from)?;
        let gap = if rows.len() > 1 { rows[1][0] - rows[0][1] } else { 0.0 };
        Some(Slide {
            from,
            to: from,
            d: 0.0,
            step: foot - top + gap,
            moved: false,
            rows,
        })
    }

    /// The pointer is `travel` points from where it went down.
    pub fn follow(&mut self, travel: f32) {
        if !self.moved && travel.abs() < DEAD_ZONE {
            return;
        }
        self.moved = true;
        let rows = &self.rows;
        let [top, foot] = rows[self.from];
        // Held inside the list, so the row cannot be dragged off into nothing.
        let (min, max) = (rows[0][0] - top, rows[rows.len() - 1][1] - foot);
        self.d = travel.max(min).min(max);
        // The leading edge crossing a neighbour's middle is past the neighbour.
        // Judged on the edge rather than the row's own middle, which the clamp
        // stops exactly on the end rows' middles and so could never pass them.
        let (lead, trail) = (top + self.d, foot + self.d);
        let middle = |i: usize| (rows[i][0] + rows[i][1]) / 2.0;
        self.to = self.from;
        while self.to < rows.len() - 1 && trail > middle(self.to + 1) {
            self.to += 1;
        }
        while self.to > 0 && lead < middle(self.to - 1) {
            self.to -= 1;
        }
    }

    /// How far row `i` is drawn from its place.
    pub fn offset(&self, i: usize) -> f32 {
        if !self.moved {
            0.0
        } else if i == self.from {
            self.d
        } else if self.from < i && i <= self.to {
            -self.step
        } else if self.to <= i && i < self.from {
            self.step
        } else {
            0.0
        }
    }
}

/// `items` with the one at `from` put at `to`.
pub fn moved<T>(mut items: Vec<T>, from: usize, to: usize) -> Vec<T> {
    let item = items.remove(from);
    items.insert(to, item);
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four 48px rows, a pixel of line under all but the last.
    fn slide(from: usize) -> Slide {
        Slide::new(vec![[0.0, 49.0], [49.0, 98.0], [98.0, 147.0], [147.0, 195.0]], from).unwrap()
    }

    fn offsets(s: &Slide) -> [f32; 4] {
        [0, 1, 2, 3].map(|i| s.offset(i))
    }

    #[test]
    fn a_press_that_barely_moves_drags_nothing() {
        let mut s = slide(1);
        s.follow(3.9);
        assert!(!s.moved);
        assert_eq!(offsets(&s), [0.0; 4]);
        s.follow(-4.0);
        assert!(s.moved);
        // Past it once, it follows the pointer back through where it started.
        s.follow(1.0);
        assert_eq!(s.offset(1), 1.0);
    }

    #[test]
    fn a_neighbour_makes_room_once_the_leading_edge_is_past_its_middle() {
        let mut s = slide(0);
        s.follow(24.5);
        assert_eq!((s.to, s.offset(1)), (0, 0.0));
        s.follow(24.6);
        assert_eq!((s.to, s.offset(1)), (1, -49.0));
        s.follow(73.6);
        assert_eq!(offsets(&s), [73.6, -49.0, -49.0, 0.0]);
    }

    #[test]
    fn dragged_up_the_rows_above_move_down() {
        let mut s = slide(2);
        s.follow(-24.4);
        assert_eq!(s.to, 2);
        s.follow(-80.0);
        assert_eq!(s.to, 0);
        assert_eq!(offsets(&s), [49.0, 49.0, -80.0, 0.0]);
    }

    #[test]
    fn it_stops_at_the_ends_and_can_still_pass_the_last_row() {
        let mut s = slide(1);
        s.follow(900.0);
        assert_eq!((s.d, s.to), (97.0, 3));
        s.follow(-900.0);
        assert_eq!((s.d, s.to), (-49.0, 0));
    }

    #[test]
    fn a_list_of_one_goes_nowhere() {
        let mut s = Slide::new(vec![[10.0, 58.0]], 0).unwrap();
        s.follow(60.0);
        assert_eq!((s.d, s.to, s.offset(0)), (0.0, 0, 0.0));
        assert_eq!(Slide::new(vec![], 0), None);
    }

    #[test]
    fn a_move_lifts_one_and_puts_it_down_elsewhere() {
        assert_eq!(moved(vec![1, 2, 3, 4], 0, 2), [2, 3, 1, 4]);
        assert_eq!(moved(vec![1, 2, 3, 4], 3, 1), [1, 4, 2, 3]);
    }
}
