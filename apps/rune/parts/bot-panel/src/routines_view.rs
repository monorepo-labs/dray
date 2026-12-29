//! A bot's routines, and one of them opened to read and edit (`RoutinesSection.tsx`).

use rune::{Cursor, El, PointerPress, Tx, col, icon, row, text, text_input};
use ui_base::dray_core::routines::Routine;
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Item, Menu, Size, Variant, focus_ring, input, switch};
use ui_base::{App, fade, radius, type_};

use crate::routines::{next_run, schedule};
use crate::state::{self, State};
use crate::{doc, error};

pub fn section(app: &App, session: &str) -> Option<El> {
    let state = state::of(app, session)?;
    if state.routines.is_empty() {
        return None;
    }
    let look = app.look();
    let title = text("Routines").font(type_::UI).color(look.c.muted_foreground);
    let cards = state.ranked().into_iter().map(|r| card(app, r));
    Some(
        col()
            .key("routines")
            .child(col().px(12.0).pt(16.0).pb(8.0).child(title))
            .children(
                state
                    .routines_error
                    .as_ref()
                    .map(|e| col().key("error").px(12.0).pb(8.0).child(error(look, e))),
            )
            .child(col().key("cards").gap(4.0).px(8.0).pb(12.0).children(cards)),
    )
}

/// "Every 2h · Next in 34m".
fn when(app: &App, routine: &Routine) -> String {
    format!("{} · {}", schedule(routine), next_run(routine, app.now))
}

fn card(app: &App, routine: &Routine) -> El {
    let look = app.look();
    let c = &look.c;
    let paused = routine.paused;
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(routine.name.clone())
                .font(type_::UI)
                .color(c.foreground)
                .truncate(),
        )
        .child(
            text(when(app, routine))
                .font(type_::UI)
                .color(fade(c.foreground, 0.6))
                .truncate(),
        );
    let name = format!("Turn {} {}", if paused { "on" } else { "off" }, routine.name);
    let id = routine.id.clone();
    let on = switch(look, &format!("routine/{id}/on"), &name, !paused)
        .on_press(move |app: &mut App| state::pause(app, &id, !paused));
    let (open, about) = (routine.id.clone(), routine.id.clone());
    let e = row()
        .key(format!("routine/{open}"))
        .role("button")
        .label(format!("Open {}", routine.name))
        .gap(12.0)
        .px(12.0)
        .py(10.0)
        .items_center()
        .radius(radius::XL)
        .border(0.5, c.border)
        .border_layout()
        .cursor(Cursor::Pointer)
        .fill(if look.dark { c.card } else { rune::Color::TRANSPARENT })
        .hover_fill(fade(look.var("--accent"), 0.5))
        // Drawn the same on or off: the switch alone says which.
        .child(icon(&lucide::CLOCK, 16.0).color(c.muted_foreground))
        .child(words)
        .child(on);
    focus_ring(look, e)
        .on_press(move |app: &mut App| state::open_routine(app, Some(&open)))
        .on_secondary_press(move |app: &mut App, at: PointerPress, _: &mut Tx| {
            app.open_menu(menu_id(&about), At::Point(at.x, at.y));
        })
}

/// Names a routine's menu.
pub fn menu_id(routine: &str) -> String {
    format!("routine/menu/{routine}")
}

pub fn float(app: &App) {
    let Some(open) = app.menu.as_ref() else { return };
    let Some(id) = open.id.strip_prefix("routine/menu/") else {
        return;
    };
    let id = id.to_string();
    let delete = Item::new("Delete routine")
        .danger_ink()
        .on_select(move |app: &mut App, _: &mut Tx| state::delete(app, &id));
    let menu = Menu::new(open.id.clone(), open.at.clone(), vec![delete.into()])
        .width(176.0)
        .ui_text();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

/// The open routine, over the whole tab.
pub fn details(app: &App, session: &str) -> Option<El> {
    let state = state::of(app, session)?;
    let (routine, d) = (state.open_routine()?, state.details.as_ref()?);
    let look = app.look();
    let c = &look.c;
    let label = |s: &str| text(s).font(type_::UI).color(c.muted_foreground);
    let part = |name: &str, body: El| col().gap(6.0).child(label(name)).child(body);
    // A `<label>`: a press on it lands in its field.
    let labelled = |name: &str, field: &'static str, body: El| {
        let label = row()
            .key(format!("{field}/label"))
            .self_start()
            .child(label(name))
            .cursor(Cursor::Default)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(field, false));
        col().gap(6.0).child(label).child(body)
    };
    let (name, prompt) = (d.name.edit.text.trim(), d.prompt.edit.text.trim());
    // Both sides trimmed: a bot can write a prompt that ends in a space.
    let changed = name != routine.name.trim() || prompt != routine.prompt.trim();
    let valid = !name.is_empty() && !prompt.is_empty();

    let bar = row()
        .px(8.0)
        .pt(10.0)
        .pb(4.0)
        .gap(4.0)
        .items_center()
        .child(doc::back(app, "routine/back").on_press(|app: &mut App| state::open_routine(app, None)))
        .child(label("Routines"));
    let name = input(look, "routine/name", &d.name.edit, "", |field| {
        field
            .font(type_::UI)
            .label("Name")
            .on_edit_opt(|app: &mut App| app.part_mut::<State>().details.as_mut().map(|d| &mut d.name.edit))
    });
    let mut buttons = row().gap(8.0).child(
        Button::new("routine/save")
            .label("Save changes")
            .size(Size::Sm)
            .disabled(!changed || !valid || d.saving)
            .build(look)
            .on_press(|app: &mut App| state::save(app)),
    );
    if changed {
        buttons = buttons.child(
            Button::new("routine/discard")
                .label("Discard")
                .variant(Variant::Ghost)
                .size(Size::Sm)
                .disabled(d.saving)
                .build(look)
                .on_press(|app: &mut App| state::discard(app.part_mut::<State>())),
        );
    }
    let body = col()
        .gap(16.0)
        .px(12.0)
        .pt(8.0)
        .pb(12.0)
        .child(labelled("Name", "routine/name/text", name))
        .child(labelled("Instructions", "routine/prompt/text", prompt_field(app, d)))
        .child(part(
            "Schedule",
            text(when(app, routine)).font(type_::UI).color(c.foreground).wrap(),
        ))
        .children(state.routines_error.as_ref().map(|e| error(look, e).key("error")))
        .child(buttons.key("buttons"));
    let page = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(app.nav.panel_foot)
        .child(bar)
        .child(body);
    Some(app.scrolls(format!("routine/details/{}", d.id), 0.0, page))
}

/// Grows with its text up to most of the window, since a routine's prompt is
/// usually a paragraph or a checklist.
fn prompt_field(app: &App, d: &state::Details) -> El {
    let look = app.look();
    let c = &look.c;
    let field = text_input(&d.prompt.edit, type_::UI)
        .key("routine/prompt/text")
        .color(c.foreground)
        .label("Instructions")
        .w_full()
        // On the text, not the box, so a press anywhere inside lands in it.
        .min_h(112.0 - 2.0)
        .px(10.0)
        .py(6.0)
        .wrap_anywhere()
        .return_inserts_newline(true)
        .no_focus_ring()
        .on_edit_opt(|app: &mut App| app.part_mut::<State>().details.as_mut().map(|d| &mut d.prompt.edit));
    let scroll = col()
        .min_h(112.0 - 2.0)
        .max_h(app.window.get().size.1 * 0.6 - 2.0)
        .child(field);
    let scroll = app.scrolls("routine/prompt/scroll", 0.0, scroll);
    col()
        .key("routine/prompt")
        .padding(1.0)
        .radius(radius::LG)
        .border(1.0, if d.prompt.edit.focused { c.ring } else { c.input })
        .fill(if look.dark {
            fade(c.input, 0.3)
        } else {
            rune::Color::TRANSPARENT
        })
        .focus_within_ring(3.0, 0.0, fade(c.ring, 0.5))
        .child(scroll)
}
