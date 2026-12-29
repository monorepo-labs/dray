//! `components/chat/VaultUnlock.tsx`: the passphrase field, the unlock form,
//! and the card an agent's ask puts up while a vault is locked.

use std::sync::Arc;

use rune::{El, SecretInput, TextStyle, Tx, col, el, icon, row, secret_input, text};
use ui_base::dray_core::vault::{Keeper, VaultState};
use ui_base::icons::hero;
use ui_base::kit::{Button, FieldState, Look, Size, busy_field, input_box, shadows};
use ui_base::{App, radius, rune, type_};

use crate::{
    LOCAL, State, keep_caret, machine_name, note_wait, passphrase_problem, secret_field, secret_form,
    server_of_session, too_many_tries, unlock_vault, vault, vault_wait,
};

/// `text-sm leading-5`, which the card and the field are both set in.
const SM: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

/// One unlock form's own state, gone with the form. What was typed is wiped as
/// it drops, and only ever read to send it.
#[derive(Default)]
pub(crate) struct Form {
    pub passphrase: SecretInput,
    pub repeat: SecretInput,
    /// The submit on its way, held so its reply can tell this form from one
    /// opened since under the same key.
    pub sending: Option<Arc<()>>,
    pub error: Option<String>,
}

impl Form {
    fn problem(&self) -> Option<String> {
        self.passphrase
            .expose_secret(|p| self.repeat.expose_secret(|r| passphrase_problem(p, r)))
    }
}

/// What a vault's unlock asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asks {
    Passphrase,
    /// None is set yet, so it takes a new one and its repeat.
    New,
    /// The OS keystore's: its button asks the keystore again, or waits on the
    /// prompt still open from the last ask.
    Keystore,
}

impl Asks {
    fn of(app: &App, server: &str) -> Asks {
        match vault(app, server) {
            Some(v) if v.keeper != Keeper::Passphrase => Asks::Keystore,
            Some(v) if v.state == VaultState::NoPassphrase => Asks::New,
            _ => Asks::Passphrase,
        }
    }

    /// The keys of the fields the form under `key` asks with.
    fn fields(self, key: &str) -> Vec<String> {
        let names: &[&str] = match self {
            Asks::Passphrase => &["passphrase"],
            Asks::New => &["passphrase", "repeat"],
            Asks::Keystore => &[],
        };
        names.iter().map(|name| format!("{key}/{name}/text")).collect()
    }

    fn ready(self, form: &Form, wait: u64) -> bool {
        match self {
            Asks::Passphrase => wait == 0 && !form.passphrase.is_empty(),
            Asks::New => form.problem().is_none(),
            Asks::Keystore => true,
        }
    }
}

/// A passphrase field: Rune's secure input, so nothing it holds is drawn,
/// copied, undone or read out, and its buffer is wiped. The caller binds it
/// with `.on_secret_edit(…)` in `shape`.
pub fn passphrase_input(
    look: &Look,
    key: &str,
    edit: &SecretInput,
    placeholder: &str,
    state: FieldState,
    shape: impl FnOnce(El) -> El,
) -> El {
    let own = format!("{key}/text");
    let field = secret_input(edit, SM)
        .key(own.clone())
        .color(look.c.foreground)
        .placeholder(placeholder, look.c.muted_foreground)
        .label(placeholder)
        .invalid(state.invalid)
        .disabled(state.disabled)
        .grow(1.0)
        .no_focus_ring();
    let field = secret_field(&own, busy_field(shape(field), state.busy));
    let state = FieldState {
        focused: edit.is_focused(),
        ..state
    };
    input_box(look, key, state, field).min_w(0.0)
}

/// The fields and button that unlock `server`'s vault, or set its first
/// passphrase where it has none. The card and a server's row both draw it.
/// `key` names this form among every other on screen.
pub fn unlock_form(app: &App, key: &str, server: &str, autofocus: bool) -> El {
    secret_form(
        app,
        form(app, key, server, autofocus),
        &Asks::of(app, server).fields(key),
    )
}

fn form(app: &App, key: &str, server: &str, autofocus: bool) -> El {
    let look = app.look();
    let blank = Form::default();
    let form = app.part::<State>().and_then(|s| s.forms.get(key)).unwrap_or(&blank);
    let asks = Asks::of(app, server);
    let wait = vault_wait(app, server);
    let error = match wait {
        0 => form.error.clone(),
        wait => Some(too_many_tries(wait)),
    };
    let button = button(look, key, server, asks, form, wait);

    let mut e = col().key(key).w_full().min_w(0.0).gap(8.0);
    e = match asks {
        Asks::Keystore => e.child(row().child(button)),
        Asks::New => {
            let differs = !form.repeat.is_empty() && !form.passphrase.ct_eq(&form.repeat);
            let problem = form.problem().filter(|_| !form.repeat.is_empty());
            let said = text(problem.unwrap_or_default())
                .font(type_::UI)
                .color(look.c.muted_foreground);
            e.child(field(look, key, server, form, Which::Passphrase, false))
                .child(field(look, key, server, form, Which::Repeat, differs))
                .child(
                    row()
                        .gap(8.0)
                        .items_center()
                        .justify_between()
                        .child(said)
                        .child(button),
                )
        }
        Asks::Passphrase => {
            let field = field(look, key, server, form, Which::Passphrase, error.is_some());
            let row = row().min_w(0.0).gap(8.0).items_center();
            e.child(row.child(field.grow(1.0)).child(button))
        }
    };
    e = e.children(error.map(|error| {
        text(error)
            .key("error")
            .role("alert")
            .font(type_::UI)
            .color(look.c.destructive)
            .wrap_anywhere()
    }));
    // React's focus effect runs again when `autoFocus` turns on, so this mounts then too.
    let takes_focus = autofocus && asks == Asks::Passphrase;
    e = e.children(takes_focus.then(|| {
        let field = format!("{key}/passphrase/text");
        let focus = move |_: &mut App, tx: &mut Tx| tx.focus(field.clone(), true);
        el().key("focus").absolute(0.0, 0.0).size(0.0, 0.0).on_mount(focus)
    }));

    let (made, gone) = (key.to_string(), key.to_string());
    e.on_mount(move |app: &mut App, _: &mut Tx| {
        app.part_mut::<State>().forms.entry(made.clone()).or_default();
    })
    .on_unmount(move |app: &mut App, _: &mut Tx| {
        app.part_mut::<State>().forms.remove(&gone);
    })
}

#[derive(Clone, Copy)]
enum Which {
    Passphrase,
    Repeat,
}

fn field(look: &Look, form_key: &str, server: &str, form: &Form, which: Which, invalid: bool) -> El {
    let (name, placeholder, edit) = match which {
        Which::Passphrase => ("passphrase", "Vault passphrase", &form.passphrase),
        Which::Repeat => ("repeat", "Repeat passphrase", &form.repeat),
    };
    let state = FieldState {
        invalid,
        busy: form.sending.is_some(),
        ..FieldState::default()
    };
    let (key, server) = (form_key.to_string(), server.to_string());
    let bound = form_key.to_string();
    passphrase_input(
        look,
        &format!("{form_key}/{name}"),
        edit,
        placeholder,
        state,
        move |e| {
            e.on_secret_edit_opt(rune::secret_edit_access_opt(move |app: &mut App| {
                let form = app.part_mut::<State>().forms.get_mut(&bound)?;
                Some(match which {
                    Which::Passphrase => &mut form.passphrase,
                    Which::Repeat => &mut form.repeat,
                })
            }))
            .on_submit(move |app: &mut App, tx: &mut Tx| submit(app, &key, &server, tx))
        },
    )
}

fn button(look: &Look, key: &str, server: &str, asks: Asks, form: &Form, wait: u64) -> El {
    let label = match (asks == Asks::New, form.sending.is_some()) {
        (true, false) => "Set passphrase",
        (true, true) => "Setting…",
        (false, false) => "Unlock",
        (false, true) => "Unlocking…",
    };
    let button = Button::new(format!("{key}/unlock"))
        .label(label)
        .icon(&hero::LOCK_OPEN)
        .icon_size(16.0)
        .size(Size::Sm)
        .build(look)
        .h(32.0);
    // Off the kit's own `disabled`, which dims: this one keeps its full ink,
    // but for a wait, which is not the reader's to end by typing.
    if form.sending.is_some() || !asks.ready(form, wait) {
        let off = button.disabled(true).cursor(rune::Cursor::Default);
        return if wait > 0 { off.opacity(0.5) } else { off };
    }
    let (key, server) = (key.to_string(), server.to_string());
    button.on_press(move |app: &mut App, tx: &mut Tx| submit(app, &key, &server, tx))
}

/// Sends what the form `key` holds, unless it can't be sent yet or is on its way.
pub(crate) fn submit(app: &mut App, key: &str, server: &str, tx: &mut Tx) {
    let (asks, wait) = (Asks::of(app, server), vault_wait(app, server));
    let Some(form) = app.part_mut::<State>().forms.get_mut(key) else {
        return;
    };
    if form.sending.is_some() || !asks.ready(form, wait) {
        return;
    }
    let sent = Arc::new(());
    form.sending = Some(sent.clone());
    form.error = None;
    let passphrase = match asks {
        Asks::Keystore => String::new(),
        _ => form.passphrase.expose_secret(str::to_string),
    };
    let passphrase = rune::SecretString::new(passphrase);
    keep_caret(app, &asks.fields(key), tx);
    let (key, at) = (key.to_string(), server.to_string());
    let land = move |app: &mut App, done, _: &mut Tx| landed(app, &key, &at, &sent, done);
    passphrase.expose_secret(|p| unlock_vault(app, server, p, land));
}

/// The server's answer to `sent`. Its form may have left the screen meanwhile,
/// with another opened in its place: that one is left alone.
pub(crate) fn landed(app: &mut App, key: &str, server: &str, sent: &Arc<()>, done: Result<(), String>) {
    // The countdown says it, on every form this vault has.
    let waits = done.as_ref().is_err_and(|e| note_wait(app, server, e));
    let form = app.part_mut::<State>().forms.get_mut(key);
    let Some(form) = form.filter(|f| f.sending.as_ref().is_some_and(|s| Arc::ptr_eq(s, sent))) else {
        return;
    };
    form.sending = None;
    match done {
        Ok(()) => {
            form.passphrase.clear();
            form.repeat.clear();
        }
        Err(e) => form.error = (!waits).then_some(e),
    }
}

/// An agent asked for a secret while its machine's vault was locked. The card
/// asks for the passphrase; unlocking closes it and the ask goes ahead.
/// `names` are the secrets it asked for.
pub fn unlock_card(app: &App, key: &str, session: &str, names: &[String], autofocus: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let server = &*server_of_session(app, session);
    let title = match vault(app, server) {
        Some(v) if v.state == VaultState::NoPassphrase => "Set vault passphrase",
        _ => "Unlock vault",
    };
    // React's `shrink-0`: a name too long runs past the card, over a title squeezed out.
    let machine = (server != LOCAL).then(|| {
        text(machine_name(app, server))
            .font(SM)
            .color(c.muted_foreground)
            .nowrap()
            .shrink_by(0.0)
    });
    let head = row()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(icon(&hero::LOCK_CLOSED, 16.0).color(c.foreground))
        .child(
            text(title)
                .font(type_::medium(SM))
                .color(c.foreground)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .children(machine);
    let asked = (!names.is_empty()).then(|| {
        text(names.join(", "))
            .font(SM)
            .color(c.muted_foreground)
            .wrap_anywhere()
    });

    let mut lift = look.shadow("--shadow-raised-card");
    if lift.is_empty() {
        lift = look.shadow("--shadow-card");
    }
    // The secret card's shell: same corners, inset, fill and ring.
    let form_key = format!("{key}/form");
    let card = shadows(col(), lift)
        .key(key)
        .w_full()
        .max_w(512.0)
        .gap(16.0)
        .radius(radius::XXL)
        .border(1.0, look.var_or("--card-edge", c.border))
        .fill(look.var_or("--permission-card", c.card))
        // CSS lays a border outside the padding; Rune draws it over the padding.
        .px(16.0)
        .pt(14.0)
        .pb(16.0)
        .child(col().min_w(0.0).gap(4.0).child(head).children(asked))
        .child(form(app, &form_key, server, autofocus));
    // `data-vault-card`: the whole card keeps the caret, not its form alone.
    secret_form(app, card, &Asks::of(app, server).fields(&form_key))
}
