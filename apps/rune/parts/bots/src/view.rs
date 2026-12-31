//! `NewBotDialog.tsx`: the dialog, its pickers, and the question before a delete.

use rune::{Color, El, Side, TextStyle, Tx, col, el, icon, row, text};
use ui_base::cloud::{Error, LOCAL, ServerStatus};
use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::dray_core::session::Harness;
use ui_base::faces::{Avatar, COLOURS, Colour, Face, Mood, SHAPES, swatch};
use ui_base::icons::dray;
use ui_base::kit::{
    At, Button, Dialog, Entry, Item, Layer, Menu, Size, Variant, input, menu_trigger, outline, spinner,
};
use ui_base::store::STANCES;
use ui_base::{App, Place, fade, type_};

use crate::State;
use crate::form::{
    Form, SIGN_IN, can_submit, change, close, harness, marked, read_sign_ins, runs_on, shown_server, stance_for,
    submit, verb, working,
};
use crate::server::{CLOUD, name, remotes};

const KEY: &str = "bot-form";
const WIDTH: f32 = 384.0;
/// The kit field's own, each side.
const NAME_PAD: f32 = 11.0;
/// The name's own text, which is what takes the focus.
pub const NAME_TEXT: &str = "bot-form/name/text";
/// One seed for every face here, so they differ by shape and colour alone.
const SEED: &str = "new-bot";
const SERVER_MENU: &str = "bot-form/server";
const STANCE_MENU: &str = "bot-form/stance";

/// Puts up whichever of the part's dialogs is open.
pub fn float(app: &App) {
    let Some(state) = app.part::<State>() else { return };
    if let Some(form) = &state.form {
        app.float(|layer| dialog(app, form, layer));
        ui_signin::dialog::float(app, SIGN_IN);
    }
    if let Some(bot) = &state.deleting {
        app.float(|layer| ask_delete(app, &bot.name, layer));
    }
}

fn dialog(app: &App, form: &Form, layer: &mut Layer) {
    let look = app.look();
    let title = if form.editing.is_some() { "Edit bot" } else { "New bot" };
    let face = Face::new(SEED, Some(&Avatar::from(&form.avatar))).size(96.0);
    let portrait = face.mood(Mood::Alive(0.0)).el(look);
    // A browser starts a centred line that has outgrown its field at the left.
    let room = WIDTH - 2.0 * 20.0 - 2.0 * NAME_PAD;
    let outgrown = rune::text::measure(&form.name.text, &[], type_::UI, None).0 > room;
    let align = if outgrown {
        rune::Align::Start
    } else {
        rune::Align::Center
    };
    let field = input(look, "bot-form/name", &form.name, "Name your bot", |field| {
        field
            .font(type_::UI)
            .align(align)
            .label("Bot name")
            .autofocus()
            .select_all_on_focus(true)
            .on_edit_opt(|app: &mut App| Some(&mut app.part_mut::<State>().form.as_mut()?.name))
            .on_submit(submit)
    });
    let error = form.error.as_ref().map(|why| failure(app, why));
    let cancel = Button::new("bot-form/cancel")
        .label("Cancel")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .disabled(form.busy)
        .build(look)
        .on_press(|app: &mut App| close(app));
    let mut go = Button::new("bot-form/go")
        .label(verb(app, form))
        .size(Size::Sm)
        .disabled(!can_submit(app, form));
    if form.busy {
        go = go.leading(spinner(14.0, look.c.button_primary_foreground));
    }
    let go = go.build(look).on_press(submit);

    let mut card = Dialog::new(KEY, title)
        .width(WIDTH)
        .gap(20.0)
        .child(row().w_full().justify_center().child(portrait))
        .child(field)
        .child(shapes(app, form))
        .child(colours(app, form))
        .child(pickers(app, form));
    if let Some(error) = error {
        card = card.child(error);
    }
    card.footer([cancel, go])
        .build(look, layer, |app: &mut App, _: &mut Tx| close(app));

    if let Some(menu) = server_menu(app, form) {
        menu.build(look, layer, |app: &mut App, _: &mut Tx| app.menu = None);
    }
    if let Some(menu) = harness(app, form).and_then(|h| stance_menu(app, form, h)) {
        menu.build(look, layer, |app: &mut App, _: &mut Tx| app.menu = None);
    }
}

/// `FailureLine`: a server too old for the call is no error, so its line is not
/// red. The Update button beside it is `updates`'s (PARTS.md, "updates").
fn failure(app: &App, why: &Error) -> El {
    let c = &app.look().c;
    let line = |ink| text(&why.text).font(type_::UI).color(ink).wrap().w_full();
    match why.too_old {
        None => line(c.destructive),
        Some(_) => row().w_full().min_h(32.0).items_center().child(line(c.foreground)),
    }
}

/// Rows of `across` equal cells, each holding its child in the middle.
fn grid(name: &str, across: usize, row_gap: f32, cells: Vec<El>) -> El {
    let mut rows = col().w_full().gap(row_gap).role("radiogroup").label(name);
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        let cell = |e| row().grow(1.0).min_w(0.0).center().child(e);
        rows = rows.child(
            row()
                .w_full()
                .gap(row_gap)
                .children(cells.by_ref().take(across).map(cell)),
        );
    }
    rows
}

/// One of a set the pointer picks from, keeping its own place in the Tab order.
fn radio(app: &App, key: String, name: &str, on: bool) -> El {
    let e = row()
        .key(key)
        .role("radio")
        .label(name)
        .checked(on)
        .center()
        .cursor(rune::Cursor::Pointer);
    outline(app.look(), e)
}

fn shapes(app: &App, form: &Form) -> El {
    let look = app.look();
    let picked = Avatar::from(&form.avatar).shape().name;
    let cell = |shape: &'static str| {
        let on = picked == shape;
        let avatar = Avatar {
            shape: shape.into(),
            ..Avatar::from(&form.avatar)
        };
        let (rest, hover) = match on {
            true => (look.fill_soft(), look.fill_soft()),
            false => (Color::TRANSPARENT, fade(look.c.muted, 0.6)),
        };
        radio(app, format!("bot-form/shape/{shape}"), shape, on)
            .size(48.0, 48.0)
            .radius(24.0)
            .fill(rest)
            .hover_fill(hover)
            .child(Face::new(SEED, Some(&avatar)).size(36.0).key(shape).el(look))
            .on_press(move |app: &mut App| change(app, |f| f.avatar.shape = shape.into()))
    };
    grid("Shape", 5, 8.0, SHAPES.iter().map(|s| cell(s.name)).collect())
}

fn colours(app: &App, form: &Form) -> El {
    let look = app.look();
    let picked = Avatar::from(&form.avatar).colour().map(|c| c.name);
    let cell = |colour: &'static Colour| {
        let on = picked == Some(colour.name);
        // White needs an edge on a white sheet.
        let edge = el()
            .absolute(0.0, 0.0)
            .size(28.0, 28.0)
            .radius(14.0)
            .border(1.0, Color::BLACK.alpha(0.12));
        let ring = el()
            .absolute(-4.0, -4.0)
            .size(36.0, 36.0)
            .radius(18.0)
            .border(2.0, fade(look.c.ring, 0.7));
        radio(app, format!("bot-form/colour/{}", colour.name), colour.label, on)
            .size(28.0, 28.0)
            .radius(14.0)
            .child(swatch(look, colour, 28.0))
            .child(edge)
            .children(on.then_some(ring))
            .on_press(move |app: &mut App| {
                change(app, |f| f.avatar = Avatar::from(&f.avatar).with_colour(colour).into());
            })
    };
    grid("Colour", 6, 10.0, COLOURS.iter().map(cell).collect())
}

/// Where it runs, on what, and how freely.
fn pickers(app: &App, form: &Form) -> El {
    let harness = harness(app, form).filter(|h| app.store.stances(*h, "").len() > 1);
    let (on, out) = (runs_on(app, form).unwrap_or_default(), marked(form));
    let model = form
        .editing
        .is_none()
        .then(|| app.draw(Place::ModelPicker(&on, &out)))
        .flatten();
    row()
        .w_full()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(4.0)
        .children(server_trigger(app, form))
        .children(model)
        .children(harness.map(|h| stance_trigger(app, form, h)))
}

/// A picker's button as the composer's row draws them: quiet, 13px, tight.
fn trigger(app: &App, id: &'static str, name: &str, value: String, glyph: Option<&'static rune::Icon>) -> Button {
    let c = &app.look().c;
    let open = app.menu(id).is_some();
    let label = text(value)
        .font(type_::medium(type_::UI))
        .color(if open { c.foreground } else { c.muted_foreground })
        .group_color(c.foreground)
        .min_w(0.0)
        .truncate();
    let button = Button::new(id)
        .name(name)
        .trailing(label)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .menu_open(open);
    let button = if open { button } else { button.muted() };
    match glyph {
        Some(glyph) => button.icon(glyph),
        None => button,
    }
}

/// The trigger as drawn: `px-1.5` and the border CSS counts beside it, holding
/// the whole soft fill while its menu is open, where hover alone is half of it.
fn built(app: &App, id: &str, trigger: Button) -> El {
    let e = trigger.build(app.look()).px(7.0);
    let soft = app.look().fill_soft();
    match app.menu(id) {
        Some(_) => e.fill(soft).hover_fill(soft),
        None => e,
    }
}

fn opens(e: El, id: &'static str) -> El {
    menu_trigger(e, move |app: &mut App, _: &mut Tx| match app.menu(id) {
        Some(_) => app.menu = None,
        None => app.open_menu(id, At::Key(id.into(), Side::Bottom)),
    })
}

/// Whether there is anywhere but This Mac to put a bot.
pub fn has_choice(app: &App) -> bool {
    has_cloud(app) || !remotes(app).is_empty()
}

/// Cloud is offered: the reader is signed in, so its plan could be read.
fn has_cloud(app: &App) -> bool {
    app.cloud.cloud_bots().bots.is_some()
}

fn server_trigger(app: &App, form: &Form) -> Option<El> {
    if !has_choice(app) {
        return None;
    }
    let value = shown_server(app, form);
    let glyph = match value == CLOUD {
        true => &dray::CLOUD,
        false => &dray::SERVER_FILLED,
    };
    // Locked once made: the bot lives on the server it was made on, and a retry
    // starts that one.
    let locked = form.busy || form.made.is_some() || working(app, form);
    let button = trigger(app, SERVER_MENU, "Server", name(app, &value), Some(glyph)).disabled(locked);
    let e = built(app, SERVER_MENU, button).gap(6.0).max_w(160.0);
    Some(opens(e, SERVER_MENU))
}

fn server_menu(app: &App, form: &Form) -> Option<Menu<App>> {
    let open = app.menu(SERVER_MENU)?;
    if !has_choice(app) {
        return None;
    }
    let value = shown_server(app, form);
    let pick = |id: &str, name: String| {
        let to = id.to_string();
        Item::new(name).checked(value == id).on_select(move |app: &mut App, _| {
            change(app, |f| match f.editing {
                Some(_) => f.move_to = Some(to.clone()),
                None => {
                    f.server = to.clone();
                    f.signed_out.clear();
                }
            });
            read_sign_ins(app);
        })
    };
    let ink = app.look().var("--popover-foreground");
    let mut entries: Vec<Entry<App>> = Vec::new();
    if has_cloud(app) {
        entries.push(
            pick(CLOUD, "Cloud".into())
                // `gap-2`, over the 6px between a row's parts.
                .lead(row().pr(2.0).child(icon(&dray::CLOUD, 14.0).color(ink)))
                .into(),
        );
    }
    entries.push(pick(LOCAL, name(app, LOCAL)).into());
    for server in remotes(app) {
        let mut item = pick(&server.id, server.name.clone()).truncate();
        if server.status != ServerStatus::Connected {
            let note = text("disconnected").font(type_::UI).color(ink).dim(0.7);
            item = item.disabled(true).trail(note.pl(12.0));
        }
        entries.push(item.into());
    }
    Some(
        Menu::new("bot-form/server-menu", open.at.clone(), entries)
            .ui_text()
            .auto_width()
            .min_width(160.0)
            .max_width(384.0),
    )
}

/// The tint each risky stance carries under the pointer: red for no checks at
/// all, the app's yellow for one that stops and waits on the reader.
fn tint(app: &App, mode: ApprovalPolicy) -> Option<Color> {
    let look = app.look();
    let (red, yellow) = if look.dark { (0.2, 0.2) } else { (0.1, 0.15) };
    match mode {
        ApprovalPolicy::BypassPermissions => Some(fade(look.c.destructive, red)),
        ApprovalPolicy::Manual => Some(fade(look.c.accent_command, yellow)),
        _ => None,
    }
}

fn stance_trigger(app: &App, form: &Form, harness: Harness) -> El {
    // The one that will be applied, not the one held: a milder name over a
    // wider behaviour is the worse way to be wrong.
    let now = stance_for(app, harness, form.stance);
    let label = STANCES.iter().find(|(mode, _)| *mode == now);
    let label = label.map_or("Permissions", |(_, label)| label);
    let button = trigger(app, STANCE_MENU, "Switch permission", label.into(), None);
    let e = opens(built(app, STANCE_MENU, button).help("Switch permission"), STANCE_MENU);
    match tint(app, now) {
        Some(tint) if app.menu(STANCE_MENU).is_none() => e.hover_fill(tint),
        _ => e,
    }
}

fn stance_menu(app: &App, form: &Form, harness: Harness) -> Option<Menu<App>> {
    let open = app.menu(STANCE_MENU)?;
    let now = stance_for(app, harness, form.stance);
    let offered = app.store.stances(harness, "").into_iter();
    let entries = offered.map(|(mode, label)| {
        let mut item = Item::new(label)
            .checked(mode == now)
            .on_select(move |app: &mut App, _| change(app, |f| f.stance = mode));
        if mode == ApprovalPolicy::BypassPermissions {
            // Its tint is the kit's own for a dangerous row.
            item = item.danger();
        } else if let Some(tint) = tint(app, mode) {
            item = item.tint(tint);
        }
        item.into()
    });
    Some(
        Menu::new("bot-form/stance-menu", open.at.clone(), entries.collect())
            .ui_text()
            .min_width(176.0),
    )
}

/// `App.tsx`'s own alert: a bot's folder goes with it, so it is asked first.
fn ask_delete(app: &App, name: &str, layer: &mut Layer) {
    let look = app.look();
    let button = |key, word: &'static str, variant| {
        let font = TextStyle {
            line_height: 20.0,
            ..type_::medium(type_::UI)
        };
        let button = Button::new(key).label(word).font(font);
        button.variant(variant).size(Size::Sm).build(look)
    };
    let cancel = button("bot-delete/cancel", "Cancel", Variant::Outline)
        .autofocus()
        .on_press(|app: &mut App| app.part_mut::<State>().deleting = None);
    let delete = button("bot-delete/go", "Delete", Variant::Danger).on_press(crate::delete);
    Dialog::alert("bot-delete", format!("Delete {name}?"))
        .description("Its instructions and memory go with it, and its chat is settled.")
        .footer([cancel, delete])
        .build(look, layer, |app: &mut App, _: &mut Tx| {
            app.part_mut::<State>().deleting = None;
        });
}
