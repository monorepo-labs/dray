//! Drag to reorder (`hooks/useDragReorder.ts`). The row in hand follows the
//! pointer and the ones it passes step aside; nothing re-lays out until the
//! drop, which is judged against where the rows sat when the drag began.

/// Pointer travel before a press is a drag.
pub const DEAD_ZONE: f32 = 4.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    /// The rows as they were when it began. A drop on any other list is no drop.
    pub keys: Vec<String>,
    heights: Vec<f32>,
    pub from: usize,
    pub to: usize,
    /// How far the row in hand has moved.
    pub d: f32,
    /// Past the dead zone.
    pub moved: bool,
}

impl Drag {
    pub fn new(keys: Vec<String>, heights: Vec<f32>, from: usize) -> Drag {
        Drag {
            keys,
            heights,
            from,
            to: from,
            d: 0.0,
            moved: false,
        }
    }

    /// The pointer is `travel` from where it went down. Answers whether another
    /// row must now step aside.
    pub fn travel(&mut self, travel: f32) -> bool {
        if !self.moved && travel.abs() < DEAD_ZONE {
            return false;
        }
        self.moved = true;
        let top = |i: usize| self.heights[..i].iter().sum::<f32>();
        let middle = |i: usize| top(i) + self.heights[i] / 2.0;
        let (start, height) = (top(self.from), self.heights[self.from]);
        let room = top(self.heights.len()) - start - height;
        self.d = travel.min(room).max(-start);
        // An edge crossing a neighbour's middle is past it. The row's own middle
        // stops exactly on an end row's, so it could never pass one.
        let (lead, trail) = (start + self.d, start + height + self.d);
        let was = std::mem::replace(&mut self.to, self.from);
        while self.to + 1 < self.heights.len() && trail > middle(self.to + 1) {
            self.to += 1;
        }
        while self.to > 0 && lead < middle(self.to - 1) {
            self.to -= 1;
        }
        was != self.to
    }

    /// How far row `i` draws from its place.
    pub fn offset(&self, i: usize) -> f32 {
        if !self.moved {
            return 0.0;
        }
        let step = self.heights[self.from];
        match i {
            i if i == self.from => self.d,
            i if i > self.from && i <= self.to => -step,
            i if i < self.from && i >= self.to => step,
            _ => 0.0,
        }
    }

    /// The step a drop asks for: `None` where nothing moved, or the list has
    /// changed under the drag.
    pub fn drop_on(&self, now: &[String]) -> Option<isize> {
        let delta = self.to as isize - self.from as isize;
        (self.moved && delta != 0 && now == self.keys).then_some(delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(n: usize) -> Vec<String> {
        (0..n).map(|i| i.to_string()).collect()
    }

    fn drag(from: usize) -> Drag {
        Drag::new(keys(3), vec![50.0; 3], from)
    }

    #[test]
    fn a_press_that_barely_moves_is_no_drag() {
        let mut d = drag(0);
        assert!(!d.travel(3.9));
        assert!(!d.moved);
        assert_eq!(d.drop_on(&keys(3)), None);
    }

    #[test]
    fn the_leading_edge_passing_a_middle_takes_its_place() {
        let mut d = drag(0);
        assert!(!d.travel(25.0));
        assert_eq!(d.to, 0);
        assert!(d.travel(26.0));
        assert_eq!((d.to, d.offset(0), d.offset(1), d.offset(2)), (1, 26.0, -50.0, 0.0));
        assert_eq!(d.drop_on(&keys(3)), Some(1));
    }

    #[test]
    fn it_stays_inside_the_list_and_reaches_both_ends() {
        let mut d = drag(1);
        d.travel(900.0);
        assert_eq!((d.d, d.to), (50.0, 2));
        d.travel(-900.0);
        assert_eq!((d.d, d.to), (-50.0, 0));
        assert_eq!((d.offset(0), d.offset(2)), (50.0, 0.0));
    }

    #[test]
    fn a_drop_back_home_or_on_a_changed_list_moves_nothing() {
        let mut d = drag(0);
        d.travel(60.0);
        assert_eq!(d.drop_on(&keys(4)), None);
        d.travel(0.0);
        assert_eq!(d.drop_on(&keys(3)), None);
    }
}
