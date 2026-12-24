use rune::{El, Tx};

use crate::{Action, App};

/// Tells whoever drew a [`crate::Place::Backdrop`] about the cursor over `card`,
/// its contents included. The card keeps every click.
pub fn over_backdrop(card: El) -> El {
    card.on_pointer_move_local(|app: &mut App, at, tx: &mut Tx| {
        tx.live_only();
        app.act(Action::PagePointer(Some([at.window_x, at.window_y])), tx);
    })
    .hover_tracks_bounds()
    .on_hover_change(|app: &mut App, over, tx: &mut Tx| {
        if !over {
            tx.live_only();
            app.act(Action::PagePointer(None), tx);
        }
    })
}
