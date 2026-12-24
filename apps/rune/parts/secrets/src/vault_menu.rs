//! `VaultMenu.tsx`: every saved secret a card can take, with a search.
//! Picking one only changes what the card would send.

use std::sync::Arc;

use rune::{Align, El, Key, KeyEvent, ScrollSpec, Side, Tx, col, icon, row, text, text_input};
use ui_base::icons::{hero, lucide};
use ui_base::kit::{self, At, Button, Popup, Size, Variant, popup_row};
use ui_base::{App, radius, type_};
use ui_vault::machine_label;

use crate::ask::Ask;
use crate::bits::{SM, reachable, state};
use crate::machines;
use crate::names::{matches, split_likely};
use crate::single::{Read, choose, trigger_glyphs};
use crate::state::{Choice, State, VaultRow};

fn menu_id(ask: &Ask) -> String {
    format!("secret/{}/vault", ask.id)
}

/// Makes `b` open the menu `id`, by a press or as Down does on a trigger.
pub fn opens(b: El, id: String, key: String, disabled: bool) -> El {
    if disabled {
        return b;
    }
    let open = move |app: &mut App| {
        app.part_mut::<State>().query.clear();
        app.open_menu(id.clone(), At::Key(key.clone(), Side::Bottom));
    };
    let by_key = open.clone();
    reachable(b)
        .on_press(move |app: &mut App, _: &mut Tx| open(app))
        .on_key(move |app: &mut App, key: &KeyEvent, _: &mut Tx| {
            let down = key.key == Key::Down;
            if down {
                by_key(app);
            }
            down
        })
}

/// The split button's ⌄: the menu from under it and over the card.
pub fn split_trigger(app: &App, ask: &Arc<Ask>, read: &Read, disabled: bool, key: &str) -> El {
    let look = app.look();
    let key = format!("{key}/another");
    let id = menu_id(ask);
    let ink = look.c.button_primary_foreground;
    if app.menu(&id).is_some() {
        draw(app, ask, read, key.clone(), key.clone(), 4.0);
    }
    let b = Button::new(&key)
        .name("Pick another saved secret")
        .size(Size::IconSm)
        .trailing(icon(&lucide::CHEVRON_DOWN, 16.0).color(ink))
        // It keeps its own fill while open.
        .menu_open(false)
        .disabled(disabled)
        .build(look)
        .expanded(app.menu(&id).is_some())
        .size(32.0, 32.0)
        .corners([0.0, radius::MD, radius::MD, 0.0]);
    opens(b, id, key, disabled)
}

/// The key and ⌄ inside the paste field. The menu drops from the field itself:
/// its right edge, just under it.
pub fn field_trigger(app: &App, ask: &Arc<Ask>, read: &Read, disabled: bool, key: &str) -> El {
    let look = app.look();
    let trigger = format!("{key}/saved");
    let id = menu_id(ask);
    let open = app.menu(&id).is_some();
    if open {
        draw(app, ask, read, format!("{key}/field"), trigger.clone(), 5.0);
    }
    let b = Button::new(&trigger)
        .name("Use a saved secret")
        .size(Size::Xs)
        .variant(Variant::Ghost)
        .trailing(trigger_glyphs(look, open))
        .menu_open(open)
        .disabled(disabled)
        .build(look)
        .px(6.0);
    opens(b, id, trigger, disabled).pin(None, Some(4.0), Some(4.0), None)
}

fn draw(app: &App, ask: &Arc<Ask>, read: &Read, anchor: String, trigger: String, gap: f32) {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let quiet = c.muted_foreground;
    let st = state(app);
    let id = menu_id(ask);

    let mut names: Vec<&str> = Vec::new();
    for r in &read.rows {
        if !names.contains(&r.name.as_str()) {
            names.push(&r.name);
        }
    }
    let kept = matches(&names, &st.query.text);
    let found: Vec<VaultRow> = read
        .rows
        .iter()
        .filter(|r| kept.contains(&r.name.as_str()))
        .cloned()
        .collect();
    let (likely, rest) = split_likely(&ask.name, found, |r| &r.name);
    // Return in the search takes this one, so it reads as chosen while typing.
    let first = likely.iter().chain(&rest).find(|r| !r.locked).cloned();
    let row_key = |r: &VaultRow| format!("{id}/{}:{}", r.server.as_deref().unwrap_or_default(), r.name);
    let first_key = first.as_ref().map(row_key);

    let line = |r: &VaultRow| {
        let lit = st.in_search && first.as_ref() == Some(r);
        let current = matches!(&read.choice, Choice::Row(at) if at == r);
        let on = r.server.as_deref().map(|server| {
            let mark = if r.locked {
                icon(&hero::LOCK_CLOSED, 12.0).label("Vault locked")
            } else {
                icon(machines::mark(app, server), 14.0)
            };
            row()
                .items_center()
                .gap(4.0)
                .child(mark.color(quiet))
                .child(text(machine_label(app, server)).font(type_::UI).color(quiet))
        });
        let body = row()
            .h(32.0)
            .w_full()
            .items_center()
            .gap(8.0)
            .px(8.0)
            .radius(radius::LG)
            .fill(if lit {
                look.var("--accent")
            } else {
                rune::Color::TRANSPARENT
            })
            .child(icon(&hero::KEY, 14.0).color(quiet))
            .child(
                text(r.name.clone())
                    .font(SM.mono())
                    .color(if r.locked { quiet } else { ink })
                    .truncate()
                    .grow(1.0)
                    .shrink(),
            )
            .children(on)
            .children(current.then(|| icon(&lucide::CHECK, 16.0).color(ink)));
        let item = popup_row(look, &row_key(r), &r.name, None, r.locked, body);
        if r.locked {
            return item;
        }
        let (of, picked) = (ask.clone(), r.clone());
        item.on_press(move |app: &mut App, tx: &mut Tx| {
            close(app);
            choose(app, &of, picked.clone(), tx);
        })
    };

    let of = ask.clone();
    let enter = first.clone();
    let search = text_input(&st.query, SM)
        .key(format!("{id}/search"))
        .single_line()
        .placeholder(format!("Search {} saved", read.rows.len()), quiet)
        .label("Search saved secrets")
        .color(c.foreground)
        .no_focus_ring()
        .grow(1.0)
        .autofocus()
        .on_edit(|app: &mut App| &mut app.part_mut::<State>().query)
        .on_focus_change(|app: &mut App, on, _: &mut Tx| app.part_mut::<State>().in_search = on)
        .on_input_key(move |_: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let down = key.key == Key::Down;
            if let (true, Some(first)) = (down, &first_key) {
                tx.focus(first.clone(), true);
            }
            down
        })
        .on_submit(move |app: &mut App, tx: &mut Tx| {
            if let Some(first) = &enter {
                close(app);
                choose(app, &of, first.clone(), tx);
            }
        });
    let search = row()
        .h(32.0)
        .items_center()
        .gap(8.0)
        .px(8.0)
        .child(icon(&lucide::SEARCH, 14.0).color(quiet))
        .child(search);

    let none = likely.is_empty() && rest.is_empty();
    let mut list = col()
        .key(format!("{id}/list"))
        .scroll(ScrollSpec::default())
        .max_h(416.0)
        .min_h(0.0)
        .shrink()
        .w_full()
        .padding(4.0)
        .child(search);
    let mut rows = col().role("menu").focus_group().focus_group_wrap(false);
    if !likely.is_empty() {
        rows = rows
            .child(text("Likely").font(type_::XS).color(quiet).ml(8.0).mt(4.0).mb(4.0))
            .children(likely.iter().map(line));
    }
    for (i, r) in rest.iter().enumerate() {
        let gap = match (i, likely.is_empty()) {
            (0, true) => 4.0,
            (0, false) => 8.0,
            _ => 0.0,
        };
        rows = rows.child(line(r).mt(gap));
    }
    list = list.child(rows);
    if none {
        list = list.child(
            text("No saved secret matches.")
                .font(type_::UI)
                .color(quiet)
                .ml(8.0)
                .mt(10.0)
                .mb(6.0),
        );
    }
    app.float(|layer| {
        Popup {
            key: id.clone(),
            anchor,
            trigger: Some(trigger),
            align: Align::End,
            gap,
        }
        .build(look, layer, col().w(320.0).child(list), |app: &mut App, _: &mut Tx| {
            close(app)
        });
    });
}

fn close(app: &mut App) {
    app.menu = None;
    app.part_mut::<State>().query.clear();
}

/// A menu row naming a machine, `tail` at its end, ticked where it is the pick.
pub fn machine_row(
    app: &App,
    key: &str,
    mark: (&'static rune::Icon, f32),
    name: &str,
    picked: bool,
    locked: bool,
    tail: Option<El>,
) -> El {
    let look = app.look();
    let ink = look.var("--popover-foreground");
    let end = if locked {
        Some(
            icon(&hero::LOCK_CLOSED, 14.0)
                .color(look.c.muted_foreground)
                .label("Vault locked")
                .pin(None, Some(7.0), Some(8.0), None),
        )
    } else {
        picked.then(|| {
            icon(&lucide::CHECK, 16.0)
                .color(ink)
                .pin(None, Some(6.0), Some(8.0), None)
        })
    };
    let body = row()
        .items_center()
        .gap(8.0)
        .py(4.0)
        .pl(6.0)
        .pr(32.0)
        .radius(radius::MD)
        .child(icon(mark.0, mark.1).color(ink))
        .child(
            text(name.to_string())
                .font(SM)
                .color(if locked { look.c.muted_foreground } else { ink })
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .children(tail)
        .children(end);
    kit::popup_row(look, key, name, Some(picked), locked, body)
}

/// A small menu of [`machine_row`]s under `trigger`.
pub fn machine_menu(app: &App, id: &str, trigger: String, width: f32, rows: Vec<El>) {
    let look = app.look();
    app.float(|layer| {
        Popup {
            key: id.into(),
            anchor: trigger,
            trigger: None,
            align: Align::Start,
            gap: 4.0,
        }
        .build(
            look,
            layer,
            col()
                .w(width)
                .padding(4.0)
                .focus_group()
                .focus_group_wrap(false)
                .children(rows),
            |app: &mut App, _: &mut Tx| app.menu = None,
        );
    });
}
