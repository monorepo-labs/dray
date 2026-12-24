use rune::{El, KeyEvent, LoopSpec, ScrollSpec, Span, Tx, col, el, icon, row, text, text_input};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Dialog, Size, Variant, icon_toggle};
use ui_base::{App, Shortcut, pressed, type_};

use crate::{Doc, Mode, edit, file_name, find, reload_doc, save_doc, save_if_dirty, set_mode};

/// Save, drawn only while there is something to write.
pub fn save_button(app: &App, store: &str, doc: &Doc) -> Option<El> {
    if !doc.dirty() {
        return None;
    }
    let (store, path) = (store.to_string(), doc.path.clone());
    let mut button = Button::new("doc/save")
        .label("Save")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .busy(doc.saving());
    if doc.saving() {
        let spinner = icon(&lucide::LOADER2, 14.0).color(app.look().c.foreground);
        button = button.leading(spinner.looping(LoopSpec::rotation(1.0)));
    }
    let save = move |app: &mut App, _: &mut Tx| save_doc(app, &store, &path, false);
    Some(button.build(app.look()).on_press(save))
}

/// Read or Edit, per doc.
pub fn mode_toggle(app: &App, store: &str, doc: &Doc) -> El {
    let options = [("Read", &lucide::EYE), ("Edit", &lucide::PENCIL)];
    let at = (doc.mode == Mode::Edit) as usize;
    icon_toggle(app.look(), "doc/mode", &options, at, |i, cell| {
        let mode = if i == 0 { Mode::View } else { Mode::Edit };
        let (store, path) = (store.to_string(), doc.path.clone());
        cell.on_press(move |app: &mut App, _: &mut Tx| set_mode(app, &store, &path, mode))
    })
}

/// Save and Read/Edit for a markdown file in the Files view, which the titlebar
/// draws. Nothing until the viewer has handed the file over.
pub fn controls(app: &App, store: &str, path: &str) -> Vec<El> {
    let Some(doc) = find(app, store, path) else {
        return Vec::new();
    };
    let save = save_button(app, store, doc);
    save.into_iter().chain([mode_toggle(app, store, doc)]).collect()
}

/// A Files tab's icon, with the unsaved dot on its corner: amber where the file
/// has moved on disk as well.
pub fn tab_icon(app: &App, store: &str, path: &str, icon: El) -> El {
    let Some(doc) = find(app, store, path).filter(|d| d.dirty()) else {
        return icon;
    };
    let c = &app.look().c;
    let dot = dot(app, doc, c.foreground)
        .pin(Some(-2.0), None, Some(-2.0), None)
        .outline(2.0, 0.0, c.background);
    row().child(icon).child(dot)
}

/// The unsaved dot, in `ink` or amber.
pub fn dot(app: &App, doc: &Doc, ink: rune::Color) -> El {
    let stale = doc.stale();
    let e = el().size(6.0, 6.0).radius(3.0).role("img");
    e.fill(if stale { app.look().c.accent_command } else { ink })
        .label(if stale {
            "Unsaved, and changed on disk"
        } else {
            "Unsaved"
        })
}

/// What the reader has to settle: the file moved under their edits, or a write failed.
pub fn stale_strip(app: &App, store: &str, doc: &Doc) -> Option<El> {
    let ready = doc.ready()?;
    if !ready.stale && ready.save_error.is_none() {
        return None;
    }
    let look = app.look();
    let c = &look.c;
    let button = |key: &str, label: &str, act: fn(&mut App, &str, &str)| {
        let (store, path) = (store.to_string(), doc.path.clone());
        Button::new(key)
            .label(label)
            .variant(Variant::Outline)
            .size(Size::Sm)
            .build(look)
            .on_press(move |app: &mut App, _: &mut Tx| act(app, &store, &path))
    };
    let mut strip = col()
        .key("doc/stale")
        .w_full()
        .gap(6.0)
        .px(12.0)
        // The border's own pixel counts in CSS and not here.
        .pt(8.0)
        .pb(9.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border);
    if ready.stale {
        let note = text("This file changed on disk since you opened it.")
            .font(type_::UI)
            .color(c.muted_foreground)
            .wrap();
        strip = strip.child(
            row()
                .gap(8.0)
                .items_center()
                .child(note.grow(1.0).min_w(0.0))
                .child(button("doc/discard", "Discard my edits", reload_doc))
                .child(button("doc/overwrite", "Overwrite", |app, store, path| {
                    save_doc(app, store, path, true)
                })),
        );
    }
    let failed = ready.save_error.clone();
    Some(strip.children(failed.map(|why| text(why).font(type_::UI).color(c.destructive).wrap())))
}

/// The draft as plain text, `pad` points in from the sides and from the top.
///
/// It scrolls, and the caller adds the bar: that goes on last, since it wraps
/// the scroller in a box of its own.
///
/// Tab moves on rather than indenting: it is the keyboard's way out of the box.
pub fn editor(app: &App, store: &str, doc: &Doc, pad: (f32, f32)) -> Option<El> {
    let c = &app.look().c;
    let ready = doc.ready()?;
    let bind = (store.to_string(), doc.path.clone());
    let keys = bind.clone();
    let field = text_input(&ready.edit, type_::CODE)
        .key("text")
        .label(doc.name())
        .color(c.foreground)
        .caret_color(c.foreground)
        .wrap_anywhere()
        .w_full()
        .min_h_frac(1.0)
        .px(pad.0)
        .py(pad.1)
        .return_inserts_newline(true)
        .indent_with_tab(false)
        .no_focus_ring()
        .on_edit_opt(move |app: &mut App| edit(app, &bind.0, &bind.1))
        // The file the caret is in, whatever else holds the chord.
        .on_input_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let save = pressed(app, Shortcut::DocSave, key, tx);
            if save {
                save_if_dirty(app, &keys.0, &keys.1);
            }
            save
        });
    let scroll = col()
        .key(format!("doc/edit/{store}/{}", doc.path))
        .scroll(ScrollSpec::default())
        .w_full()
        .h_full()
        .min_h(0.0);
    Some(scroll.child(field))
}

/// "Close without saving?", for a doc with unsaved edits.
pub fn discard_confirm(
    app: &App,
    path: &str,
    confirm: impl Fn(&mut App, &mut Tx) + 'static,
    close: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) {
    let look = app.look();
    let name = file_name(path);
    let words = format!("{name} has unsaved edits. Closing it here discards them. The file on disk is untouched.");
    let shown = text(words.clone())
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .spans([Span::new(0, name.len()).weight(500.0).color(look.c.foreground)])
        .wrap();
    let button = |key: &str, label: &str, variant| {
        Button::new(key)
            .label(label)
            .variant(variant)
            .size(Size::Sm)
            .font(type_::medium(type_::UI))
            .build(look)
            .focusable(true)
            .press_on_return()
    };
    let dialog = Dialog::alert("doc/confirm", "Close without saving?")
        .described(words, shown)
        .footer([
            button("doc/keep", "Keep editing", Variant::Outline)
                .autofocus()
                .on_press(close.clone()),
            button("doc/discard-edits", "Discard edits", Variant::Danger).on_press(confirm),
        ]);
    app.float(|layer| dialog.build(look, layer, close));
}
