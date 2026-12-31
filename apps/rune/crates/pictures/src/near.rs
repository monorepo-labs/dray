//! Where each picture sits in its chat's scroller: on screen, near it, far, or
//! hidden with its pane (`lib/pictureRoot.ts`).
//!
//! React also moves the scroll when a picture above the view changes height.
//! Rune holds the first row in view where it is by itself, and with
//! `El::scroll_anchor` what is inside a tall row too, so nothing here does.

use std::rc::Rc;

use dray_core::events::AgentEvent;
use rune::{El, Live, Tx};
use ui_base::App;

use crate::cache::View;
use crate::load::{self, Pictures};

/// How far "near" reaches, in the scroller's own heights above and below the
/// view: a fast fling covers about a screen in the 50–100ms a Retina screenshot
/// takes to load and decode.
pub const NEAR_SCREENS: f32 = 2.0;

/// The scroller a picture is drawn in, by its element's key. A picture with no
/// root counts as on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root(pub(crate) String);

impl Root {
    pub fn new(key: impl Into<String>) -> Root {
        Root(key.into())
    }

    /// The scroller `session`'s chat is read in, for a row that isn't the chat's own.
    pub fn chat(session: &str) -> Root {
        Root(ui_base::chat_scroller(session))
    }

    /// The window itself, for what is drawn in more than one scroller.
    pub fn window() -> Root {
        Root("window".into())
    }

    /// What a row for `event` of `session` is read in. `None` for a subagent's:
    /// its tab shows with the chat hidden, and has no scroller to watch.
    pub fn of(session: &str, event: &AgentEvent) -> Option<Root> {
        event.subagent.is_none().then(|| Root::chat(session))
    }
}

/// Has `e` say where it is: its box as laid out, at the height it is drawn. The two
/// differ inside a parent moved by `El::offset`, as the window over a running turn is
/// by everything above it.
pub fn on_placed(e: El, says: impl Fn(&mut App, [f32; 4], &mut Tx) + 'static) -> El {
    /// Not drawn yet.
    const NOWHERE: f32 = f32::MAX;
    let drawn = Live::new([NOWHERE; 4]);
    let (says, read) = (Rc::new(says), drawn.clone());
    let rests = says.clone();
    e.drawn_rect_into(&drawn)
        .on_layout_tx(move |app: &mut App, [x, y, w, h], tx: &mut Tx| {
            let [_, at, ..] = read.get();
            says(app, [x, if at == NOWHERE { y } else { at }, w, h], tx);
        })
        // Not this alone: it says nothing for as long as a scroll glides.
        .on_drawn_layout_tx(move |app: &mut App, rect, tx: &mut Tx| rests(app, rect, tx))
}

/// Has a chat's `scroller` say where it is, for the pictures given `root`.
pub fn watch_scroller(scroller: El, root: &Root) -> El {
    let root = root.0.clone();
    scroller.on_layout_tx(move |app: &mut App, rect, tx: &mut Tx| {
        let known = app.part_mut::<Pictures>().roots.insert(root.clone(), rect);
        if known == Some(rect) || !load::moved(app, |_, copy| copy.root.as_ref() == Some(&root)) {
            tx.live_only();
        }
    })
}

/// Notes how large the window is, for what is in [`Root::window`]. True where
/// that is news.
fn see_window(app: &mut App) -> bool {
    let (w, h) = app.window.get().size;
    let (Root(key), rect) = (Root::window(), [0.0, 0.0, w, h]);
    app.part_mut::<Pictures>().roots.insert(key, rect) != Some(rect)
}

/// Judges what is in the window again once it is another size, which moves none
/// of it. True where that changed any picture.
pub(crate) fn frame(app: &mut App) -> bool {
    let Root(key) = Root::window();
    load::see_display(app);
    see_window(app) && load::moved(app, |_, copy| copy.root.as_ref() == Some(&key))
}

/// Points between a box and the view, each a `(top, bottom)`: 0 where they overlap.
pub(crate) fn gap(of: (f32, f32), view: (f32, f32)) -> f32 {
    if of.1 < view.0 {
        view.0 - of.1
    } else if of.0 > view.1 {
        of.0 - view.1
    } else {
        0.0
    }
}

/// Where a picture at `rect` sits in `root`'s box, and how far off it. `was` is
/// what it was before: in a pane of no height, that is what it is frozen as.
pub(crate) fn place(rect: [f32; 4], root: [f32; 4], was: View) -> (View, f32) {
    let ends = |[_, y, _, h]: [f32; 4]| (y, y + h);
    if root[3] <= 0.0 {
        let kept = matches!(was, View::Visible | View::Near | View::Hidden);
        return (if kept { View::Hidden } else { was }, 0.0);
    }
    let off = gap(ends(rect), ends(root));
    let view = if off == 0.0 {
        View::Visible
    } else if off <= root[3] * NEAR_SCREENS {
        View::Near
    } else {
        View::Far
    };
    (view, off)
}

#[cfg(test)]
#[path = "tests/near.rs"]
mod tests;
