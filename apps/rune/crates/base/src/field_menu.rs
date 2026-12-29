//! A text field's own menu, on a system with none to show for it: Linux. A Mac
//! and Windows put up theirs, and never ask here.

use rune::{El, FieldMenuRequest, Key, KeyEvent, PopupEntry, PopupItem, Tx, el};
use ui_kit::{At, Entry, Item, Layer, Menu};

use crate::App;

const KEY: &str = "field-menu";

pub(crate) struct FieldMenu {
    asked: FieldMenuRequest,
    /// The entry the arrow keys are on.
    lit: Option<usize>,
}

pub(crate) fn open(app: &mut App, asked: FieldMenuRequest, _: &mut Tx) {
    app.field_menu = Some(FieldMenu { asked, lit: None });
}

pub(crate) fn answer(app: &mut App, id: Option<&str>, tx: &mut Tx) {
    app.field_menu = None;
    tx.resolve_field_menu(id);
}

fn enabled(entry: &PopupEntry) -> Option<&PopupItem> {
    match entry {
        PopupEntry::Item(item) if item.is_enabled() => Some(item),
        _ => None,
    }
}

/// The keys while it is up. The field still has the focus, so none may reach it.
pub(crate) fn key(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(menu) = &mut app.field_menu else { return false };
    let entries = menu.asked.menu().entries();
    let len = entries.len();
    let live = |i: &usize| enabled(&entries[*i]).is_some();
    match key.key {
        Key::Escape => answer(app, None, tx),
        Key::Down => {
            let from = menu.lit.map_or(0, |i| i + 1);
            menu.lit = (0..len).map(|n| (from + n) % len).find(live);
        }
        Key::Up => {
            let from = menu.lit.unwrap_or(len);
            menu.lit = (1..=len).map(|n| (from + len - n) % len).find(live);
        }
        Key::Enter => {
            let lit = menu.lit.and_then(|i| enabled(&entries[i]));
            if let Some(id) = lit.map(|item| item.id().to_owned()) {
                answer(app, Some(&id), tx);
            }
        }
        _ => {}
    }
    true
}

pub(crate) fn draw(app: &App) -> Layer {
    let mut layer = Layer::new();
    let Some(FieldMenu { asked, lit }) = &app.field_menu else {
        return layer;
    };
    let entry = |(i, entry): (usize, &PopupEntry)| match entry {
        PopupEntry::Item(item) => {
            let id = item.id().to_owned();
            let row = Item::new(item.title.clone())
                .disabled(!item.is_enabled())
                .lit(*lit == Some(i));
            let row = if item.is_checked() { row.checkbox(true) } else { row };
            Some(
                row.on_select(move |app: &mut App, tx: &mut Tx| answer(app, Some(&id), tx))
                    .into(),
            )
        }
        PopupEntry::Separator => Some(Entry::Separator),
        _ => None,
    };
    let entries = asked.menu().entries().iter().enumerate().filter_map(entry).collect();
    layer.push(veil());
    let at = asked.point();
    Menu::new(KEY, At::Point(at.x, at.y), entries)
        .over_field()
        .build(app.look(), &mut layer, |app: &mut App, tx| answer(app, None, tx));
    // The field may be in a dialog, which would count a press here as one outside it.
    layer.into_iter().map(|e| e.modal_exempt(true)).collect()
}

/// Holds the window still behind it. A press anywhere off the menu shuts it.
fn veil() -> El {
    el().key("field-menu/veil")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .a11y_hidden()
        .preserve_focus_on_press(true)
        // Or the press goes through it, and takes the focus off the field.
        .on_press(|_: &mut App| {})
        .on_any_press(|app: &mut App, _, _, tx: &mut Tx| match tx.is_hovered(KEY) {
            true => tx.live_only(),
            false => answer(app, None, tx),
        })
}
