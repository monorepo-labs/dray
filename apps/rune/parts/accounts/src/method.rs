//! `SignInMethod.tsx`: the fields a sign-in form is made of. They are the
//! `signin` job's: when `ui-signin` has them, this file goes.

use rune::{Autofill, Cursor, El, Side, TextEdit, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Item, Look, Menu, Size, Variant, focus_ring, input};
use ui_base::{App, fade, radius, type_};

use crate::data::{AuthOption, Provider};
use crate::opens;

/// `@md` on a container: the label moves from above its control to beside it.
const WIDE: f32 = 448.0;
const LABEL: f32 = 80.0;
const GAP: f32 = 12.0;

/// How a form lays its fields out, from the room inside it.
#[derive(Clone, Copy)]
pub struct Room(pub f32);

impl Room {
    pub fn wide(self) -> bool {
        self.0 >= WIDE
    }
}

/// A `<label>`: pressing it goes to what it names, which says the same itself,
/// so the keyboard skips this one.
pub fn label(look: &Look, words: &str, of: String) -> El {
    text(words)
        .font(type_::medium(type_::UI))
        .color(look.c.foreground)
        .cursor(Cursor::Default)
        .focusable(false)
        .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(of.clone(), false))
}

/// A label and its control. `centred` is off for a control of several lines,
/// whose label then sits a little down to meet the first. `of` is the control's
/// key, where the label is one: pressing it goes there.
pub fn field(look: &Look, room: Room, name: &str, of: Option<String>, centred: bool, control: El) -> El {
    let key = format!("field/{name}");
    let label = match of {
        Some(key) => label(look, name, key),
        None => text(name),
    };
    let label = label.font(type_::UI).color(look.c.muted_foreground);
    if !room.wide() {
        return col().key(key).w_full().gap(6.0).child(label).child(control.w_full());
    }
    let label = el().w(LABEL).child(label);
    let row = row().key(key).w_full().gap(GAP);
    let row = if centred {
        row.items_center().child(label)
    } else {
        row.items_start().child(label.pt(6.0))
    };
    row.child(control.grow(1.0).min_w(0.0))
}

/// The dropdown of providers.
pub fn picker(
    app: &App,
    room: Room,
    value: Option<&str>,
    items: &[Provider],
    pick: impl Fn(&mut App, &str) + Clone + 'static,
) -> El {
    let (key, label) = ("form/provider", "Provider");
    let look = app.look();
    let current = items.iter().find(|i| Some(i.id.as_str()) == value);
    let said = current.map_or("Pick a provider", |i| &i.label);
    let ink = match current {
        Some(_) => look.var("--secondary-foreground"),
        None => look.c.muted_foreground,
    };
    let font = rune::TextStyle {
        size: 12.8,
        line_height: 20.0,
        ..type_::medium(type_::UI)
    };
    let open = app.menu(key).is_some();
    let button = Button::new(key)
        .name(format!("{label}: {said}"))
        .leading(text(said).font(font).color(ink).truncate().shrink())
        .trailing(icon(&lucide::CHEVRON_DOWN, 14.0).color(look.var("--secondary-foreground")))
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .menu_open(open)
        .build(look)
        .justify_between();
    if open {
        let entries = items.iter().map(|i| {
            let (id, pick) = (i.id.clone(), pick.clone());
            let mut item = Item::new(&i.label).on_select(move |app: &mut App, _: &mut Tx| pick(app, &id));
            if Some(i.id.as_str()) == value {
                item = item.lead(icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground")));
            }
            item.into()
        });
        let menu = Menu::new(
            format!("{key}/menu"),
            At::Key(key.into(), Side::Bottom),
            entries.collect(),
        )
        .max_height(256.0);
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    field(look, room, label, Some(key.into()), true, opens(button, key, |_| {}))
}

/// How to sign in: one radio per way in, with what to know about each under it.
/// Nothing where there is only one.
pub fn method_choice(
    look: &Look,
    room: Room,
    options: &[AuthOption],
    value: Option<&str>,
    in_use: Option<&str>,
    pick: impl Fn(&mut App, &str) + Clone + 'static,
) -> Option<El> {
    if options.len() < 2 {
        return None;
    }
    let c = &look.c;
    let radio = |o: &AuthOption| {
        let on = Some(o.id.as_str()) == value;
        let dot = el().size(12.0, 12.0).radius(6.0).a11y_hidden();
        let dot = if on {
            dot.border(4.0, c.foreground)
        } else {
            dot.border(1.0, c.border)
        };
        let name = row()
            .child(text(&o.label).font(type_::UI).color(c.foreground))
            .children(
                (Some(o.id.as_str()) == in_use).then(|| text(" · in use").font(type_::UI).color(c.muted_foreground)),
            );
        let hint = o.hint.as_deref().filter(|h| !h.is_empty());
        let words = col()
            .shrink()
            .child(name)
            .children(hint.map(|h| text(h).font(type_::UI).color(c.muted_foreground).wrap()));
        let shape = row()
            .key(format!("method/{}", o.id))
            .role("radio")
            .label(&o.label)
            .checked(on)
            .w_full()
            .items_start()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .radius(radius::LG)
            .cursor(Cursor::Default)
            .child(el().pt(4.0).child(dot))
            .child(words);
        let shape = if on {
            shape.fill(c.muted)
        } else {
            shape.hover_fill(fade(c.muted, 0.5))
        };
        let (id, pick) = (o.id.clone(), pick.clone());
        focus_ring(look, shape).on_press(move |app: &mut App| pick(app, &id))
    };
    let group = col()
        .role("radiogroup")
        .label("Sign-in method")
        .gap(4.0)
        .children(options.iter().map(radio));
    Some(field(look, room, "Method", None, false, group))
}

/// The key, masked, and kept from whatever would fill or save it.
pub fn key_field(
    look: &Look,
    room: Room,
    key: &str,
    edit: &TextEdit,
    placeholder: &str,
    wire: impl FnOnce(El) -> El,
) -> El {
    let shape = |e: El| wire(e.label("API key").autofill(Autofill::Off).spellcheck(false));
    let control = input(look, key, edit, placeholder, shape);
    field(look, room, "Key", Some(format!("{key}/text")), true, control)
}
