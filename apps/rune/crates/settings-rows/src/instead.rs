//! What a tab shows in place of its list: nothing in it, nobody signed in, or a
//! read that failed.

use rune::{El, Icon, Tx, row, text};
use ui_base::kit::{Button, Look, Size, Variant};
use ui_base::{Action, App, type_};

use crate::{CardRow, IconTile, card};

/// The one row of an empty list.
pub fn empty_row(look: &Look, glyph: &'static Icon, title: &str) -> CardRow {
    CardRow::new(title)
        .icon(IconTile::new(glyph).dim(true).build(look))
        .dim(true)
}

/// All a tab shows while no Dray account is signed in, where it needs one.
pub fn signed_out(look: &Look, key: &str, glyph: &'static Icon) -> El {
    let ask = Button::new(key)
        .label("Sign in")
        .size(Size::Sm)
        .build(look)
        .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::SignIn, tx));
    card(look, [empty_row(look, glyph, "Signed out").child(ask).build(look)])
}

/// Why a tab's first read failed, and Retry, which `key` names.
pub fn unread(look: &Look, key: &str, why: &str, retry: impl Fn(&mut App) + 'static) -> El {
    let retry = Button::new(key)
        .label("Retry")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .build(look)
        .on_press(retry);
    let why = text(why)
        .font(type_::UI)
        .color(look.c.destructive)
        .wrap_anywhere()
        .grow(1.0)
        .min_w(0.0);
    row().w_full().px(4.0).gap(8.0).items_center().child(why).child(retry)
}
