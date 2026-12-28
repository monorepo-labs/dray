use rune::{El, Icon, Tx};
use ui_base::kit::{Button, Look, Size};
use ui_base::{Action, App};

use crate::{CardRow, IconTile, card};

/// All a tab shows while no Dray account is signed in, where it needs one.
pub fn signed_out(look: &Look, key: &str, icon: &'static Icon) -> El {
    let ask = Button::new(key)
        .label("Sign in")
        .size(Size::Sm)
        .build(look)
        .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::SignIn, tx));
    let row = CardRow::new("Signed out")
        .icon(IconTile::new(icon).dim(true).build(look))
        .dim(true)
        .child(ask);
    card(look, [row.build(look)])
}
