//! What stands on the page the scene lies behind (`surroundings.ts`): the
//! composer, with the list it has open below it, and the snowflake.

use crate::fit::Rect;
use crate::rime::{CORNER, Keep, NOTHING};

/// A box on the window, as x, y, width and height from its top left.
pub type Bounds = [f32; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surroundings {
    /// The page on the window, or none until it has been seen.
    pub page: Option<Bounds>,
    pub scale: f32,
    pub form: Option<Bounds>,
    pub list: Option<Bounds>,
    pub button: Option<Bounds>,
    pub night: bool,
    pub on: bool,
}

impl Surroundings {
    /// The page's size, or none where it is hidden or too small to draw on.
    pub fn size(&self) -> Option<(f64, f64)> {
        let [_, _, w, h] = self.page?;
        (w >= 60.0 && h >= 60.0).then_some((f64::from(w), f64::from(h)))
    }

    fn within(&self, of: Bounds) -> Rect {
        let [x, y, ..] = self.page.unwrap_or_default();
        let [bx, by, w, h] = of.map(f64::from);
        Rect {
            x: bx - f64::from(x),
            y: by - f64::from(y),
            w,
            h,
        }
    }

    /// What the composer covers, from the page's top left.
    pub fn words(&self) -> Option<Rect> {
        let mut words = self.within(self.form?);
        if let Some(list) = self.list {
            let list = self.within(list);
            words.h = words.h.max(list.y + list.h - words.y);
        }
        Some(words)
    }

    /// The same, from its bottom left.
    pub fn words_up(&self) -> Option<Rect> {
        let (_, h) = self.size()?;
        self.words().map(|r| Rect { y: h - r.y - r.h, ..r })
    }

    /// What the frost keeps clear of, from its corner's top left.
    pub fn keep(&self) -> [Keep; 2] {
        let h = self.size().map_or(0.0, |s| s.1);
        let keep = |r: Rect, near: f64| Keep {
            at: [r.x, r.y - h + CORNER[1], r.w, r.h],
            near,
        };
        let words = self.words().map(|r| keep(r, 105.0));
        let button = self.button.map(|b| keep(self.within(b), 34.0));
        let mut all = words.into_iter().chain(button);
        [all.next().unwrap_or(NOTHING), all.next().unwrap_or(NOTHING)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Surroundings = Surroundings {
        page: Some([200.0, 50.0, 1000.0, 700.0]),
        scale: 2.0,
        form: Some([400.0, 250.0, 600.0, 150.0]),
        list: None,
        button: Some([210.0, 710.0, 28.0, 28.0]),
        night: true,
        on: true,
    };

    #[test]
    fn a_list_open_below_the_composer_counts_as_part_of_it() {
        assert_eq!(
            PAGE.words(),
            Some(Rect {
                x: 200.0,
                y: 200.0,
                w: 600.0,
                h: 150.0
            })
        );
        let open = Surroundings {
            list: Some([400.0, 400.0, 600.0, 220.0]),
            ..PAGE
        };
        assert_eq!(
            open.words(),
            Some(Rect {
                x: 200.0,
                y: 200.0,
                w: 600.0,
                h: 370.0
            })
        );
        assert_eq!(open.words_up().unwrap().y, 130.0);
    }

    #[test]
    fn the_frost_keeps_clear_of_what_there_is() {
        let [words, button] = PAGE.keep();
        assert_eq!((words.at, words.near), ([200.0, -240.0, 600.0, 150.0], 105.0));
        assert_eq!((button.at, button.near), ([10.0, 220.0, 28.0, 28.0], 34.0));
        let alone = Surroundings { form: None, ..PAGE };
        assert_eq!(alone.keep(), [button, NOTHING]);
    }
}
