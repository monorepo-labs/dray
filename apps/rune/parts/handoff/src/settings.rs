//! The buttons behind the composer's top edge, in Settings' Composer tab
//! (`components/settings/HandoffSettings.tsx`): a picture of where they are,
//! then one list of built-ins and the reader's own, dragged into the row's order.

use std::collections::HashMap;

use rune::{Anim, Color, Cursor, El, Icon, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Button, FieldState, Input, Look, Size, Variant, focus_ring, input_box, shadows, switch};
use ui_base::theme::ScrollBar;
use ui_base::{App, new_id, radius, type_};
use ui_settings_rows::{ConfirmOrKeep, IconTile, Moved, RowReorder, Section, card, note, notes};

use crate::actions::{self, Builtin, Custom, Entry};
use crate::row;

/// Lucide's pointer with `fill-foreground`, which the generated outline can't be given.
static POINTER_FILLED: Icon = Icon::svg(
    "lucide-mouse-pointer2-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="none"><path d="M4.037 4.688a.495.495 0 0 1 .651-.651l16 6.5a.5.5 0 0 1-.063.947l-6.124 1.58a2 2 0 0 0-1.438 1.435l-1.579 6.126a.5.5 0 0 1-.947.063z"></path></svg>"##,
);

/// What the tab holds while it is up.
#[derive(Default)]
struct State {
    fields: HashMap<String, Fields>,
    /// One id, so one press leaves one question on screen.
    confirming: Option<String>,
}

/// The two fields of a button the reader added.
struct Fields {
    label: TextEdit,
    prompt: TextEdit,
}

impl Fields {
    fn of(c: &Custom) -> Fields {
        Fields {
            label: TextEdit::new(c.label.clone()),
            prompt: TextEdit::new(c.prompt.clone()),
        }
    }
}

fn state(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

/// A button's fields, made the first time either is typed in.
fn fields<'a>(app: &'a mut App, id: &str) -> Option<&'a mut Fields> {
    if !state(app).fields.contains_key(id) {
        let fresh = actions::config(app).iter().find_map(|e| match e {
            Entry::Custom(c) if c.id == id => Some(Fields::of(c)),
            _ => None,
        })?;
        state(app).fields.insert(id.into(), fresh);
    }
    state(app).fields.get_mut(id)
}

/// Keeps what was typed, a key at a time, so the picture and the row follow it.
fn typed(app: &mut App, id: &str) {
    let Some(f) = fields(app, id) else { return };
    let (label, prompt) = (f.label.text.clone(), f.prompt.text.clone());
    let mut config = actions::config(app);
    for entry in &mut config {
        if let Entry::Custom(c) = entry
            && c.id == id
        {
            (c.label, c.prompt) = (label.clone(), prompt.clone());
        }
    }
    actions::save(app, &config);
}

fn flip(app: &mut App, builtin: Builtin, tx: &mut Tx) {
    tx.instant();
    let mut config = actions::config(app);
    for entry in &mut config {
        if let Entry::Builtin(b, on) = entry
            && *b == builtin
        {
            *on = !*on;
        }
    }
    actions::save(app, &config);
}

fn add(app: &mut App, tx: &mut Tx) {
    tx.instant();
    let id = format!("custom-{}", new_id());
    let mut config = actions::config(app);
    config.push(Entry::Custom(Custom {
        id: id.clone(),
        ..Custom::default()
    }));
    actions::save(app, &config);
    state(app).confirming = None;
    tx.focus_when_shown(format!("{}/text", label_key(&id)), true);
}

fn remove(app: &mut App, id: &str, tx: &mut Tx) {
    tx.instant();
    let mut config = actions::config(app);
    config.retain(|e| e.id() != id);
    actions::save(app, &config);
    let s = state(app);
    s.confirming = None;
    s.fields.remove(id);
}

/// Swaps the bin for its question, or back.
fn ask(app: &mut App, id: Option<String>, tx: &mut Tx) {
    tx.instant();
    state(app).confirming = id;
}

fn label_key(id: &str) -> String {
    format!("handoff/label/{id}")
}

pub fn draw(app: &App) -> El {
    let look = app.look();
    let config = actions::config(app);
    let lines = [
        (
            &lucide::MOUSE_POINTER2,
            "They rise out of the composer's top edge on hover",
        ),
        (&lucide::ARROW_UP, "Each sends its prompt as if you had typed it"),
        (
            &lucide::INFO,
            "Commit shows with uncommitted changes, Create PR with work and no pull request, Run server in any open session",
        ),
    ];
    let buttons = Section::new("Buttons").child(card(look, [list(app, &config), add_row(look)]));
    col()
        .key("settings/handoff")
        .w_full()
        .gap(16.0)
        .child(card(look, [picture(look, &config)]).padding(16.0))
        .child(buttons.build(look))
        .child(notes(lines.map(|(glyph, words)| note(look, glyph, words))))
        .on_unmount(|app: &mut App, _: &mut Tx| *state(app) = State::default())
}

fn list(app: &App, config: &[Entry]) -> El {
    let look = app.look();
    let ids = config.iter().map(|e| e.id().to_string());
    let list = RowReorder::new(app, "handoff", ids, |app, moved: Moved, _| {
        let mut config = actions::config(app);
        if let Some(from) = config.iter().position(|e| e.id() == moved.key) {
            let entry = config.remove(from);
            config.insert(moved.to.min(config.len()), entry);
            actions::save(app, &config);
        }
    });
    let rows = list.shown().iter().enumerate().map(|(i, &at)| {
        let cells = match &config[at] {
            Entry::Builtin(b, on) => builtin_cells(look, &list, i, *b, *on),
            Entry::Custom(c) => custom_cells(app, &list, i, c),
        };
        list.row(look, i, cells)
    });
    list.list(look, rows)
}

/// The filled twins of the row's glyphs, for the tiles.
const fn tile(builtin: Builtin) -> &'static Icon {
    match builtin {
        Builtin::Commit => &dray::COMMIT,
        Builtin::Pr => &dray::PULL_REQUEST,
        Builtin::RunServer => &dray::PLAY,
    }
}

fn builtin_cells(look: &Look, list: &RowReorder, i: usize, builtin: Builtin, on: bool) -> Vec<El> {
    let c = &look.c;
    let name = builtin.label();
    let label = text(name)
        .font(type_::medium(type_::UI))
        .color(if on { c.foreground } else { c.muted_foreground })
        .truncate();
    // The label is the switch's too, and is still a place to pick the row up by.
    let label = row()
        .key("label")
        .grow(1.0)
        .min_w(0.0)
        .pl(4.0)
        .child(label)
        .on_press(move |app: &mut App, tx: &mut Tx| flip(app, builtin, tx))
        // Only the switch is a control, to Tab and to a screen reader.
        .focusable(false)
        .role("none");
    vec![
        list.grip(look, i, format!("Reorder {name}")),
        IconTile::new(tile(builtin)).dim(!on).build(look),
        list.drags(i, label),
        switch(look, &format!("handoff/on/{}", builtin.id()), name, on)
            .on_press(move |app: &mut App, tx: &mut Tx| flip(app, builtin, tx)),
    ]
}

fn custom_cells(app: &App, list: &RowReorder, i: usize, custom: &Custom) -> Vec<El> {
    let look = app.look();
    let held = app.part::<State>();
    let fresh;
    let fields = match held.and_then(|s| s.fields.get(&custom.id)) {
        Some(fields) => fields,
        None => {
            fresh = Fields::of(custom);
            &fresh
        }
    };
    let name = match custom.name() {
        name if name.is_empty() => "button".to_string(),
        name => name,
    };
    // What the button will be called while its label is empty.
    let called = match actions::label_from(&custom.prompt) {
        words if words.is_empty() => "Commit and push".to_string(),
        words => words,
    };
    let (edited, wrote) = (custom.id.clone(), custom.id.clone());
    let label = Input::new(label_key(&custom.id), &fields.label, called)
        .name("Label")
        .font(type_::UI)
        .build(look, |field| {
            field
                .on_edit_opt(move |app: &mut App| self::fields(app, &edited).map(|f| &mut f.label))
                .on_input_change(move |app: &mut App, _: &mut Tx| typed(app, &wrote))
        })
        .w(160.0)
        .ml(4.0)
        .shrink_by(0.0);
    let asking = held.is_some_and(|s| s.confirming.as_ref() == Some(&custom.id));
    let end = if asking {
        let gone = custom.id.clone();
        ConfirmOrKeep::new(
            format!("handoff/ask/{}", custom.id),
            format!("Remove {name}"),
            format!("Keep {name}"),
        )
        .build(
            look,
            move |app, tx| remove(app, &gone, tx),
            |app, tx| ask(app, None, tx),
        )
    } else {
        let asked = custom.id.clone();
        Button::new(format!("handoff/remove/{}", custom.id))
            .name(format!("Remove {name}"))
            .icon(&lucide::TRASH2)
            .icon_size(14.0)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .muted()
            .build(look)
            .on_press(move |app: &mut App, tx: &mut Tx| ask(app, Some(asked.clone()), tx))
    };
    let words = row()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(4.0)
        .child(prompt_field(look, &custom.id, &fields.prompt))
        .child(end.shrink_by(0.0));
    vec![
        list.grip(look, i, format!("Reorder {name}")),
        IconTile::new(&dray::PROMPT).build(look),
        label,
        words,
    ]
}

/// More than one line, since a pasted checklist must keep its breaks. It grows
/// with its text, and stops where one long prompt would push the list away.
fn prompt_field(look: &Look, id: &str, edit: &TextEdit) -> El {
    let c = &look.c;
    let (edited, wrote) = (id.to_string(), id.to_string());
    let field = text_input(edit, type_::UI)
        .key(format!("handoff/prompt/{id}/text"))
        .color(c.foreground)
        .placeholder("commit your changes and push them", c.muted_foreground)
        .label("Prompt")
        .w_full()
        .px(10.0)
        .py(6.0)
        .return_inserts_newline(true)
        .no_focus_ring()
        .on_edit_opt(move |app: &mut App| fields(app, &edited).map(|f| &mut f.prompt))
        .on_input_change(move |app: &mut App, _: &mut Tx| typed(app, &wrote));
    let scroll = col()
        .key("scroll")
        .w_full()
        .max_h(128.0 - 2.0)
        .scroll(ScrollSpec::default())
        .child(field)
        .scroll_bar_styled(look.scroll_bar());
    let state = FieldState {
        focused: edit.focused,
        ..FieldState::default()
    };
    input_box(look, &format!("handoff/prompt/{id}"), state, scroll)
        .h_fit()
        .min_h(32.0)
        .padding(1.0)
        .grow(1.0)
        .min_w(0.0)
}

fn add_row(look: &Look) -> El {
    let c = &look.c;
    let plus = icon(&lucide::PLUS, 16.0)
        .color(c.muted_foreground)
        .group_color(c.foreground);
    let words = text("Add button")
        .font(type_::UI)
        .color(c.muted_foreground)
        .group_color(c.foreground);
    let e = row()
        .key("handoff/add")
        .role("button")
        .label("Add button")
        .w_full()
        .min_h(48.0)
        .padding(8.0)
        .gap(8.0)
        .items_center()
        .cursor(Cursor::Pointer)
        .hover_group_pointer()
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .hover_fill(c.veil_raised)
        .child(el().w(16.0).shrink_by(0.0))
        .child(row().size(32.0, 32.0).shrink_by(0.0).center().child(plus))
        .child(row().pl(4.0).child(words))
        .on_press(add);
    focus_ring(look, e)
}

/// The composer with its row risen out of the top edge and a pointer on it,
/// since "the composer's top edge" says little until it is seen. From the
/// reader's own row, so a switch or a move shows here as it is made.
fn picture(look: &Look, config: &[Entry]) -> El {
    let c = &look.c;
    let shown = config.iter().filter_map(|entry| match entry {
        Entry::Builtin(b, on) => on.then(|| (entry.id(), Some(*b), b.label().to_string())),
        Entry::Custom(custom) => Some((entry.id(), None, custom.name())).filter(|(.., name)| !name.is_empty()),
    });
    let mut buttons: Vec<El> = shown
        .map(|(id, builtin, label)| {
            row::button(look, format!("handoff/picture/{id}"), builtin, label)
                .build(look)
                .shrink_by(0.0)
        })
        .collect();
    if !buttons.is_empty() {
        let at = |glyph: &'static Icon, ink: Color| icon(glyph, 16.0).color(ink).absolute(0.0, 0.0);
        let pointer = el()
            .key("pointer")
            .absolute(64.0, 16.0)
            .size(16.0, 16.0)
            .child(at(&POINTER_FILLED, c.foreground))
            .child(at(&lucide::MOUSE_POINTER2, c.background).icon_stroke_scale(0.75));
        buttons.push(pointer);
    }
    let risen = row()
        .key("risen")
        .w_full()
        .h(28.0)
        .gap(4.0)
        .px(12.0)
        .clip_soft(0.0)
        .children(buttons);
    let send = row()
        .size(28.0, 28.0)
        .center()
        .radius(14.0)
        .fill(c.primary)
        .child(icon(&lucide::ARROW_UP, 16.0).color(look.var("--primary-foreground")));
    let bar = row()
        .w_full()
        .h(44.0)
        .items_center()
        .justify_between()
        .radius(radius::XXL)
        .border(1.0, c.input)
        .fill(c.composer)
        // The paddings and the border, which Rune draws over them.
        .pl(17.0)
        .pr(9.0)
        .child(text("Ask anything").font(type_::UI).color(c.muted_foreground))
        .child(send);
    col()
        .key("handoff/picture")
        .w_full()
        .gap(4.0)
        .child(risen)
        .child(shadows(bar, look.shadow("--shadow-surface")))
        .inert()
        .a11y_hidden()
}
