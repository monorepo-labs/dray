//! Settings' Browser tab: whether each task gets a profile of its own, and the
//! named ones any task's browser can switch to. A task's own is never listed;
//! it lives and goes with the task.

use rune::{El, Side, TextEdit, Tx, col, el, icon, row, text};
use serde_json::{Value, json};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Entry, Item, Menu, Size, Variant, input, switch};
use ui_base::theme::Theme;
use ui_base::{App, error_text, radius, type_};

use crate::marks;
use crate::web::{Profile, Profiles, SHARED, Web};

/// The menu a new profile picks what it copies from.
pub const COPY_FROM: &str = "profiles/copy-from";
const FIELD: &str = "profiles/name";

/// One name at a time, and one delete asked about.
#[derive(Default)]
pub struct Naming {
    /// Empty for a new profile, else the one being renamed.
    pub of: Option<String>,
    pub edit: TextEdit,
    /// What a new one starts from: a profile's id, or empty.
    pub from: String,
    /// A copy takes a moment, and the field stays up until it lands.
    creating: bool,
    pub error: Option<String>,
    pub confirming: Option<String>,
}

fn naming(app: &mut App) -> &mut Naming {
    app.part_mut::<Naming>()
}

fn begin(app: &mut App, of: &str, name: &str, tx: &mut Tx) {
    let n = naming(app);
    let creating = n.creating;
    let mut edit = TextEdit::new(name);
    edit.set_caret(name.len());
    *n = Naming {
        of: Some(of.into()),
        edit,
        creating,
        ..Default::default()
    };
    tx.focus_when_shown(format!("{FIELD}/text"), false);
}

fn leave(app: &mut App) {
    let n = naming(app);
    (n.of, n.error) = (None, None);
}

fn commit(app: &mut App) {
    let n = naming(app);
    let Some(of) = n.of.clone() else { return };
    let (name, from) = (n.edit.text.trim().to_string(), n.from.clone());
    let same = profiles(app).is_some_and(|p| p.profiles.iter().any(|p| p.id == of && p.name == name));
    if name.is_empty() || same {
        naming(app).of = None;
        return;
    }
    if std::mem::replace(&mut naming(app).creating, true) {
        return;
    }
    let (cmd, args) = if of.is_empty() {
        let from = if from.is_empty() { Value::Null } else { from.into() };
        ("browser_profile_create", json!({ "name": name, "from": from }))
    } else {
        ("browser_profile_rename", json!({ "id": of, "name": name }))
    };
    app.call(cmd, args, |app, reply, _| {
        naming(app).creating = false;
        match reply {
            Ok(_) => leave(app),
            // Held open on a refusal, a taken name, so the typing is not lost.
            Err(e) => naming(app).error = Some(error_text(&e)),
        }
    });
}

fn profiles(app: &App) -> Option<&Profiles> {
    app.part::<Web>()?.profiles.as_ref()
}

fn quietly(app: &mut App, cmd: &'static str, args: Value) {
    app.call(cmd, args, move |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("{cmd}: {}", error_text(&e));
        }
    });
}

/// Draws nothing without the browser, where the read of its profiles fails.
pub fn tab(app: &App) -> El {
    let Some(state) = profiles(app) else { return el() };
    let look = app.look();
    let none = Naming::default();
    let n = app.part::<Naming>().unwrap_or(&none);
    let on = state.per_task;
    let per_task = row()
        .min_h(48.0)
        .padding(8.0)
        .gap(12.0)
        .items_center()
        .child(tile(look, icon(&dray::GLOBE, 16.0).color(look.c.foreground)))
        .child(name(look, "New fresh profile per task").grow(1.0))
        .child(
            switch(look, "profiles/per-task", "New fresh profile per task", on)
                .on_press(move |app: &mut App| quietly(app, "browser_profile_per_task", json!({ "on": !on }))),
        );
    let add = Button::new("profiles/new")
        .label("New profile")
        .icon(&lucide::PLUS)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .muted()
        .build(look)
        .pl(8.0)
        .on_press(|app: &mut App, tx: &mut Tx| begin(app, "", "", tx));
    let heading = row()
        .h(32.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(
            text("Profiles")
                .font(type_::medium(type_::UI))
                .color(look.c.muted_foreground)
                .grow(1.0),
        )
        .child(add);
    let new = (n.of.as_deref() == Some("")).then(|| row().padding(8.0).child(field(app, look, n, state)));
    let rows = state.profiles.iter().map(|p| {
        let tile = tile(look, marks::profile(&p.id, 20.0, look.c.foreground));
        let line = row()
            .key(format!("profiles/{}", p.id))
            .padding(8.0)
            .gap(8.0)
            .items_center()
            .child(tile);
        if n.of.as_deref() == Some(p.id.as_str()) {
            return line.child(field(app, look, n, state));
        }
        let end = if n.confirming.as_ref() == Some(&p.id) {
            confirm(look, p)
        } else {
            edit(look, p)
        };
        line.min_h(48.0).child(name(look, &p.name).pl(4.0).grow(1.0)).child(end)
    });
    let rows = card(look, new.into_iter().chain(rows).collect());
    // Settings lays a tab out with its own gap between sections.
    col()
        .gap(24.0)
        .child(card(look, vec![per_task]))
        .child(col().gap(4.0).child(heading).child(rows))
}

/// The filled card, no border, its rows split by the page's own tone.
fn card(look: &Theme, rows: Vec<El>) -> El {
    let own = |name: &str, usual| match look.var(name) {
        c if c.a > 0.0 => c,
        _ => usual,
    };
    let line = own("--settings-card-divide", look.c.background);
    let rows = rows.into_iter().enumerate().map(|(i, r)| match i {
        0 => r,
        _ => r.border_sides([1.0, 0.0, 0.0, 0.0], line).border_layout(),
    });
    col()
        .radius(radius::XL)
        .fill(own("--settings-card", look.c.card))
        .children(rows)
}

fn tile(look: &Theme, mark: El) -> El {
    row()
        .size(32.0, 32.0)
        .center()
        .radius(radius::LG)
        .fill(look.c.veil_raised)
        .child(mark)
}

fn name(look: &Theme, words: &str) -> El {
    text(words.to_string())
        .font(type_::medium(type_::UI))
        .color(look.c.foreground)
        .truncate()
        .min_w(0.0)
        .shrink()
}

/// A row's own two buttons. The shared profile is every task's fallback, so it stays.
fn edit(look: &Theme, p: &Profile) -> El {
    let small = |what: &str, glyph| {
        Button::new(format!("profiles/{}/{what}", p.id))
            .name(format!("{what} {}", p.name))
            .icon(glyph)
            .icon_size(14.0)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .muted()
            .build(look)
    };
    let (id, name) = (p.id.clone(), p.name.clone());
    let gone = p.id.clone();
    let delete = (p.id != SHARED).then(|| {
        small("Delete", &lucide::TRASH2).on_press(move |app: &mut App| naming(app).confirming = Some(gone.clone()))
    });
    row()
        .gap(2.0)
        .items_center()
        .child(small("Rename", &lucide::PENCIL).on_press(move |app: &mut App, tx: &mut Tx| begin(app, &id, &name, tx)))
        .children(delete)
}

fn confirm(look: &Theme, p: &Profile) -> El {
    let id = p.id.clone();
    let yes = Button::new(format!("profiles/{}/yes", p.id))
        .label("Confirm")
        .name(format!("Delete {}", p.name))
        .variant(Variant::Destructive)
        .size(Size::Xs)
        .build(look)
        .on_press(move |app: &mut App| {
            naming(app).confirming = None;
            quietly(app, "browser_profile_delete", json!({ "id": id }));
        });
    let no = Button::new(format!("profiles/{}/no", p.id))
        .name(format!("Keep {}", p.name))
        .icon(&lucide::X)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .muted()
        .build(look)
        .on_press(|app: &mut App| naming(app).confirming = None);
    row().gap(4.0).items_center().child(yes).child(no)
}

/// The name being typed, with its answers beside it.
fn field(app: &App, look: &Theme, n: &Naming, state: &Profiles) -> El {
    let new = n.of.as_deref() == Some("");
    let input = input(look, FIELD, &n.edit, "Profile name", |field| {
        field
            .font(type_::UI)
            .on_edit(|app: &mut App| &mut naming(app).edit)
            .on_submit(|app: &mut App, _| commit(app))
            .on_input_key(|app: &mut App, key, _| {
                let out = key.key == rune::Key::Escape;
                if out {
                    leave(app);
                }
                out
            })
    });
    let cancel = Button::new(format!("{FIELD}/cancel"))
        .label("Cancel")
        .variant(Variant::Ghost)
        .ui_text()
        .build(look)
        .on_press(|app: &mut App| leave(app));
    let label = match (new, n.creating) {
        (false, _) => "Save",
        (_, true) => "Copying…",
        _ => "Create",
    };
    let done = Button::new(format!("{FIELD}/done"))
        .label(label)
        .ui_text()
        .disabled(n.edit.text.trim().is_empty())
        .build(look)
        .on_press(|app: &mut App| commit(app));
    let line = row()
        .gap(8.0)
        .items_center()
        .child(input.grow(1.0).min_w(0.0))
        .children(new.then(|| copy_from(app, look, n, state)))
        .child(cancel)
        .child(done);
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(line)
        .children(n.error.as_ref().map(|why| {
            row().px(4.0).child(
                text(why.clone())
                    .font(type_::XS)
                    .color(look.c.destructive)
                    .wrap()
                    .shrink(),
            )
        }))
}

fn copy_from(app: &App, look: &Theme, n: &Naming, state: &Profiles) -> El {
    let source = state.profiles.iter().find(|p| p.id == n.from);
    let open = app.menu(COPY_FROM).is_some();
    let full = look.c.foreground;
    let ink = if open { full } else { look.c.muted_foreground };
    if let Some(open) = app.menu(COPY_FROM) {
        let pick = |id: &str| {
            let id = id.to_string();
            move |app: &mut App, _: &mut Tx| naming(app).from = id.clone()
        };
        let empty = Item::new("Empty").checked(source.is_none()).on_select(pick(""));
        let rows = state.profiles.iter().map(|p| {
            Item::new(p.name.clone())
                .mark(marks::profile(&p.id, 14.0, look.c.foreground))
                // What a menu 256 wide leaves a name.
                .max_label(190.0)
                .checked(n.from == p.id)
                .on_select(pick(&p.id))
                .into()
        });
        let entries = [Entry::Label("Copy from".into()), empty.into()]
            .into_iter()
            .chain(rows)
            .collect();
        let menu = Menu::new(COPY_FROM, open.at.clone(), entries)
            .ui_text()
            .align_end()
            .min_width(160.0);
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let mark = match source {
        Some(p) => marks::profile(&p.id, 14.0, ink),
        None => icon(&lucide::COPY, 14.0).color(ink).group_color(full),
    };
    let label = source.map_or("Empty".into(), |p| format!("Copy of {}", p.name));
    Button::new(COPY_FROM)
        .name("Copy from")
        .variant(Variant::Ghost)
        .menu_open(open)
        .build(look)
        .max_w(176.0)
        .px(8.0)
        .gap(4.0)
        .child(mark)
        .child(
            text(label)
                .font(type_::medium(type_::UI))
                .color(ink)
                .group_color(full)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
        .child(
            icon(&lucide::CHEVRON_DOWN, 12.0)
                .color(ink)
                .group_color(full)
                .opacity(0.6),
        )
        .press_on_down()
        .on_press(|app: &mut App| app.open_menu(COPY_FROM, At::Key(COPY_FROM.into(), Side::Bottom)))
}
