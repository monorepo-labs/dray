//! Dragging a tab along the row. The kit holds the drag and the tabs that step
//! aside for it; this says what the first one's curves make of it.

use rune::Tx;
use ui_base::App;
use ui_base::kit::{Axis, Drags, Reorder};

use crate::acts;
use crate::order::Key;
use crate::row::Rows;

/// The row's element, which the kit measures the drag against.
pub const LIST: &str = "tabs/row";

/// The drag of the row on screen.
pub struct Drag(pub Reorder);

impl Default for Drag {
    fn default() -> Drag {
        Drag(Reorder::new(Axis::X))
    }
}

impl Drag {
    /// How far the first tab has come off the sheet's edge: its own travel, or
    /// a whole tab once it steps aside for another taking its place.
    pub fn first_out(&self) -> f32 {
        self.0.offset(0).max(0.0)
    }
}

/// What dragging the tabs `keys` does. A drop on one also picks it: the press
/// that began it ends there.
pub fn drags(keys: Vec<Key>) -> Drags<App> {
    let drawn = keys.clone();
    Drags::new(
        LIST,
        keys,
        |app: &mut App| &mut app.part_mut::<Rows>().drag.0,
        move |app: &mut App, _: &mut Tx, to| {
            acts::dropped(app, &drawn, to.key, to.to);
            // Written already, with nothing to wait for.
            false
        },
    )
    .leaving(
        |app: &mut App, _: &mut Tx, key, at| acts::held_over(app, key, at),
        |app: &mut App, tx: &mut Tx, key| acts::split_out(app, key, tx),
    )
}
