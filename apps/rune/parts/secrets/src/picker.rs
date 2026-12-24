//! `SecretPicker.tsx`: every secret saved on the answering machine, the
//! current pick ticked. Picking one makes it the row's Use saved; nothing is
//! sent until Share is pressed.

use std::sync::Arc;

use rune::{Key, KeyEvent, ScrollSpec, Tx, col, icon, row, text};
use ui_base::icons::{hero, lucide};
use ui_base::kit::Dialog;
use ui_base::{App, radius, type_};

use crate::ask::Ask;
use crate::bits::{Input, SM};
use crate::names::{SEARCH_AFTER, matches};
use crate::state::{Field, Group, State};

/// A row's height, and how many are shown before it scrolls.
const ROW: f32 = 32.0;
const ROWS_SHOWN: usize = 9;

/// Puts it up for `ask`, a row of the card `lead` leads.
pub fn draw(app: &App, lead: &str, ask: &Arc<Ask>, group: &Group, machine: &str) {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let quiet = c.muted_foreground;
    let key = format!("secret/{lead}/picker");
    let names: Vec<&str> = ask.saved_names.iter().map(String::as_str).collect();
    let searchable = names.len() > SEARCH_AFTER;
    let shown = matches(&names, &group.query.text);
    let pick = group
        .fields
        .get(&ask.id)
        .map_or_else(|| Field::fresh(ask).pick, |f| f.pick.clone());
    let row_key = |i: usize| format!("{key}/{i}");
    let search_key = format!("{key}/search");

    let choose = {
        let (lead, ask) = (lead.to_string(), ask.clone());
        move |app: &mut App, name: &str| {
            let g = app.part_mut::<State>().group(&lead);
            g.field(&ask).pick = name.into();
            g.picking = None;
        }
    };

    let search = searchable.then(|| {
        let (of, first, down) = (lead.to_string(), shown.first().map(|n| n.to_string()), row_key(0));
        let (choose, any) = (choose.clone(), !shown.is_empty());
        Input {
            placeholder: "Search secrets",
            lead: Some(&lucide::SEARCH),
            ..Input::new(search_key.clone(), "Search secrets", &group.query)
        }
        .build(
            look,
            |e| {
                e.autofocus()
                    .on_edit(move |app: &mut App| &mut app.part_mut::<State>().group(&of).query)
                    .on_input_key(move |_: &mut App, key: &KeyEvent, tx: &mut Tx| {
                        let walks = key.key == Key::Down && any;
                        if walks {
                            tx.focus(down.clone(), true);
                        }
                        walks
                    })
                    .on_submit(move |app: &mut App, _: &mut Tx| {
                        if let Some(first) = &first {
                            choose(app, first);
                        }
                    })
            },
            None,
        )
        .grow(0.0)
        .w_full()
    });

    let line = |(i, name): (usize, &&str)| {
        let on = pick == **name;
        let last = i + 1 == shown.len();
        let up = match i {
            0 => searchable.then(|| search_key.clone()),
            i => Some(row_key(i - 1)),
        };
        let down = (!last).then(|| row_key(i + 1));
        let (choose, picked) = (choose.clone(), name.to_string());
        let e = row()
            .key(row_key(i))
            .role("button")
            .focusable(true)
            .press_on_return()
            .label(*name)
            .h(ROW)
            .items_center()
            .gap(8.0)
            .px(8.0)
            .radius(radius::LG)
            .hover_fill(look.var("--accent"))
            .cursor(rune::Cursor::Pointer)
            .focus_highlight(look.var("--accent"))
            .child(icon(&hero::KEY, 14.0).color(quiet))
            .child(
                text(name.to_string())
                    .font(SM.mono())
                    .color(ink)
                    .truncate()
                    .grow(1.0)
                    .shrink(),
            )
            .children(on.then(|| icon(&lucide::CHECK, 16.0).color(ink)))
            .on_key(move |_: &mut App, key: &KeyEvent, tx: &mut Tx| {
                let to = match key.key {
                    Key::Up => &up,
                    Key::Down => &down,
                    _ => return false,
                };
                if let Some(to) = to {
                    tx.focus(to.clone(), true);
                }
                true
            })
            .on_press(move |app: &mut App, _: &mut Tx| choose(app, &picked));
        // Without a search the ticked row is where a keyboard wants to start.
        if on && !searchable { e.autofocus() } else { e }
    };
    let mut list = col()
        .key(format!("{key}/list"))
        .scroll(ScrollSpec::default())
        .mx(-8.0)
        .max_h(288.0);
    // Held at its full height while a search narrows it, or the centred dialog
    // jumps under the reader's typing.
    if searchable {
        list = list.h(names.len().min(ROWS_SHOWN) as f32 * ROW);
    }
    let list = if shown.is_empty() {
        let none = text("No saved secret matches.").font(type_::UI).color(quiet);
        list.child(row().px(8.0).py(6.0).child(none))
    } else {
        list.children(shown.iter().enumerate().map(line))
    };

    let said = format!("Saved on {machine}. The agent gets it as {}.", ask.name);
    let at = said.len() - ask.name.len() - 1;
    let described = text(said.clone())
        .font(type_::UI)
        .color(quiet)
        .wrap()
        .spans(vec![rune::Span::new(at, at + ask.name.len()).mono()]);
    let of = lead.to_string();
    app.float(|layer| {
        Dialog::new(&key, "Use a saved secret")
            .description(said)
            .description_el(described)
            .gap(12.0)
            .child(col().w_full().gap(12.0).children(search).child(list))
            .build(look, layer, move |app: &mut App, _: &mut Tx| {
                app.part_mut::<State>().group(&of).picking = None;
            });
    });
}

/// Opens it on `ask`.
pub fn open(app: &mut App, lead: &str, ask: &Ask) {
    let g = app.part_mut::<State>().group(lead);
    g.field(ask);
    g.picking = Some(ask.id.clone());
    g.query.clear();
}
