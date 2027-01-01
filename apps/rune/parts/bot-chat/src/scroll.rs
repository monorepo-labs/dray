//! Where the chat is scrolled to (`Chat.tsx`): it follows its end, keeps the
//! place of a reader who left it, and reads further back as they near the top.
//!
//! The task transcript's own, over several sessions and with jumps added.

use std::collections::{HashMap, HashSet};

use rune::{El, ScrollPos, ScrollSource, Transition, Tx, row};
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::lucide;
use ui_base::kit::{Button, SHADOW_SM, Size, Tip, Variant};
use ui_base::store::is_provisional;
use ui_base::theme::{SCROLL_BAR, too_tall};
use ui_base::{App, Shortcut, follows, hint, is_opening, shell::COLUMN};

use crate::State;
use crate::chat::{Cursor, cursor, drop_read, read_further};

/// How close to the end counts as being at it, for the pin and the button alike.
const AT_END: f32 = 40.0;

/// Where a chat was left: the row at the top of the view, and how far its top
/// sat below the edge.
type Spot = (String, f32);

#[derive(Default)]
pub struct Scroll {
    /// One per chat left scrolled up. One followed at its end has none.
    spots: HashMap<String, Spot>,
    /// The chat on screen is away from its end.
    up: bool,
    /// The chat is shorter than its pane. Rare, so the bar keeps its room till told.
    fits: bool,
    /// How far it could scroll, in what height, as last heard.
    range: [f32; 2],
    /// The pane as last heard.
    pane: [f32; 2],
    /// The pane's width, 0 before its first layout.
    pub width: f32,
    /// The view is within a screen of the top.
    near: bool,
    /// Where the log was last read back from while it stayed there.
    asked: Option<Cursor>,
    /// The chats read back while the reader was up in them.
    read: HashSet<String>,
    /// The row drawn for the newest prompt sent from here.
    sent: Option<String>,
    /// A glide of ours runs till then, and its frames are not the reader's.
    gliding: f64,
}

impl Scroll {
    /// Whether the chat is away from its end.
    #[cfg(test)]
    pub fn is_up(&self) -> bool {
        self.up
    }

    /// Where the reader left the chat, scrolled up.
    pub fn spot(&self, id: &str) -> Option<&Spot> {
        self.spots.get(id)
    }

    /// What the bar takes from the pane.
    pub fn gutter(&self, id: &str) -> f32 {
        let scroller = key(id);
        let over = too_tall(&scroller, &format!("{scroller}/rows"), PAD);
        if over.unwrap_or(!self.fits) { SCROLL_BAR } else { 0.0 }
    }

    /// The reading column's width in a pane `laid` wide, or as wide as it last was.
    pub fn column(&self, id: &str, laid: Option<f32>) -> f32 {
        match laid.unwrap_or(self.width) {
            w if w > 0.0 => (w - self.gutter(id)).min(COLUMN) - 48.0,
            _ => COLUMN - 48.0,
        }
    }
}

/// What a chat leaves over its first row and under its last.
pub const PAD: f32 = 24.0;

/// The scroller's key.
pub fn key(id: &str) -> String {
    ui_base::chat_scroller(id)
}

/// A chat coming on screen opens at its end, or where the reader left it.
pub fn shown(app: &mut App, id: &str, tx: &mut Tx) {
    follows(app, id);
    let visit = app.nav.visit;
    let state = app.part_mut::<State>();
    if state.visit != visit {
        state.visit = visit;
        state.opened.clear();
        state.lessons.clear();
        ui_talk::fold_all(app);
    }
    let scroll = &mut app.part_mut::<State>().scroll;
    let spot = scroll.spots.get(id);
    scroll.up = spot.is_some();
    scroll.range = [0.0; 2];
    (scroll.near, scroll.asked, scroll.gliding) = (false, None, 0.0);
    if let Some((row, at)) = spot {
        tx.scroll_key_to(row.clone(), *at);
    }
}

/// The longest a glide is taken to last.
const GLIDE: f64 = 1.5;

/// Lets go of the end for a jump up the chat, which would otherwise be pulled
/// back to it as the rows it mounts take their height.
pub fn leave_end(app: &mut App, id: &str, tx: &mut Tx) {
    app.part_mut::<State>().scroll.gliding = tx.clock() + GLIDE;
    tx.release_stick_bottom(key(id));
}

/// Goes on reading back while the top is near: a page can land that draws
/// nothing, and then nothing moves to ask for the next.
pub fn fill(app: &mut App, id: &str) {
    if !app.part::<State>().is_some_and(|s| s.scroll.near) {
        return;
    }
    let Some(at) = cursor(app, id) else { return };
    let scroll = &mut app.part_mut::<State>().scroll;
    if scroll.asked.as_ref() != Some(&at) {
        scroll.asked = Some(at);
        if scroll.up {
            scroll.read.insert(id.into());
        }
        read_further(app, id, None);
    }
}

/// What a move of the view asks for.
#[derive(Debug, PartialEq)]
enum Moved {
    /// Back to the end: something landed under a reader who was at it.
    Pin,
    /// The button or the bar's room came or went.
    Redraw,
    Nothing,
}

impl Scroll {
    /// The view stands `at` of `max`, in a pane this high.
    fn heard(&mut self, at: f32, max: f32, height: f32, by_hand: bool) -> Moved {
        let resized = self.range != [max, height];
        self.range = [max, height];
        // Rune follows from the very end alone, so a reader a little short of it
        // would be left behind by whatever lands next.
        if resized && !self.up && !by_hand && max - at > 0.5 {
            return Moved::Pin;
        }
        let was = (self.up, self.fits);
        self.up = max - at >= AT_END;
        self.fits = max <= 0.5;
        if was == (self.up, self.fits) {
            Moved::Nothing
        } else {
            Moved::Redraw
        }
    }
}

/// The view moved, or what it moves in changed size.
pub fn moved(app: &mut App, id: &str, pos: ScrollPos, tx: &mut Tx) {
    let ([_, at], [_, max], [_, height]) = (pos.offset, pos.max, pos.viewport);
    let by_hand = matches!(
        pos.source,
        ScrollSource::Direct | ScrollSource::Momentum | ScrollSource::EdgeReturn
    );
    let now = tx.clock();
    let opening = is_opening(app, id);
    let scroll = &mut app.part_mut::<State>().scroll;
    // A pane of another size moves the end too, and that is no row opening.
    let opening = std::mem::replace(&mut scroll.pane, pos.viewport) == pos.viewport && opening;
    scroll.near = at < height;
    if by_hand {
        scroll.gliding = 0.0;
    }
    match scroll.heard(at, max, height, by_hand || opening || now < scroll.gliding) {
        Moved::Pin => return tx.scroll_to_bottom_instant(key(id)),
        Moved::Redraw => {}
        Moved::Nothing => tx.live_only(),
    }
    if scroll.up {
        let id = id.to_string();
        tx.read_anchor(format!("{}/rows", key(&id)), move |app: &mut App, spot, tx| {
            if let Some(spot) = spot {
                app.part_mut::<State>().scroll.spots.insert(id, spot);
            }
            tx.live_only();
        });
    } else {
        scroll.spots.remove(id);
    }
    if at < height {
        if app.part::<State>().is_some_and(|s| s.scroll.up) {
            reads(app, id);
        }
        read_further(app, id, None);
    } else {
        let state = app.part_mut::<State>();
        let settled = !state.scroll.up && now >= state.scroll.gliding && !state.seek.hunting();
        if settled && state.scroll.read.remove(id) {
            drop_read(app, id);
        }
    }
}

/// Notes that `id` holds more of its log than it opened on.
pub fn reads(app: &mut App, id: &str) {
    app.part_mut::<State>().scroll.read.insert(id.into());
}

/// A prompt sent from here brings the view to it, wherever the reader had left
/// it. The real one replacing its row, or a refusal taking it back, does not.
pub fn follow_sent(app: &mut App, id: &str, tx: &mut Tx) {
    let events = app.store.chats.get(id).map(|c| c.events.iter());
    let sent = events.and_then(|mut e| e.rfind(|e| is_provisional(e)).map(|e| e.id.clone()));
    let scroll = &mut app.part_mut::<State>().scroll;
    if sent.is_some() && scroll.sent != sent {
        scroll.sent = sent;
        (scroll.up, scroll.gliding) = (false, 0.0);
        scroll.spots.remove(id);
        follows(app, id);
        tx.scroll_to_bottom_instant(key(id));
    }
}

/// Back to the end, and following it again. At once while a turn runs: what
/// lands meanwhile would cut a glide short of it.
pub fn to_end(app: &mut App, id: &str, tx: &mut Tx) {
    follows(app, id);
    app.part_mut::<State>().scroll.gliding = 0.0;
    if app.store.status_of(id) == SessionStatus::InProgress {
        app.part_mut::<State>().scroll.up = false;
        tx.scroll_to_bottom_instant(key(id));
    } else {
        tx.scroll_to_bottom(key(id));
    }
}

/// The button back to the end, over the foot of the pane. `None` at the end.
pub fn button(app: &App, id: &str) -> Option<El> {
    if !app.part::<State>()?.scroll.up {
        return None;
    }
    let look = app.look();
    let (of, name) = (id.to_string(), format!("to-end/{id}"));
    let button = Button::new(name.as_str())
        .name("Scroll to bottom")
        .icon(&lucide::ARROW_DOWN)
        .variant(Variant::Secondary)
        .size(Size::IconSm)
        .shadow(&SHADOW_SM)
        .build(look)
        .radius(14.0)
        .border(1.0, look.c.border)
        .wheel_scrolls(key(id))
        .on_press(move |app: &mut App, tx: &mut Tx| to_end(app, &of, tx));
    let tip = Tip::new("Scroll to bottom").keys(hint(app, &[Shortcut::ChatBottom]));
    Some(
        row()
            .key("to-end-row")
            .transition(Transition::none())
            .pin(Some(0.0), None, Some(0.0), Some(16.0))
            .justify_center()
            .child(app.tip(&name, button, tip)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_near_the_end_is_kept_at_it() {
        let mut s = Scroll::default();
        assert_eq!(s.heard(1000.0, 1000.0, 700.0, false), Moved::Nothing);
        assert_eq!(s.heard(980.0, 1000.0, 700.0, true), Moved::Nothing, "their own nudge");
        assert_eq!(s.heard(980.0, 1200.0, 700.0, false), Moved::Pin);
        assert_eq!(s.heard(1200.0, 1200.0, 700.0, false), Moved::Nothing);
        assert_eq!(s.heard(1200.0, 1300.0, 600.0, false), Moved::Pin, "a shorter pane too");
    }

    #[test]
    fn a_reader_further_up_is_left_alone() {
        let mut s = Scroll::default();
        s.heard(1000.0, 1000.0, 700.0, false);
        assert_eq!(s.heard(961.0, 1000.0, 700.0, true), Moved::Nothing);
        assert_eq!(s.heard(960.0, 1000.0, 700.0, true), Moved::Redraw, "the button shows");
        assert_eq!(s.heard(960.0, 5000.0, 700.0, false), Moved::Nothing);
        assert_eq!(s.heard(4970.0, 5000.0, 700.0, true), Moved::Redraw, "and goes");
        assert_eq!(s.heard(4970.0, 5100.0, 700.0, false), Moved::Pin);
    }

    #[test]
    fn a_chat_shorter_than_its_pane_gives_the_bar_no_room() {
        let mut s = Scroll::default();
        assert_eq!(s.gutter("a"), SCROLL_BAR);
        assert_eq!(s.heard(0.0, 0.0, 700.0, false), Moved::Redraw);
        assert_eq!(s.gutter("a"), 0.0);
        s.width = 600.0;
        assert_eq!(s.column("a", None), 552.0);
        s.heard(20.0, 20.0, 700.0, false);
        assert_eq!(s.column("a", None), 544.0);
    }
}
