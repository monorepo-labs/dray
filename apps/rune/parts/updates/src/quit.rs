//! Confirms every quit (`QuitDialog.tsx`). It asks whatever is running: a
//! question that comes only sometimes is one nobody builds a habit around.

use rune::{Color, Tx, row};
use ui_base::kit::{Button, Dialog, Size, Variant};
use ui_base::{App, type_};
use ui_updates::quit;

/// Floats the question while it is open.
pub fn dialog(app: &App) {
    if !quit::asking(app) {
        return;
    }
    let look = app.look();
    let button = |key: &str, label: &str| {
        Button::new(key)
            .label(label)
            .size(Size::Sm)
            .font(type_::medium(type_::UI))
    };
    // Stopping every session is the rare choice, so it is quiet and across the
    // footer from the other two.
    let completely = button("quit/completely", "Quit completely")
        .variant(Variant::Ghost)
        .muted()
        .hover_ink(look.c.destructive)
        .build(look)
        .px(2.0)
        .hover_fill(Color::TRANSPARENT)
        .on_press(|app: &mut App, tx: &mut Tx| quit::confirm(app, true, tx));
    let cancel = button("quit/cancel", "Cancel")
        .variant(Variant::Outline)
        .build(look)
        .on_press(|app: &mut App| quit::dismiss(app));
    // Focused, so the quit shortcut and then Enter is the whole of the common case.
    let quit = button("quit/quit", "Quit")
        .build(look)
        .autofocus()
        .on_press(|app: &mut App, tx: &mut Tx| quit::confirm(app, false, tx));
    let footer = row()
        .w_full()
        .justify_between()
        .child(completely)
        .child(row().gap(8.0).child(cancel).child(quit));
    let dialog = Dialog::alert("quit", "Quit Dray?")
        .description("Sessions keep running in the background. Quit completely stops them too.")
        .footer([footer]);
    app.float(|layer| dialog.build(look, layer, |app: &mut App, _: &mut Tx| quit::dismiss(app)));
}
