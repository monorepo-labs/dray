//! App.css's two scroll bars. Put on a viewport with `ScrollBar::scroll_bar_styled`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub use rune_kit_core::{ScrollBar, ScrollBarStyle};

use crate::{Theme, fade, mix};
use rune::{Color, El};

/// How thick the bar is. It lies over the box's own edge, so the content leaves
/// this much room there.
pub const SCROLL_BAR: f32 = 8.0;

impl Theme {
    /// The bar every scrolling box has: there whenever its content overflows.
    pub fn scroll_bar(&self) -> ScrollBarStyle {
        ScrollBarStyle::native(self.c.border, fade(self.c.muted_foreground, 0.4))
            .webkit_parts(SCROLL_BAR, 0.0, 0.0)
            .always_visible()
            .inside()
    }

    /// `viewport`, which fills the room it is given, with [`Self::scroll_bar`]
    /// beside it. The bar takes its width from the content while there is more
    /// to scroll to, as CSS lays it out. `key` names the viewport, and must name
    /// no other in the window. Goes on last: what comes back is the box round it.
    /// It takes the viewport's `on_scroll_offset_state`, so a handler already there is lost.
    #[track_caller]
    pub fn scroll_box(&self, key: impl Into<String>, viewport: El) -> El {
        let key = key.into();
        let taken = ROOMS.with_borrow(|held| held.get(&key).is_some_and(|r| r.taken));
        let room = if taken { SCROLL_BAR } else { 0.0 };
        let named = key.clone();
        let viewport = viewport.key(key).on_scroll_offset_handler(move |_, at, tx| {
            if overflows(&named, at.max[1] > 0.5, at.viewport) {
                tx.instant();
            } else {
                tx.live_only();
            }
        });
        self.scroll_bar().gutter().fill_viewport(viewport).pr(room)
    }

    /// `scrollbar-overlay` and a table's: shown only while the pointer is over the box.
    pub fn scroll_bar_overlay(&self) -> ScrollBarStyle {
        let thumb = mix(self.c.muted_foreground, 0.35, Color::TRANSPARENT);
        ScrollBarStyle::native(thumb, thumb).inside()
    }
}

thread_local! {
    /// The boxes that have had more than fits.
    static ROOMS: RefCell<HashMap<String, Room>> = RefCell::default();
}

/// A bar wanted again this soon went only because the room it took had made the
/// content shorter, as a picture's is in a narrower box. A reader's own change is slower.
const LOOP: Duration = Duration::from_millis(150);

#[derive(Default)]
struct Room {
    taken: bool,
    /// The whole box, as the bar was last let go.
    size: [f32; 2],
    let_go: Option<Instant>,
    /// Kept until the box is another size, or the two would take turns for good.
    kept: bool,
}

/// Notes whether `key` has more than fits, and answers whether its room changes.
fn overflows(key: &str, more: bool, [width, height]: [f32; 2]) -> bool {
    ROOMS.with_borrow_mut(|held| {
        if !more && !held.contains_key(key) {
            return false;
        }
        let room = held.entry(key.into()).or_default();
        let size = [width + if room.taken { SCROLL_BAR } else { 0.0 }, height];
        let same = (0..2).all(|i| (size[i] - room.size[i]).abs() < 0.5);
        room.kept &= same;
        if more == room.taken || (room.taken && room.kept) {
            return false;
        }
        room.taken = more;
        if more {
            room.kept = same && room.let_go.is_some_and(|at| at.elapsed() < LOOP);
        } else {
            room.let_go = Some(Instant::now());
        }
        room.size = size;
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime, ScrollSpec, col, el};

    #[test]
    fn the_bar_has_room_of_its_own_only_while_there_is_more_to_see() {
        fn view(tall: &f32, _: &mut Cx<f32>) -> El {
            let look = Theme::new(crate::Palette::Default, true, false);
            let content = el().key("content").w_full().h(*tall);
            let list = col().w_full().h_full().scroll(ScrollSpec::default()).child(content);
            col().size(200.0, 100.0).child(look.scroll_box("list", list))
        }
        let width = |tall: f32| {
            let mut window = Runtime::new(tall, view, (200.0, 100.0), Env::new(true, 1.0));
            for _ in 0..3 {
                window.frame(1.0 / 60.0);
            }
            let content = window.elements().into_iter().find(|e| e.path.ends_with("content"));
            content.expect("drawn").rect[2]
        };
        assert_eq!(width(300.0), 200.0 - SCROLL_BAR);
        assert_eq!(width(50.0), 200.0);
    }

    #[test]
    fn a_picture_the_bar_makes_short_enough_keeps_its_bar() {
        fn view(size: &[f32; 2], _: &mut Cx<[f32; 2]>) -> El {
            let look = Theme::new(crate::Palette::Default, true, false);
            // As wide as its box: 200 high without the bar, 192 with it.
            let picture = el().key("picture").w_full().aspect_ratio(1.0);
            let list = col().w_full().h_full().scroll(ScrollSpec::default()).child(picture);
            // The window's own box is as big as the window.
            col().child(col().size(size[0], size[1]).child(look.scroll_box("viewer", list)))
        }
        let mut window = Runtime::new([200.0, 196.0], view, (400.0, 400.0), Env::new(true, 1.0));
        let width = |window: &Runtime<[f32; 2]>| {
            let picture = window.elements().into_iter().find(|e| e.path.ends_with("picture"));
            picture.expect("drawn").rect[2]
        };
        for _ in 0..8 {
            window.frame(1.0 / 60.0);
        }
        for _ in 0..8 {
            window.frame(1.0 / 60.0);
            assert_eq!(width(&window), 200.0 - SCROLL_BAR);
        }
        window.update(|size, _| *size = [200.0, 300.0]);
        for _ in 0..8 {
            window.frame(1.0 / 60.0);
        }
        assert_eq!(width(&window), 200.0);
    }
}
