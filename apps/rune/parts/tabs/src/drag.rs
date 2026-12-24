//! Dragging a tab along the row (`hooks/useDragReorder.ts`): the tab follows
//! the pointer, the ones it passes step aside, and one move is written on release.

/// Pointer travel before a press becomes a drag, so a click draws no drag.
pub const DEAD_ZONE: f32 = 4.0;

/// A tab's left and right edges, as the row sat when the drag began.
pub type Span = (f32, f32);

/// A tab held by the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    /// The keys as drawn when it began: a row that changed under the drag no
    /// longer matches its indexes.
    pub keys: Vec<String>,
    pub spans: Vec<Span>,
    pub from: usize,
    pub to: usize,
    /// How far the tab has travelled.
    pub d: f32,
    /// Past the dead zone.
    pub moved: bool,
}

impl Drag {
    pub fn new(keys: Vec<String>, spans: Vec<Span>, from: usize) -> Drag {
        Drag {
            keys,
            spans,
            from,
            to: from,
            d: 0.0,
            moved: false,
        }
    }

    /// The pointer is `dx` from where it pressed.
    pub fn follow(&mut self, dx: f32) {
        if !self.moved && dx.abs() < DEAD_ZONE {
            return;
        }
        self.moved = true;
        let (left, right) = self.spans[self.from];
        let (first, last) = (self.spans[0].0, self.spans[self.spans.len() - 1].1);
        // Held inside the row, so the tab cannot be dragged off into nothing.
        self.d = dx.clamp(first - left, last - right);
        // Its leading edge past a neighbour's middle is past the neighbour. Not
        // its own middle, which the clamp stops exactly on the end tabs' middles.
        let mid = |i: usize| (self.spans[i].0 + self.spans[i].1) / 2.0;
        self.to = self.from;
        while self.to + 1 < self.spans.len() && right + self.d > mid(self.to + 1) {
            self.to += 1;
        }
        while self.to > 0 && left + self.d < mid(self.to - 1) {
            self.to -= 1;
        }
    }

    /// How far a tab moves aside to make room: the held one's width and the gap.
    fn step(&self) -> f32 {
        let (left, right) = self.spans[self.from];
        let gap = if self.spans.len() > 1 {
            self.spans[1].0 - self.spans[0].1
        } else {
            0.0
        };
        right - left + gap
    }

    /// How far tab `i` is drawn from its place.
    pub fn offset(&self, i: usize) -> f32 {
        if i == self.from {
            self.d
        } else if self.from < self.to && i > self.from && i <= self.to {
            -self.step()
        } else if self.to < self.from && i >= self.to && i < self.from {
            self.step()
        } else {
            0.0
        }
    }

    /// How far the first tab has come off the sheet's edge: its own travel, or
    /// the whole curve once it steps aside for another taking its place.
    pub fn first_out(&self, curve: f32) -> f32 {
        if !self.moved {
            0.0
        } else if self.from == 0 {
            self.d.max(0.0)
        } else if self.to == 0 {
            curve
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three tabs 100 wide, 2 apart.
    fn held(from: usize) -> Drag {
        let keys = ["a", "b", "c"].map(String::from).to_vec();
        Drag::new(keys, vec![(0.0, 100.0), (102.0, 202.0), (204.0, 304.0)], from)
    }

    #[test]
    fn a_press_under_four_points_is_no_drag() {
        let mut d = held(0);
        d.follow(3.9);
        assert!(!d.moved);
        assert_eq!(d.offset(0), 0.0);
        d.follow(4.0);
        assert!(d.moved);
    }

    #[test]
    fn the_leading_edge_past_a_middle_trades_places() {
        let mut d = held(0);
        d.follow(52.0);
        assert_eq!(d.to, 0);
        d.follow(53.0);
        assert_eq!((d.to, d.offset(1), d.offset(2)), (1, -102.0, 0.0));
        d.follow(500.0);
        assert_eq!((d.to, d.d), (2, 204.0), "held inside the row");
        let mut d = held(2);
        d.follow(-500.0);
        assert_eq!((d.to, d.offset(0), d.offset(1)), (0, 102.0, 102.0));
    }

    #[test]
    fn the_first_tab_lifts_off_the_sheet_with_its_own_travel() {
        let mut d = held(0);
        assert_eq!(d.first_out(18.0), 0.0);
        d.follow(9.0);
        assert_eq!(d.first_out(18.0), 9.0);
        let mut d = held(1);
        d.follow(-20.0);
        assert_eq!(d.first_out(18.0), 0.0);
        d.follow(-90.0);
        assert_eq!(d.first_out(18.0), 18.0);
    }
}
