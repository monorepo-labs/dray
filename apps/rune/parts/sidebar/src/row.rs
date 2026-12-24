//! One session's row.

use rune::{El, Tx, el, row, text};
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Size, Variant};
use ui_base::store::order::Row;
use ui_base::store::time::{relative, same_day};
use ui_base::{Action, App, faces, fade, json, mix, radius, type_};

use crate::{State, menu, pressable, state};

const RAIL_X: f32 = 12.0;
const RAIL_STEP: f32 = 12.0;
const ELBOW: f32 = 10.0;

pub fn session(app: &App, r: &Row, settled: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let item = r.item;
    let id = item.session_id.clone();
    let status = app.store.status(item);
    let live = !settled && status == SessionStatus::InProgress;
    let active = app.nav.main() == ui_base::Page::Task && app.nav.session.as_ref() == Some(&id);
    let open = app.menu(&menu::id(&id)).is_some();
    let lit = open || state(app).hovered.as_ref() == Some(&id);
    let ink = if active { c.foreground } else { fade(c.foreground, 0.8) };

    let mark = if settled {
        None
    } else if app.store.asking(&id) {
        Some((c.accent_command, "Waiting for you"))
    } else {
        (status == SessionStatus::Completed).then_some((c.accent_add, "Unread"))
    };
    // Kept when empty, so a title never shifts as its mark comes and goes.
    let slot = row()
        .w(8.0)
        .h_full()
        .items_center()
        .children(mark.map(|(ink, name)| el().size(2.0, 6.0).radius(1.0).fill(ink).role("img").label(name)));

    let title = text(item.title.clone()).font(type_::UI).color(ink).truncate();
    let mut words = row().grow(1.0).min_w(0.0).items_center().child(title);
    if lit {
        // The title goes under the buttons without being cut by them.
        words = words.clip_fade_x_linear(0.0, if live { 64.0 } else { 40.0 });
    }

    let mut trail = row().shrink().h_full().items_center().pl(8.0).pr(6.0);
    trail = if live {
        trail.child(faces::Orb::new(faces::OrbState::Working).label("Working").el(look))
    } else if lit {
        trail
    } else {
        let when = relative(&item.modified, app.now);
        trail.child(text(when).font(type_::UI).color(c.muted_foreground))
    };

    let faded = if item.aside {
        0.3
    } else if settled && !same_day(&item.modified, app.now) {
        0.5
    } else {
        1.0
    };
    let hover = look.sidebar_selected();
    let mut e = row()
        .key(row_key(&id))
        .role("button")
        .label(item.title.clone())
        .min_h(28.0)
        .w_full()
        .items_center()
        .radius(radius::MD)
        .cursor(rune::Cursor::Pointer)
        .pl(r.depth as f32 * RAIL_STEP)
        .fill(if active {
            hover
        } else if open {
            fade(hover, 0.5)
        } else {
            rune::Color::TRANSPARENT
        })
        .children(rails(app, r))
        .child(slot)
        .child(words)
        .child(trail);
    if !active {
        e = e.hover_fill(fade(hover, 0.5));
    }
    if lit {
        e = e.child(buttons(app, &id, settled, live));
    }
    if faded < 1.0 && !lit && !active {
        e = e.layer_opacity(faded);
    }
    let (press, enter, point) = (id.clone(), id.clone(), id);
    pressable(app, e)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Open(press.clone()), tx))
        .on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
            let hovered = &mut app.part_mut::<State>().hovered;
            if on {
                *hovered = Some(enter.clone());
            } else if hovered.as_ref() == Some(&enter) {
                *hovered = None;
            }
        })
        .on_secondary_press(move |app: &mut App, at: rune::PointerPress, _: &mut Tx| {
            menu::open(app, &point, At::Point(at.x, at.y));
        })
}

pub fn row_key(id: &str) -> String {
    format!("row/{id}")
}

/// More, and Settle or its undoing. Never while it works: there is nothing to settle.
fn buttons(app: &App, id: &str, settled: bool, live: bool) -> El {
    let look = app.look();
    let button = |what: &str, name: &str, icon| {
        Button::new(format!("row/{id}/{what}"))
            .name(name)
            .icon(icon)
            .icon_size(14.0)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .muted()
            .build(look)
            .help(name)
            .help_delay(0.6)
    };
    let more_key = format!("row/{id}/more");
    let about = id.to_string();
    let more = button("more", "More", &lucide::ELLIPSIS).on_press(move |app: &mut App| {
        menu::open(app, &about, At::Key(more_key.clone(), rune::Side::Bottom));
    });
    let settle = (!live).then(|| {
        let (name, glyph) = if settled {
            ("Unsettle", &lucide::UNDO2)
        } else {
            ("Settle", &lucide::CHECK)
        };
        let id = id.to_string();
        button("settle", name, glyph).on_press(move |app: &mut App| {
            app.send("set_session_flags", json!({ "sessionId": id, "archived": !settled }));
        })
    });
    let right = if live { 26.0 } else { 2.0 };
    row()
        .gap(2.0)
        .child(more)
        .children(settle)
        .pin(None, Some(2.0), Some(right), None)
}

/// The lines that tie a spawned task to what spawned it.
fn rails(app: &App, r: &Row) -> Vec<El> {
    let c = &app.look().c;
    // Opaque, or two lines crossing would brighten where they meet.
    let ink = mix(c.foreground, 0.16, app.look().backdrop());
    let line = |x: f32, top: f32, w: f32, h: f32| el().absolute(x, top).size(w, h).fill(ink);
    let mut out = Vec::new();
    for (level, carries_on) in r.guides.iter().enumerate() {
        let x = RAIL_X + level as f32 * RAIL_STEP;
        let own = level + 1 == r.guides.len();
        if *carries_on {
            // One past the row, over the 1px gap to the next.
            out.push(line(x, -1.0, 1.0, 30.0));
        } else if own {
            out.push(line(x, -1.0, 1.0, 15.0));
        }
        if own {
            out.push(line(x, 14.0, ELBOW / 2.0, 1.0));
        }
    }
    if r.opens {
        out.push(line(RAIL_X + r.depth as f32 * RAIL_STEP, 22.0, 1.0, 7.0));
    }
    out
}
