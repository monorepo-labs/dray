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
        let mut viewport = viewport;
        let laid = fill(&key, &mut viewport);
        let held = || ROOMS.with_borrow(|held| held.get(&key).is_some_and(|r| r.taken));
        let taken = match laid {
            Some((Fill::Over, size)) => {
                overflows(&key, true, size);
                true
            }
            Some((Fill::Short, _)) => false,
            Some((Fill::Near, _)) | None => held(),
        };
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

/// Whether the element `content` is taller than the scrolling one `viewport` it is in, with
/// `below` left under it. Read as it is laid out, so the bar's room is there in the first
/// frame. `None` before that, while hidden, and outside a draw.
pub fn too_tall(viewport: &str, content: &str, below: f32) -> Option<bool> {
    let floor = rune::memo::layout_with(viewport, |r| (r[3] > 0.0).then_some(r[1] + r[3]))??;
    rune::memo::layout_in_with(viewport, content, move |r| r[1] + r[3] + below > floor + 0.5)
}

/// How far down its box what scrolls comes.
#[derive(Clone, Copy, PartialEq)]
enum Fill {
    Short,
    /// So near the edge that the padding under it, which is not known here, decides.
    Near,
    Over,
}

/// The most padding a box has under what is in it.
const PADDING: f32 = 48.0;

/// How far the last thing in `viewport`, whose key is `key`, comes down it, and the box's size.
fn fill(key: &str, viewport: &mut El) -> Option<(Fill, [f32; 2])> {
    let last = viewport.children.pop()?;
    let name = last.key.as_deref().map_or_else(|| format!("{key}/end"), str::to_owned);
    viewport.children.push(last.key(name.clone()));
    let [floor, w, h] = rune::memo::layout_with(key, |r| [r[1] + r[3], r[2], r[3]]).filter(|r| r[2] > 0.0)?;
    // In this very box: another's may go by the same name.
    let fill = rune::memo::layout_in_with(key, &name, move |r| match r[1] + r[3] - floor {
        past if past > 0.5 => Fill::Over,
        past if past > -PADDING => Fill::Near,
        _ => Fill::Short,
    })?;
    Some((fill, [w, h]))
}

/// Whether more is in `viewport` than fits, as it is laid out now. `held` is what its scroll
/// last said, which counts where the layout can't tell. `key` is the viewport's.
pub fn overfull(key: &str, viewport: &mut El, held: bool) -> bool {
    match fill(key, viewport) {
        Some((Fill::Over, _)) => true,
        Some((Fill::Short, _)) => false,
        Some((Fill::Near, _)) | None => held,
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
    fn the_first_frame_has_the_bars_room() {
        fn view(page: &u32, _: &mut Cx<u32>) -> El {
            let look = Theme::new(crate::Palette::Default, true, false);
            let tall = if page.is_multiple_of(2) { 20.0 } else { 300.0 };
            let content = el().key(format!("page-{page}")).w_full().h(tall);
            let list = col().w_full().h_full().scroll(ScrollSpec::default()).child(content);
            col().size(200.0, 100.0).child(look.scroll_box("pages", list))
        }
        let mut window = Runtime::new(0, view, (200.0, 100.0), Env::new(true, 1.0));
        window.frame(1.0 / 60.0);
        for page in 1..6_u32 {
            window.update(|at, tx| {
                *at = page;
                tx.instant();
            });
            window.frame(1.0 / 60.0);
            let end = format!("page-{page}");
            let content = window.elements().into_iter().find(|e| e.path.ends_with(&end));
            let room = if page.is_multiple_of(2) { 0.0 } else { SCROLL_BAR };
            assert_eq!(content.expect("drawn").rect[2], 200.0 - room, "{page}");
        }
    }

    #[test]
    fn another_box_with_the_same_name_in_it_counts_for_nothing() {
        fn view(_: &(), _: &mut Cx<()>) -> El {
            let look = Theme::new(crate::Palette::Default, true, false);
            let rows = |tall: f32| el().key("rows").w_full().h(tall);
            let list = |tall| col().w_full().h_full().scroll(ScrollSpec::default()).child(rows(tall));
            let hidden = col().key("chat").size(200.0, 100.0).hidden(true).child(list(10.0));
            let tree = col().size(200.0, 100.0).child(look.scroll_box("tree", list(300.0)));
            col().child(hidden).child(tree)
        }
        let mut window = Runtime::new((), view, (200.0, 200.0), Env::new(true, 1.0));
        for _ in 0..3 {
            window.frame(1.0 / 60.0);
        }
        let rows = window.elements().into_iter().rfind(|e| e.path.ends_with("tree/rows"));
        assert_eq!(rows.expect("drawn").rect[2], 200.0 - SCROLL_BAR);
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
        window.update(|size, tx| {
            *size = [200.0, 300.0];
            tx.instant();
        });
        for _ in 0..8 {
            window.frame(1.0 / 60.0);
        }
        assert_eq!(width(&window), 200.0);
    }
}
