//! `VaultMenu.tsx`: every saved secret a card can take, with a search.
//! Picking one only changes what the card would send.

use std::sync::Arc;

use rune::{Cursor, El, Key, KeyEvent, Side, Tx, el, icon, row, text, text_input};
use ui_base::icons::{hero, lucide};
use ui_base::kit::{At, Button, Entry, Item, Menu, Size, Variant, menu_trigger};
use ui_base::{App, radius, type_};
use ui_vault::machine_label;

use crate::ask::Ask;
use crate::bits::{PipeIf, SM, saved_pick, state};
use crate::machines;
use crate::names::{matches, split_likely};
use crate::single::{Read, choose, trigger_glyphs};
use crate::state::{Choice, State, VaultRow};

fn menu_id(ask: &Ask) -> String {
    format!("secret/{}/vault", ask.id)
}

/// The trigger `b`, keyed `key`, of the menu `id`, unless it can't be used now.
pub fn drops(b: El, id: String, key: String, disabled: bool) -> El {
    if disabled {
        return b;
    }
    menu_trigger(b.focusable(true), move |app: &mut App, _: &mut Tx| {
        app.part_mut::<State>().query.clear();
        app.open_menu(id.clone(), At::Key(key.clone(), Side::Bottom));
    })
}

/// Closes whatever menu the card of `asks` left open as it went, or it would
/// be up again the next time the card is.
pub fn shut(app: &mut App, asks: &[Arc<Ask>]) {
    let of = |id: &str| asks.iter().any(|a| id.starts_with(&format!("secret/{}/", a.id)));
    if app.menu.as_ref().is_some_and(|m| of(&m.id)) {
        close(app);
    }
}

/// The split button's ⌄: the menu from under it and over the card.
pub fn split_trigger(app: &App, ask: &Arc<Ask>, read: &Read, disabled: bool, key: &str) -> El {
    let look = app.look();
    let key = format!("{key}/another");
    let id = menu_id(ask);
    let ink = look.c.button_primary_foreground;
    if app.menu(&id).is_some() {
        draw(app, ask, read, key.clone(), key.clone(), 4.0, true);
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
    drops(b, id, key, disabled)
}

/// The saved one a locked card names, over its passphrase: a menu where there
/// is another to pick.
pub fn pick_trigger(app: &App, ask: &Arc<Ask>, read: &Read, disabled: bool, key: &str) -> El {
    let (key, id) = (format!("{key}/pick"), menu_id(ask));
    let many = read.rows.len() > 1;
    let shape = saved_pick(app.look(), key.clone(), &read.pick, many);
    if !many {
        return shape.disabled(true);
    }
    let open = app.menu(&id).is_some();
    if open {
        draw(app, ask, read, key.clone(), key.clone(), 4.0, false);
    }
    let shape = shape.expanded(open).pipe_if(!disabled, |e| e.cursor(Cursor::Pointer));
    drops(shape.disabled(disabled), id, key, disabled)
}

/// The key and ⌄ inside the paste field. The menu drops from the field itself:
/// its right edge, just under it.
pub fn field_trigger(app: &App, ask: &Arc<Ask>, read: &Read, disabled: bool, key: &str) -> El {
    let look = app.look();
    let trigger = format!("{key}/saved");
    let id = menu_id(ask);
    let open = app.menu(&id).is_some();
    if open {
        draw(app, ask, read, format!("{key}/field"), trigger.clone(), 5.0, true);
    }
    let b = Button::new(&trigger)
        .name("Use a saved secret")
        .size(Size::Xs)
        .variant(Variant::Ghost)
        .trailing(trigger_glyphs(look, open))
        .menu_open(open)
        .disabled(disabled)
        .build(look)
        .px(7.0);
    drops(b, id, trigger, disabled).pin(None, Some(4.0), Some(4.0), None)
}

fn draw(app: &App, ask: &Arc<Ask>, read: &Read, anchor: String, trigger: String, gap: f32, end: bool) {
    let look = app.look();
    let quiet = look.c.muted_foreground;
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

    let line = |r: &VaultRow| {
        let current = matches!(&read.choice, Choice::Row(at) if at == r);
        let drawn = secret_row(app, r, current);
        if r.locked {
            let key = format!("{id}/{}:{}", r.server.as_deref().unwrap_or_default(), r.name);
            return off(drawn.key(key), "menuitem", &r.name);
        }
        let (of, picked) = (ask.clone(), r.clone());
        Item::new(&r.name)
            .drawn(drawn)
            .corner(radius::LG)
            .lit(st.in_search && first.as_ref() == Some(r))
            .on_select(move |app: &mut App, tx: &mut Tx| choose(app, &of, picked.clone(), tx))
            .into()
    };
    let gap_of = |h: f32| Entry::El(el().h(h));
    let mut rows: Vec<Entry<App>> = Vec::new();
    if !likely.is_empty() {
        let label = text("Likely").font(type_::XS).color(quiet);
        rows.push(Entry::El(label.ml(8.0).mt(4.0).mb(4.0)));
        rows.extend(likely.iter().map(line));
    }
    if !rest.is_empty() {
        rows.push(gap_of(if likely.is_empty() { 4.0 } else { 8.0 }));
        rows.extend(rest.iter().map(line));
    }
    if first.is_none() && likely.is_empty() && rest.is_empty() {
        let none = text("No saved secret matches.").font(type_::UI).color(quiet);
        rows.push(Entry::El(none.ml(8.0).mt(10.0).mb(6.0)));
    }
    // The search is the menu's own first.
    let first_row = rows
        .iter()
        .position(|e| matches!(e, Entry::Item(_)))
        .map(|i| format!("{id}/{}", i + 1));
    let search = search(app, ask, read.rows.len(), first, first_row);
    rows.insert(0, Entry::El(search));

    let menu = Menu::new(&id, At::Key(anchor, Side::Bottom), rows)
        .width(320.0)
        .max_height(416.0)
        .gap(gap)
        .first(format!("{id}/search"))
        .returns_to(trigger);
    let menu = if end { menu.align_end() } else { menu };
    app.float(|layer| menu.build(look, layer, |app: &mut App, _: &mut Tx| close(app)));
}

/// The search over the rows. Return takes `first`; Down goes to its row.
fn search(app: &App, ask: &Arc<Ask>, saved: usize, first: Option<VaultRow>, first_row: Option<String>) -> El {
    let look = app.look();
    let quiet = look.c.muted_foreground;
    let of = ask.clone();
    let field = text_input(&state(app).query, SM)
        .key(format!("{}/search", menu_id(ask)))
        .single_line()
        .spellcheck(false)
        .placeholder(format!("Search {saved} saved"), quiet)
        .label("Search saved secrets")
        .color(look.c.foreground)
        .no_focus_ring()
        .grow(1.0)
        .on_edit(|app: &mut App| &mut app.part_mut::<State>().query)
        .on_focus_change(|app: &mut App, on, _: &mut Tx| app.part_mut::<State>().in_search = on)
        .on_input_key(move |_: &mut App, key: &KeyEvent, tx: &mut Tx| {
            if let (Key::Down, Some(row)) = (&key.key, &first_row) {
                tx.focus(row.clone(), true);
            }
            // The menu would take these for its rows.
            matches!(key.key, Key::Down | Key::Up)
        })
        .on_submit(move |app: &mut App, tx: &mut Tx| {
            if let Some(first) = &first {
                close(app);
                choose(app, &of, first.clone(), tx);
            }
        });
    row()
        .h(32.0)
        .items_center()
        .gap(8.0)
        .px(8.0)
        .child(icon(&lucide::SEARCH, 14.0).color(quiet))
        .child(field)
}

/// One saved secret, its machine at the end where that is another one.
fn secret_row(app: &App, r: &VaultRow, current: bool) -> El {
    let look = app.look();
    let quiet = look.c.muted_foreground;
    let ink = look.var("--popover-foreground");
    let lit = look.var("--accent-foreground");
    let on = r.server.as_deref().map(|server| {
        let mark = if r.locked {
            icon(&hero::LOCK_CLOSED, 12.0).label("Vault locked")
        } else {
            icon(machines::mark(app, server), 14.0)
        };
        let name = text(machine_label(app, server)).font(type_::UI);
        row()
            .items_center()
            .gap(4.0)
            .child(mark.color(quiet).group_color(lit))
            .child(name.color(quiet).group_color(lit))
    });
    let name = text(r.name.clone())
        .font(SM.mono())
        .color(if r.locked { quiet } else { ink })
        .group_color(lit)
        .truncate()
        .grow(1.0)
        .shrink();
    row()
        .h(32.0)
        .w_full()
        .items_center()
        .gap(8.0)
        .px(8.0)
        .child(icon(&hero::KEY, 14.0).color(quiet).group_color(lit))
        .child(name)
        .children(on)
        .children(current.then(|| icon(&lucide::CHECK, 16.0).color(ink).group_color(lit)))
}

/// A row on a locked machine: in the list, in full ink, and not to be picked.
fn off(drawn: El, role: &'static str, name: &str) -> Entry<App> {
    Entry::El(drawn.role(role).label(name).disabled(true))
}

fn close(app: &mut App) {
    app.menu = None;
    app.part_mut::<State>().query.clear();
}

/// The menu that picks one of a few machines, from under its trigger, whose key is its own.
pub fn machine_menu(app: &App, key: &str, rows: Vec<Entry<App>>) {
    let menu = Menu::new(format!("{key}/menu"), At::Key(key.into(), Side::Bottom), rows).min_width(224.0);
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _: &mut Tx| app.menu = None));
}

/// A machine to pick, ticked where it is the pick. One whose vault is locked
/// can't seal: it says so with a lock instead.
pub fn machine_row(
    app: &App,
    mark: (&'static rune::Icon, f32),
    name: &str,
    picked: bool,
    locked: bool,
    tail: Option<El>,
    pick: impl Fn(&mut App) + 'static,
) -> Entry<App> {
    let look = app.look();
    let ink = look.var("--popover-foreground");
    let mark = icon(mark.0, mark.1).color(ink);
    if !locked {
        let item = Item::new(name)
            // The 2 past the menu's own gap.
            .lead(row().pr(2.0).child(mark.group_color(look.var("--accent-foreground"))))
            .checked(picked)
            .truncate()
            .on_select(move |app: &mut App, _: &mut Tx| pick(app));
        return match tail {
            Some(tail) => item.trail(tail.ml(2.0)).into(),
            None => item.into(),
        };
    }
    let quiet = look.c.muted_foreground;
    let lock = icon(&hero::LOCK_CLOSED, 14.0).color(quiet).label("Vault locked");
    let said = text(name.to_string()).font(SM).color(quiet).truncate().shrink();
    let drawn = row()
        .items_center()
        .gap(8.0)
        .py(4.0)
        .pl(6.0)
        .pr(32.0)
        .child(mark)
        .child(said)
        .child(lock.pin(None, Some(7.0), Some(8.0), None));
    off(drawn.checked(picked), "menuitemradio", name)
}
