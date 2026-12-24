use rune::{El, Tx, col, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Dialog, Variant, spinner};
use ui_base::{App, type_};
use ui_plugins::{LOCAL, source};

use crate::row::{icon_button, listing_icon};
use crate::state;

/// Who made it, with a way to its code, before it installs.
pub fn float(app: &App) {
    let Some(asking) = app.part::<state::State>().and_then(|s| s.asking.as_ref()) else {
        return;
    };
    let look = app.look();
    let listing = &asking.listing;
    let on = match state::server(app) {
        id if id == LOCAL => String::new(),
        id => format!(" on {}", state::server_name(app, &id)),
    };
    let title = format!("Install {}{on}", listing.title);
    let by = format!("By {}", listing.author);
    let url = source(listing);
    let view = icon_button(
        look,
        "plugin-market/dialog/source".into(),
        "View source",
        &lucide::EXTERNAL_LINK,
    )
    .on_press(move |_: &mut App, tx: &mut Tx| {
        // The system's browser, not the task's own: Settings is about no task.
        if let Err(e) = tx.open_url(&url) {
            log::warn!("could not open a listing's code: {e:?}");
        }
    });
    let words = text(title.clone())
        .font(type_::medium(type_::UI))
        .color(look.var("--popover-foreground"))
        .wrap();
    let head = col()
        .gap(6.0)
        .child(
            row()
                .items_center()
                .gap(8.0)
                .child(listing_icon(app, listing))
                .child(words.shrink()),
        )
        .child(
            row()
                .items_center()
                .gap(4.0)
                .child(
                    text(by.clone())
                        .font(type_::UI)
                        .color(look.c.muted_foreground)
                        .wrap()
                        .shrink(),
                )
                .child(view),
        );
    let mut dialog = Dialog::new("plugin-market/dialog", title).description(by).head(head);
    if asking.busy {
        dialog = dialog.held();
    }
    if let Some(e) = asking.error.as_ref().filter(|e| !e.is_empty()) {
        dialog = dialog.child(text(e.clone()).font(type_::UI).color(look.c.destructive).wrap());
    }
    let dialog = dialog.footer(buttons(app, asking.busy));
    app.float(|layer| dialog.build(look, layer, |app: &mut App, _: &mut Tx| state::close(app)));
}

fn buttons(app: &App, busy: bool) -> [El; 2] {
    let look = app.look();
    let cancel = Button::new("plugin-market/dialog/cancel")
        .label("Cancel")
        .variant(Variant::Ghost)
        .disabled(busy)
        .build(look)
        .on_press(|app: &mut App, _: &mut Tx| state::close(app));
    let mut install = Button::new("plugin-market/dialog/install")
        .label("Install")
        .disabled(busy);
    if busy {
        install = install.leading(spinner(16.0, look.c.button_primary_foreground));
    }
    let install = install
        .build(look)
        .autofocus()
        .on_press(|app: &mut App, _: &mut Tx| state::install(app));
    [cancel, install]
}
