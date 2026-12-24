//! Adding a secret, or replacing one's value (`SecretDialog.tsx`).

use rune::{Color, Cursor, El, Key, KeyEvent, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Dialog, FieldState, Item, Menu, Variant, focus_ring, input_box, switch};
use ui_base::{App, type_};
use ui_vault::{keep_caret, locked, machine_name, reachable, secret_form};

use crate::rows::{self, LOCK, SM};
use crate::state::{self, Adding, State};
use crate::vaults::machine_icon;

/// The machine picker's menu.
pub const MACHINES: &str = "vault-machines";
const PICKER: &str = "secret/machine";

/// The dialog's own width, less its edge and padding: what a field spans.
const FIELD: f32 = 400.0 - 2.0 * 21.0;

/// The keys of the dialog's secret fields.
fn fields(needed: bool) -> Vec<String> {
    let all = ["secret/value/text", "secret/passphrase/text", "secret/repeat/text"];
    all[..if needed { 3 } else { 1 }]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Return in a field, or the button.
fn submit(app: &mut App, tx: &mut Tx) {
    let server = app
        .part::<State>()
        .and_then(|s| Some(s.dialog.as_ref()?.server.clone()));
    let needed = server.is_some_and(|server| state::needs_passphrase(app, &server));
    keep_caret(app, &fields(needed), tx);
    state::save(app);
}

/// Floats the dialog, and its machine menu where that is open.
pub fn float(app: &App, adding: &Adding) {
    let look = app.look();
    let replacing = adding.secret.is_some();
    let busy = adding.busy;
    let needed = state::needs_passphrase(app, &adding.server);
    let shown = FieldState {
        busy,
        ..FieldState::default()
    };

    let mut form = col().w_full().gap(12.0).instant_changes();
    if !replacing {
        form = form.child(labelled(app, "Machine", None, picker(app, adding)));
    }
    let name = rows::name_field(
        look,
        &adding.name,
        FieldState {
            invalid: adding.bad_name(),
            disabled: busy,
            ..FieldState::default()
        },
        replacing,
        |e| {
            let e = e
                .on_edit_opt(|app: &mut App| app.part_mut::<State>().dialog.as_mut().map(|d| &mut d.name))
                .on_submit(submit);
            if replacing { e.tab_index(-1) } else { e.autofocus() }
        },
    );
    // Return submits from a read-only input in a browser, and not in Rune.
    let name = if replacing {
        name.on_key_preview(|app: &mut App, key: &KeyEvent, _: &mut Tx| {
            let submits = key.key == Key::Enter;
            if submits {
                state::save(app);
            }
            submits
        })
    } else {
        name
    };
    form = form.child(labelled(app, "Name", Some("secret/name/text"), name));
    let value = rows::secret_field(
        look,
        "secret/value",
        &adding.value,
        "Value",
        "Paste the value",
        false,
        shown,
        |e| {
            let e = secret(e, |d| &mut d.value).on_submit(submit);
            if replacing { e.autofocus() } else { e }
        },
    );
    form = form
        .child(labelled(app, "Value", Some("secret/value/text"), value))
        .child(auto(app, adding));
    if needed {
        let first = rows::secret_field(
            look,
            "secret/passphrase",
            &adding.passphrase,
            "Vault passphrase",
            "",
            true,
            shown,
            |e| secret(e, |d| &mut d.passphrase).on_submit(submit),
        );
        let repeat = FieldState {
            invalid: adding.differs(),
            ..shown
        };
        let repeat = rows::secret_field(
            look,
            "secret/repeat",
            &adding.repeat,
            "Repeat passphrase",
            "Repeat",
            false,
            repeat,
            |e| secret(e, |d| &mut d.repeat).on_submit(submit),
        );
        let pair = row().w_full().gap(8.0).child(first).child(repeat);
        let label = "Vault passphrase";
        let pair = labelled(app, label, None, pair).role("group").label(label);
        form = form.child(pair.pt(4.0));
    }
    if let Some(error) = &adding.error {
        form = form.child(rows::problem(look, error).key("error"));
    }
    let verb = match (busy, replacing) {
        (true, _) => "Saving…",
        (_, true) => "Replace",
        _ => "Save",
    };
    let cancel = Button::new("secret/cancel")
        .label("Cancel")
        .variant(Variant::Ghost)
        .disabled(busy);
    let ready = adding.ready(needed);
    let save = Button::new("secret/save").label(verb).disabled(!ready);
    // A control out of reach would light for the focus the dialog itself takes.
    let quiet = |e: El, off: bool| {
        if off {
            e.no_focus_ring().focus_border(Color::TRANSPARENT)
        } else {
            e
        }
    };
    form = form.child(
        row()
            .key("buttons")
            .w_full()
            .justify_end()
            .gap(8.0)
            .pt(8.0)
            .child(quiet(cancel.build(look), busy).on_press(|app: &mut App, _: &mut Tx| state::close_dialog(app)))
            .child(quiet(save.build(look), !ready).on_press(submit)),
    );

    let form = secret_form(app, form, &fields(needed));
    let title = if replacing { "Replace secret" } else { "Add secret" };
    let mut dialog = Dialog::new("secret", title).no_cross().child(form);
    if busy {
        dialog = dialog.held();
    }
    app.float(|layer| {
        dialog.build(look, layer, |app: &mut App, _: &mut Tx| state::close_dialog(app));
        if let Some(open) = app.menu(MACHINES) {
            machine_menu(app, adding, open.at.clone(), layer);
        }
    });
}

/// Binds a secret field to one of the dialog's.
fn secret(e: El, of: impl Fn(&mut Adding) -> &mut rune::SecretInput + 'static) -> El {
    e.on_secret_edit_opt(move |app: &mut App| app.part_mut::<State>().dialog.as_mut().map(&of))
}

/// A labelled field, as Settings' server dialogs lay them out. A press on the
/// label focuses `field`, where it is a `<label>`'s.
fn labelled(app: &App, words: &str, field: Option<&'static str>, e: El) -> El {
    let ink = app.look().var("--popover-foreground");
    let mut label = text(words).font(type_::medium(type_::UI)).color(ink);
    if let Some(field) = field {
        label = label
            .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(field, false))
            .focusable(false)
            .role("none");
    }
    col()
        .key(format!("{}-field", words.to_lowercase()))
        .w_full()
        .gap(6.0)
        .child(row().w_full().child(label))
        .child(row().w_full().child(e))
}

/// The switch and its words, either of which flips it.
fn auto(app: &App, adding: &Adding) -> El {
    let look = app.look();
    let words = "Agents use it without asking";
    let flip = |app: &mut App, _: &mut Tx| {
        if let Some(adding) = &mut app.part_mut::<State>().dialog {
            adding.auto = !adding.auto;
        }
    };
    let mut track = switch(look, "secret/auto", words, adding.auto).animated_changes();
    let mut label = text(words).font(type_::UI).color(look.c.muted_foreground);
    if adding.busy {
        track = track.disabled(true).opacity(0.5).no_focus_ring();
    } else {
        track = track.on_press(flip);
        label = label.on_press(flip).focusable(false).role("none");
    }
    row().key("auto").items_center().gap(8.0).child(track).child(label)
}

/// The Machine field: a field-shaped menu of every machine.
fn picker(app: &App, adding: &Adding) -> El {
    let look = app.look();
    let c = &look.c;
    let server = &adding.server;
    let name = machine_name(app, server);
    let state = FieldState {
        disabled: adding.busy,
        ..FieldState::default()
    };
    let e = input_box(
        look,
        PICKER,
        state,
        icon(machine_icon(app, server), 14.0).color(c.foreground),
    )
    .grow(1.0)
    .min_w(0.0)
    .gap(8.0)
    .role("button")
    .label(format!("Machine {name}"))
    .expanded(app.menu(MACHINES).is_some())
    .child(text(name).font(SM).color(c.foreground).truncate().grow(1.0))
    .child(icon(&lucide::CHEVRON_DOWN, 14.0).color(c.muted_foreground));
    if adding.busy {
        return e.cursor(Cursor::Default).disabled(true);
    }
    rows::opens_menu(focus_ring(look, e.cursor(Cursor::Pointer)), MACHINES, PICKER.into())
}

/// Every machine, a locked one shown with its lock and out of reach, since it
/// refuses a save.
fn machine_menu(app: &App, adding: &Adding, at: At, layer: &mut Vec<El>) {
    let entries = reachable(app).map(|server| {
        let locked = locked(app, server);
        let id = server.to_string();
        let mut item = Item::new(machine_name(app, server))
            .icon(machine_icon(app, server))
            .truncate()
            .checked(server == adding.server)
            .disabled(locked)
            .on_select(move |app: &mut App, _: &mut Tx| state::pick_machine(app, &id));
        if locked {
            item = item.trail(icon(&LOCK, 16.0).color(app.look().c.muted_foreground));
        }
        item.into()
    });
    Menu::new(MACHINES, at, entries.collect())
        .width(FIELD)
        .build(app.look(), layer, |app: &mut App, _| app.menu = None);
}
