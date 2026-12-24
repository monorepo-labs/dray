//! What the tab remembers, and what each press does.

use std::collections::HashMap;

use rune::{SecretInput, SecretString, TextEdit, Tx};
use serde_json::json;
use ui_base::dray_core::vault::{Keeper, VaultState};
use ui_base::{App, Reply, error_text};
use ui_vault::{LOCAL, locked, note_wait, passphrase_problem, reachable, vault, vault_wait};

use crate::card;
use crate::vaults::{self, Secret, name_ok};

#[derive(Default)]
pub struct State {
    /// A machine's card, while the tab is up.
    pub cards: HashMap<String, Card>,
    pub dialog: Option<Adding>,
    tickets: u64,
}

/// What a machine's card is doing under or in its row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Idle,
    Unlock,
    Set,
    Change,
    Reset,
}

impl Mode {
    /// The passphrase form's fields, the first of which carries the lock.
    pub fn fields(self) -> &'static [&'static str] {
        match self {
            Mode::Unlock => &["Passphrase"],
            Mode::Set => &["New passphrase", "Repeat"],
            Mode::Change => &["Current", "New", "Repeat"],
            Mode::Idle | Mode::Reset => &[],
        }
    }
}

#[derive(Default)]
pub struct Card {
    /// Which opening of the tab this is, so an answer to an earlier one lands nowhere.
    ticket: u64,
    pub secrets: Option<Vec<Secret>>,
    pub list_error: Option<String>,
    pub mode: Mode,
    /// The form's fields. They live here alone and go with the form.
    pub values: Vec<SecretInput>,
    pub busy: bool,
    pub error: Option<String>,
    /// Rows asking, waiting or refused, by secret.
    pub rows: HashMap<String, Row>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub deleting: bool,
    pub busy: bool,
    pub error: Option<String>,
}

/// The Add secret dialog, or Replace where it holds a secret.
#[derive(Default)]
pub struct Adding {
    ticket: u64,
    pub server: String,
    pub secret: Option<Secret>,
    pub name: TextEdit,
    pub value: SecretInput,
    /// The value's revision when it was saved and wiped. React asks whether the
    /// field was filled when last typed in, so Save stays lit after that.
    spent: Option<u64>,
    pub auto: bool,
    pub passphrase: SecretInput,
    pub repeat: SecretInput,
    pub busy: bool,
    pub error: Option<String>,
}

pub(crate) fn state(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

impl State {
    fn ticket(&mut self) -> u64 {
        self.tickets += 1;
        self.tickets
    }

    fn row(&mut self, server: &str, secret: &str) -> Option<&mut Row> {
        let card = self.cards.get_mut(server)?;
        let listed = card.secrets.iter().flatten().any(|s| s.name == secret);
        listed.then(|| card.rows.entry(secret.into()).or_default())
    }
}

/// Where Add secret opens: a locked vault refuses a save.
pub fn first_savable(app: &App) -> Option<&str> {
    reachable(app).find(|server| !locked(app, server))
}

/// Whether a save on `server` must set its vault's passphrase too.
pub fn needs_passphrase(app: &App, server: &str) -> bool {
    vault(app, server).is_some_and(|v| v.state == VaultState::NoPassphrase)
}

/// A machine's card came on screen: reads what it has saved.
pub(crate) fn card_shown(app: &mut App, server: &str) {
    let ticket = state(app).ticket();
    state(app).cards.entry(server.into()).or_default().ticket = ticket;
    vaults::read(app, server);
}

/// The card left, taking its open form and what was typed in it.
pub(crate) fn card_gone(app: &mut App, server: &str) {
    state(app).cards.remove(server);
}

/// `form`'s fields, with nothing typed.
fn blank(form: Mode) -> Vec<SecretInput> {
    form.fields().iter().map(|_| SecretInput::empty()).collect()
}

/// Puts `server`'s card in `mode`, with its error cleared.
pub fn open(app: &mut App, server: &str, mode: Mode, tx: &mut Tx) {
    let ring = tx.focus_visible();
    let Some(card) = state(app).cards.get_mut(server) else {
        return;
    };
    card.error = None;
    // The same form picked again keeps what is typed in it.
    let fresh = card.mode != mode;
    if fresh {
        card.values = blank(mode);
        card.mode = mode;
    }
    match mode {
        Mode::Reset => tx.focus_when_shown(card::keep_key(server, None), ring),
        // Change comes from the menu, whose closing hands focus back to its button.
        Mode::Unlock | Mode::Set if fresh => tx.focus_when_shown(card::value_key(server, 0), false),
        _ => {}
    }
}

/// `server`'s card waits, and answers with what its reply does to it.
fn wait(app: &mut App, server: &str) -> Option<impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + use<>> {
    let card = state(app).cards.get_mut(server)?;
    card.busy = true;
    card.error = None;
    let (from, ticket) = (server.to_string(), card.ticket);
    Some(move |app: &mut App, done: Result<(), String>, _: &mut Tx| {
        // A refusal for too many tries is counted down, not kept as the card's error.
        let waits = done.as_ref().is_err_and(|e| note_wait(app, &from, e));
        let Some(card) = state(app).cards.get_mut(&from).filter(|c| c.ticket == ticket) else {
            return;
        };
        card.busy = false;
        match done {
            Ok(()) => {
                card.mode = Mode::Idle;
                card.values.clear();
            }
            Err(e) if !waits => card.error = Some(e),
            Err(_) => {}
        }
    })
}

/// A locked card's Unlock. A keystore's vault has no passphrase to type, so it
/// asks the keystore again.
pub fn unlock(app: &mut App, server: &str, tx: &mut Tx) {
    if vault(app, server).is_some_and(|v| v.keeper == Keeper::Passphrase) {
        open(app, server, Mode::Unlock, tx);
    } else if let Some(land) = wait(app, server) {
        ui_vault::unlock_vault(app, server, "", land);
    }
}

pub fn lock(app: &mut App, server: &str) {
    if let Some(land) = wait(app, server) {
        ui_vault::lock_vault(app, server, land);
    }
}

pub fn reset(app: &mut App, server: &str) {
    if let Some(land) = wait(app, server) {
        ui_vault::reset_vault(app, server, land);
    }
}

/// Milliseconds until `mode`'s form can be sent, after too many wrong passphrases.
pub fn wait_left(app: &App, server: &str, mode: Mode) -> u64 {
    match mode {
        Mode::Unlock | Mode::Change => vault_wait(app, server),
        _ => 0,
    }
}

impl Card {
    /// Whether the open form can be sent.
    pub fn ready(&self) -> bool {
        let fits = |a: &SecretInput, b: &SecretInput| {
            a.expose_secret(|a| b.expose_secret(|b| passphrase_problem(a, b).is_none()))
        };
        match (self.mode, self.values.as_slice()) {
            (Mode::Unlock, [p]) => !p.is_empty(),
            (Mode::Set, [p, r]) => fits(p, r),
            (Mode::Change, [c, n, r]) => !c.is_empty() && fits(n, r),
            _ => false,
        }
    }

    /// The repeat is typed and is not what it repeats.
    pub fn differs(&self) -> bool {
        matches!(self.values.as_slice(), [.., n, r] if !r.is_empty() && !n.ct_eq(r))
    }
}

/// The open form's button, or Return in one of its fields.
pub fn submit(app: &mut App, server: &str) {
    let Some(card) = app.part::<State>().and_then(|s| s.cards.get(server)) else {
        return;
    };
    if card.busy || !card.ready() || wait_left(app, server, card.mode) > 0 {
        return;
    }
    let copy = |v: &SecretInput| SecretString::new(v.expose_secret(str::to_string));
    let typed: Vec<SecretString> = card.values.iter().map(copy).collect();
    let changing = card.mode == Mode::Change;
    let Some(land) = wait(app, server) else { return };
    typed[0].expose_secret(|first| match typed.get(1).filter(|_| changing) {
        Some(next) => next.expose_secret(|next| ui_vault::change_vault_passphrase(app, server, first, next, land)),
        None => ui_vault::unlock_vault(app, server, first, land),
    });
}

/// The Auto switch of a row.
pub fn set_auto(app: &mut App, server: &str, name: &str, on: bool) {
    let (from, secret) = (server.to_string(), name.to_string());
    let args = json!({ "name": name, "on": on });
    ui_vault::call(app, server, "set_secret_always", args, move |app, reply, _| {
        if let (Err(e), Some(row)) = (reply, state(app).row(&from, &secret)) {
            row.error = Some(error_text(&e));
        }
    });
}

/// Asks in the row before deleting, or takes the question back.
pub fn ask_delete(app: &mut App, server: &str, name: &str, asking: bool, tx: &mut Tx) {
    let ring = tx.focus_visible();
    if let Some(row) = state(app).row(server, name) {
        row.deleting = asking;
        if asking {
            tx.focus_when_shown(card::keep_key(server, Some(name)), ring);
        }
    }
}

/// Deletes it. The row waits, and goes when the server's list does.
pub fn delete(app: &mut App, server: &str, name: &str) {
    match state(app).row(server, name) {
        Some(row) if !row.busy => row.busy = true,
        _ => return,
    }
    let (from, secret) = (server.to_string(), name.to_string());
    ui_vault::call(
        app,
        server,
        "delete_secret",
        json!({ "name": name }),
        move |app, reply, _| {
            if let (Err(e), Some(row)) = (reply, state(app).row(&from, &secret)) {
                *row = Row {
                    error: Some(error_text(&e)),
                    ..Row::default()
                };
            }
        },
    );
}

/// Opens the dialog on `server`, or on the first machine that takes a save.
/// With a secret it replaces that one, its name and machine fixed.
pub fn open_dialog(app: &mut App, server: Option<&str>, secret: Option<Secret>) {
    let server = server.or_else(|| first_savable(app)).unwrap_or(LOCAL).to_string();
    vaults::read(app, &server);
    let state = state(app);
    let ticket = state.ticket();
    state.dialog = Some(Adding {
        ticket,
        server,
        auto: secret.as_ref().is_some_and(|s| s.always),
        name: TextEdit::new(secret.as_ref().map_or("", |s| &s.name)),
        secret,
        ..Adding::default()
    });
}

/// Picks the machine the dialog saves on. What it has saved is read again, since
/// Save tells by it whether Auto has to be switched off.
pub fn pick_machine(app: &mut App, server: &str) {
    vaults::read(app, server);
    if let Some(adding) = &mut state(app).dialog {
        adding.server = server.into();
    }
}

/// Closes the dialog, unless it is saving.
pub fn close_dialog(app: &mut App) {
    let dialog = &mut state(app).dialog;
    if dialog.as_ref().is_some_and(|d| !d.busy) {
        *dialog = None;
    }
}

impl Adding {
    /// The name as it is saved.
    pub fn trimmed(&self) -> &str {
        self.name.text.trim()
    }

    /// A name typed so far that cannot name a secret.
    pub fn bad_name(&self) -> bool {
        self.secret.is_none() && !self.trimmed().is_empty() && !name_ok(self.trimmed())
    }

    fn filled(&self) -> bool {
        self.spent == Some(self.value.revision()) || self.value.expose_secret(|v| !v.trim().is_empty())
    }

    /// The repeat is typed and is not the passphrase.
    pub fn differs(&self) -> bool {
        !self.repeat.is_empty() && !self.passphrase.ct_eq(&self.repeat)
    }

    fn passphrase_ready(&self, needed: bool) -> bool {
        !needed
            || self
                .passphrase
                .expose_secret(|p| self.repeat.expose_secret(|r| passphrase_problem(p, r).is_none()))
    }

    /// Whether Save can be pressed. `needed` where the vault has no passphrase
    /// yet, since the first save sets one.
    pub fn ready(&self, needed: bool) -> bool {
        !self.busy && self.filled() && name_ok(self.trimmed()) && self.passphrase_ready(needed)
    }
}

/// The dialog's Save. Auto is set after the value lands, since the server only
/// takes it for a saved name.
pub fn save(app: &mut App) {
    let Some(server) = state(app).dialog.as_ref().map(|d| d.server.clone()) else {
        return;
    };
    let needed = needs_passphrase(app, &server);
    let state = state(app);
    let adding = state.dialog.as_mut().expect("read above");
    let value = adding.value.expose_secret(|v| v.trim().to_string());
    if value.is_empty() || !adding.ready(needed) {
        return;
    }
    let (name, ticket) = (adding.trimmed().to_string(), adding.ticket);
    let saved = state.cards.get(&server).and_then(|c| c.secrets.as_ref());
    let was = saved.is_some_and(|list| list.iter().any(|s| s.name == name && s.always));
    let passphrase = needed.then(|| adding.passphrase.expose_secret(str::to_string));
    let args = json!({ "name": name, "value": value, "passphrase": passphrase });
    adding.busy = true;
    adding.error = None;
    let auto = (adding.auto != was).then_some(adding.auto);
    let to = server.clone();
    ui_vault::call(app, &server, "save_secret", args, move |app, reply, _| {
        value_saved(app, ticket, &to, &name, auto, reply)
    });
}

/// The value has landed, or not. `auto` is what to set the switch to where it
/// moved, though the tab may have closed since: it was picked with the save.
pub(crate) fn value_saved(app: &mut App, ticket: u64, server: &str, name: &str, auto: Option<bool>, reply: Reply) {
    let ok = reply.is_ok();
    if let Some(adding) = landed(app, ticket, reply) {
        adding.value.clear();
        adding.spent = Some(adding.value.revision());
    }
    match auto {
        _ if !ok => {}
        Some(on) => {
            let args = json!({ "name": name, "on": on });
            ui_vault::call(app, server, "set_secret_always", args, move |app, reply, _| {
                done(app, ticket, reply)
            });
        }
        None => done(app, ticket, Ok(json!(null))),
    }
}

/// Closes the dialog a reply was the last of.
fn done(app: &mut App, ticket: u64, reply: Reply) {
    if landed(app, ticket, reply).is_some() {
        state(app).dialog = None;
    }
}

/// The dialog a reply is for, or `None` where it failed, which the dialog then says.
fn landed(app: &mut App, ticket: u64, reply: Reply) -> Option<&mut Adding> {
    let adding = state(app).dialog.as_mut().filter(|d| d.ticket == ticket)?;
    match reply {
        Ok(_) => Some(adding),
        Err(e) => {
            adding.error = Some(error_text(&e));
            adding.busy = false;
            None
        }
    }
}
