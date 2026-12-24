//! `SecretRequest.tsx`'s card for one name.

use std::sync::Arc;

use rune::{El, SecretInput, SecretString, Tx, col, icon, row, secret_edit_access, text};
use ui_base::icons::{hero, lucide};
use ui_base::kit::{Button, FieldState, Size, Variant};
use ui_base::{App, fade, json, radius, type_};
use ui_vault::{
    LOCAL, keep_caret, machine_label, note_wait, passphrase_input, read_missing, reset_vault, saved_elsewhere,
    seal_from, secret_form, server_of_session, too_many_tries, vault_wait,
};

use crate::ask::Ask;
use crate::bits::{self, Input, Party, PipeIf, SM, pressed, state};
use crate::choices::{VaultChoice, VaultPlace, vault_choices};
use crate::machines;
use crate::state::{Answer, Choice, Mode, Single, State, VaultRow, frame_key, mounted, takes_caret, unmounted};
use crate::{machine_picker, vault_menu};

/// What a card shows and would send, worked out from what is in it.
pub struct Read {
    pub rows: Vec<VaultRow>,
    pub choice: Choice,
    pub pick: String,
    /// The title names what was asked for, so another name is said before it
    /// is shared.
    says_pick: bool,
    mode: Mode,
    /// The vault the answer's passphrase opens, where it opens one, and how
    /// long until it takes another try.
    opening: Option<String>,
    wait: u64,
    resettable: bool,
    keeps_from_elsewhere: bool,
    keeps: bool,
    save_locked: bool,
    needs_passphrase: bool,
    pass_ready: bool,
    choices: Vec<VaultChoice>,
    current: VaultChoice,
    life: Life,
    /// The card's machine, as it is named.
    here: String,
}

/// What the line under the card says of the value.
#[derive(Debug, PartialEq)]
pub enum Life {
    /// Only that it stays out of the chat.
    Bare,
    /// Some of a group's are kept.
    Some,
    Day,
    Saved(String),
}

impl Life {
    /// "Out of chat and logs" and no more: the agent can read it, so it could
    /// still print it.
    pub fn line(&self) -> String {
        let out = "Kept out of chat and logs.";
        match self {
            Life::Bare => out.into(),
            Life::Some => format!("{out} Unsaved ones deleted in 24 hours."),
            Life::Day => format!("{out} Deleted in 24 hours."),
            Life::Saved(on) => format!("{out} Saved on {on}."),
        }
    }
}

/// Which vault a card saves into, and what that one needs first.
pub struct VaultPick {
    pub choices: Vec<VaultChoice>,
    pub current: VaultChoice,
    pub no_passphrase: bool,
    pub locked: bool,
}

/// `useVaultPick`.
pub fn vault_pick(app: &App, ask: &Ask, place: VaultPlace) -> VaultPick {
    let server = &server_of_session(app, &ask.session);
    let task = ask.task.as_ref();
    let choices = vault_choices(&machine_label(app, server), task);
    let current = choices.iter().find(|c| c.place == place).unwrap_or(&choices[0]).clone();
    let there = current.place == VaultPlace::Task;
    VaultPick {
        no_passphrase: if there {
            task.is_some_and(|t| t.no_passphrase)
        } else {
            machines::unset(app, server)
        },
        locked: if there {
            task.is_some_and(|t| t.locked)
        } else {
            machines::passphrase_locked(app, server)
        },
        choices,
        current,
    }
}

impl Read {
    pub fn of(app: &App, ask: &Ask, card: &Single) -> Read {
        let server = &server_of_session(app, &ask.session);
        let task = ask.task.as_ref();
        // A card offering the task machine's own copy lists that machine as
        // its own, so the bot's machine is one more to seal from.
        let others: Vec<VaultRow> = saved_elsewhere(app, server, ask.saved_there())
            .into_iter()
            .map(|o| VaultRow {
                name: o.name,
                server: Some(o.server),
                locked: o.locked,
            })
            .collect();
        // The asked name saved nowhere here but on another is offered first;
        // only an open vault can seal.
        let offered = others.iter().find(|o| o.name == ask.name && !o.locked).cloned();
        let first = match &ask.closest {
            Some(closest) => Choice::Row(VaultRow::here(closest)),
            None => offered.map_or(Choice::Paste, Choice::Row),
        };
        let here_rows = ask.saved_names.iter().filter(|_| !card.was_reset).map(VaultRow::here);
        let rows: Vec<VaultRow> = here_rows.chain(others).collect();
        let choice = card.chosen.clone().unwrap_or(first);
        let pasting = choice == Choice::Paste;
        let elsewhere = matches!(&choice, Choice::Row(r) if r.server.is_some());
        let pick = match &choice {
            Choice::Row(r) if r.server.is_none() => r.name.clone(),
            _ => ask.closest.clone().unwrap_or_else(|| ask.name.clone()),
        };
        let vault = vault_pick(app, ask, card.place);
        let here_unset = machines::unset(app, server);
        let here_locked = machines::passphrase_locked(app, server);
        let task_locked = task.is_some_and(|t| t.locked);
        // The saved one sits behind a locked vault: the task's, or this machine's.
        let locked_there = if ask.saved_there() { task_locked } else { here_locked };
        let locked = !pasting && !elsewhere && locked_there;
        // A copy from another machine is kept only where Auto asks for it, and
        // a relayed one only on a task machine that keeps what it is sent.
        let keeps_from_elsewhere = task.is_none_or(|t| t.keeps);
        let keeps = card.keep || card.auto;
        let copies = card.auto && keeps_from_elsewhere;
        // A save into a locked vault: a paste kept on the picked machine, or a
        // copy Auto keeps where the card's answer lands.
        let save_locked = if locked {
            false
        } else if elsewhere {
            copies && if task.is_some() { task_locked } else { here_locked }
        } else {
            pasting && keeps && vault.locked
        };
        let needs_passphrase = if locked || save_locked {
            false
        } else if elsewhere {
            copies && task.map_or(here_unset, |t| t.no_passphrase)
        } else if pasting {
            keeps && vault.no_passphrase
        } else {
            !ask.saved_there() && here_unset
        };
        let opens_there = if locked {
            ask.saved_there()
        } else if elsewhere {
            task.is_some()
        } else {
            vault.current.place == VaultPlace::Task
        };
        let opens = (locked || save_locked) && !card.resetting;
        let opening = opens.then(|| machines::opening(app, ask, opens_there));
        let wait = opening.as_ref().map_or(0, |v| vault_wait(app, v));
        let pass_ready = wait == 0
            && if save_locked {
                !card.unlock.is_empty()
            } else {
                !needs_passphrase || card.new_pass.ready()
            };
        let mode = match () {
            () if card.resetting => Mode::Reset,
            () if locked => Mode::Locked,
            () if elsewhere => Mode::Elsewhere,
            () if pasting => Mode::Paste,
            () => Mode::Saved,
        };
        let on_task = || task.map_or_else(|| machine_label(app, server), |t| t.machine.clone());
        let life = match mode {
            Mode::Reset => Life::Bare,
            Mode::Locked | Mode::Saved if ask.saved_there() => Life::Saved(on_task()),
            Mode::Locked | Mode::Saved => Life::Saved(machine_label(app, server)),
            Mode::Elsewhere if copies => Life::Saved(on_task()),
            Mode::Paste if keeps => Life::Saved(vault.current.label.clone()),
            Mode::Elsewhere | Mode::Paste => Life::Day,
        };
        Read {
            here: machine_label(app, server),
            rows,
            choice,
            says_pick: mode == Mode::Locked && (pick != ask.name || ask.closest.as_ref() != Some(&ask.name)),
            pick,
            mode,
            opening,
            wait,
            // Forgot passphrase resets the vault the card can reach: this machine's.
            resettable: !ask.saved_there(),
            keeps_from_elsewhere,
            keeps,
            save_locked,
            needs_passphrase,
            pass_ready,
            choices: vault.choices,
            current: vault.current,
            life,
        }
    }

    fn elsewhere(&self) -> Option<(&str, &str)> {
        match &self.choice {
            Choice::Row(r) => Some((r.name.as_str(), r.server.as_deref()?)),
            Choice::Paste => None,
        }
    }

    /// Whether the card's own submit button, and so Return, answers now.
    fn ready(&self, card: &Single) -> bool {
        !card.busy()
            && match self.mode {
                Mode::Reset => false,
                Mode::Locked => self.pass_ready && !card.unlock.is_empty(),
                Mode::Paste => self.pass_ready && !card.value.text.trim().is_empty(),
                Mode::Saved | Mode::Elsewhere => self.pass_ready,
            }
    }

    /// The keys of the secret fields the card for `id` shows, in order.
    fn fields(&self, id: &str) -> Vec<String> {
        let mut at = Vec::new();
        if self.mode == Mode::Paste {
            at.push("value");
        }
        if self.mode == Mode::Locked || (self.save_locked && self.mode != Mode::Reset) {
            at.push("unlock/text");
        }
        if self.needs_passphrase && self.mode != Mode::Reset {
            at.extend(["new/text", "repeat/text"]);
        }
        at.into_iter().map(|at| format!("secret/{id}/{at}")).collect()
    }

    fn answer(&self) -> Answer {
        match self.mode {
            Mode::Paste => Answer::Paste,
            Mode::Elsewhere => Answer::Elsewhere,
            _ => Answer::Saved,
        }
    }
}

/// The key of the control a mode puts the caret in.
fn caret_key(id: &str, mode: Mode) -> Option<String> {
    let at = match mode {
        Mode::Paste => "value",
        Mode::Saved | Mode::Elsewhere => "main",
        Mode::Locked => "unlock/text",
        Mode::Reset => return None,
    };
    Some(format!("secret/{id}/{at}"))
}

fn card<'a>(app: &'a mut App, ask: &Ask) -> &'a mut Single {
    app.part_mut::<State>().single(&ask.id)
}

/// Takes a row of the vault menu, and puts the caret on what the card now sends.
pub fn choose(app: &mut App, ask: &Ask, picked: VaultRow, tx: &mut Tx) {
    let c = card(app, ask);
    c.chosen = Some(Choice::Row(picked));
    c.back = None;
    c.wrong = false;
    c.error = None;
    let mode = Read::of(app, ask, &state(app).singles[&ask.id]).mode;
    if let Some(key) = caret_key(&ask.id, mode) {
        // From the menu's search, a field, so the ring shows as it does on a page.
        tx.focus_when_shown(key, true);
    }
}

fn to_paste(app: &mut App, ask: &Ask, from: Choice, tx: &mut Tx) {
    let c = card(app, ask);
    if let Choice::Row(r) = from {
        c.back = Some(r);
    }
    c.chosen = Some(Choice::Paste);
    // On a card beside another chat too, where the field takes no caret by itself.
    tx.focus_when_shown(format!("secret/{}/value", ask.id), true);
}

/// A mode's controls came up: the caret goes to them, and a value typed in
/// the field they replaced goes with it.
fn shown(app: &mut App, ask: &Ask, mode: Mode, tx: &mut Tx) {
    let takes = takes_caret(app, &ask.session);
    let visit = app.part_mut::<State>().visit;
    let c = card(app, ask);
    if mode != Mode::Paste {
        c.value.clear();
    }
    // A button takes the caret as it comes up; the paste field on every visit too.
    let again = |(was, on)| was == mode && (on == visit || mode != Mode::Paste);
    if c.shown.replace((mode, visit)).is_some_and(again) || !takes {
        return;
    }
    if let Some(key) = caret_key(&ask.id, mode) {
        let ring = tx.focus_visible() || tx.text_focused();
        tx.focus(key, ring);
    }
}

/// The card's chat became the one being read: its paste field takes the caret
/// again, where a button only does as it comes up.
pub fn read_again(app: &mut App, ask: &Ask, tx: &mut Tx) {
    card(app, ask);
    if Read::of(app, ask, &state(app).singles[&ask.id]).mode == Mode::Paste {
        shown(app, ask, Mode::Paste, tx);
    }
}

fn send(app: &mut App, ask: &Arc<Ask>, answer: Answer, tx: &mut Tx) {
    let st = app.part_mut::<State>();
    st.single(&ask.id);
    let c = &state(app).singles[&ask.id];
    let read = Read::of(app, ask, c);
    if c.busy() || (answer != Answer::Decline && !read.ready(c)) {
        return;
    }
    let (opening, auto) = (read.opening.clone().filter(|_| answer != Answer::Decline), c.auto);
    let held = |p: &SecretInput| p.expose_secret(|p| SecretString::new(p));
    let passphrase = match answer {
        Answer::Decline => None,
        _ if opening.is_some() => Some(held(&c.unlock)),
        _ if read.needs_passphrase => Some(held(&c.new_pass.passphrase)),
        _ => None,
    };
    let from = read
        .elsewhere()
        .map(|(name, server)| (name.to_string(), server.to_string()));
    let value = (answer == Answer::Paste).then(|| c.value.text.trim().to_string());
    let keep = answer == Answer::Paste && read.keeps;
    let reply = json!({
        "requestId": ask.id,
        "value": value,
        "keep": keep,
        "keepOnTask": keep && read.current.place == VaultPlace::Task,
        "useSaved": answer == Answer::Saved,
        "always": answer != Answer::Decline && auto,
        "from": (answer == Answer::Saved).then_some(&read.pick),
    });
    let copies = auto && read.keeps_from_elsewhere;
    if answer != Answer::Decline {
        keep_caret(app, &read.fields(&ask.id), tx);
    }
    let c = card(app, ask);
    c.sending = Some(answer);
    c.error = None;

    let of = ask.clone();
    let go = move |app: &mut App, up: Result<(), String>| {
        if let Err(e) = up {
            return failed(app, &of, opening, None, e);
        }
        let (Answer::Elsewhere, Some((name, server))) = (answer, from) else {
            return deliver(app, &of, opening, None, reply, passphrase);
        };
        let renamed = (name != of.name).then(|| server.clone());
        let ask = of.clone();
        let land = move |app: &mut App, sealed, _: &mut Tx| {
            let mut reply = match sealed {
                Ok(sealed) => machines::sealed_reply(sealed),
                Err(e) => return failed(app, &ask, opening, renamed, e),
            };
            reply["keep"] = json!(copies);
            reply["always"] = json!(copies);
            deliver(app, &ask, opening, renamed, reply, passphrase);
        };
        seal_from(app, &of.session, &of.id, &of.name, &server, &name, land);
    };
    if answer == Answer::Decline {
        go(app, Ok(()));
    } else {
        machines::awake(app, &ask.session, go);
    }
}

fn deliver(
    app: &mut App,
    ask: &Arc<Ask>,
    opening: Option<String>,
    renamed: Option<String>,
    reply: ui_base::Value,
    passphrase: Option<SecretString>,
) {
    let of = ask.clone();
    let declined = card(app, ask).sending == Some(Answer::Decline);
    machines::answer(
        app,
        std::slice::from_ref(ask),
        declined,
        vec![reply],
        passphrase,
        move |app, done| match done {
            // The card stays as it is, sending, until its answer comes back as an event.
            Ok(()) => {
                if let Some(c) = app.part_mut::<State>().singles.get_mut(&of.id) {
                    c.value.clear();
                }
            }
            Err(e) => failed(app, &of, opening, renamed, e),
        },
    );
}

/// `opening` is the vault the answer's passphrase was for, and `renamed` the
/// machine a secret came from under a name of its own.
fn failed(app: &mut App, ask: &Ask, opening: Option<String>, renamed: Option<String>, e: String) {
    let wrong = opening.is_some() && e.contains("wrong passphrase");
    let waits = !wrong && opening.is_some_and(|v| note_wait(app, &v, &e));
    let old = renamed.filter(|_| e.contains("did not open"));
    let needs_update = old.map(|m| {
        format!(
            "{} needs updating to send a secret under another name",
            machine_label(app, &m)
        )
    });
    let Some(c) = app.part_mut::<State>().singles.get_mut(&ask.id) else {
        return;
    };
    // A wrong passphrase reddens its field; the words would only repeat it. A
    // wait's words count down.
    if wrong || waits {
        c.wrong = wrong;
    } else {
        c.error = Some(needs_update.unwrap_or(e));
    }
    c.sending = None;
}

fn reset(app: &mut App, ask: &Arc<Ask>) {
    let c = card(app, ask);
    if c.busy() {
        return;
    }
    c.reset_sending = true;
    c.error = None;
    let server = &server_of_session(app, &ask.session);
    let ask = ask.clone();
    reset_vault(app, &server, move |app, done, _| {
        let Some(c) = app.part_mut::<State>().singles.get_mut(&ask.id) else {
            return;
        };
        c.reset_sending = false;
        match done {
            // Nothing saved is left, so the card asks for a paste and a new passphrase.
            Ok(()) => {
                c.resetting = false;
                c.wrong = false;
                c.unlock.clear();
                c.was_reset = true;
                c.back = None;
                c.chosen = Some(Choice::Paste);
            }
            Err(e) => c.error = Some(e),
        }
    });
}

/// Binds one of the card's passphrases, with Return answering the card.
fn bind(ask: &Arc<Ask>, field: El, edit: impl for<'a> Fn(&'a mut Single) -> &'a mut SecretInput + 'static) -> El {
    let of = ask.clone();
    let field = field.on_secret_edit(secret_edit_access(move |app: &mut App| edit(card(app, &of))));
    answers(ask, field)
}

fn answers(ask: &Arc<Ask>, field: El) -> El {
    let ask = ask.clone();
    field.on_submit(move |app: &mut App, tx: &mut Tx| {
        let st = app.part_mut::<State>();
        st.single(&ask.id);
        let c = &state(app).singles[&ask.id];
        let answer = Read::of(app, &ask, c).answer();
        send(app, &ask, answer, tx);
    })
}

/// The passphrase that opens a vault, typed again after a wrong one.
fn unlock_field(app: &App, ask: &Arc<Ask>, read: &Read, c: &Single, placeholder: &str) -> El {
    let of = ask.clone();
    bits::passphrase(
        app.look(),
        &format!("secret/{}/unlock", ask.id),
        ["Vault passphrase", placeholder],
        &c.unlock,
        c.wrong || read.wait > 0,
        c.busy(),
        |e| {
            bind(ask, e, |c| &mut c.unlock)
                .on_input_change(move |app: &mut App, _: &mut Tx| card(app, &of).wrong = false)
        },
    )
}

pub fn draw(app: &App, ask: Arc<Ask>) -> El {
    let fresh = Single::default();
    let c = state(app).singles.get(&ask.id).unwrap_or(&fresh);
    let read = Read::of(app, &ask, c);
    let look = app.look();
    let busy = c.busy();
    let key = format!("secret/{}", ask.id);

    let party = ask.task.as_ref().map(Party::task);
    let asker = party.map(|p| {
        let face = p.face(look, 16.0);
        row().child(bits::asker(look, format!("{key}/asker"), &p, face).shrink())
    });
    let declines = ask.clone();
    let head = row()
        .items_start()
        .gap(12.0)
        .child(bits::title(
            look,
            &hero::KEY,
            ask.label.as_ref().unwrap_or(&ask.name),
            matches!(read.mode, Mode::Locked | Mode::Reset),
        ))
        .child(bits::decline(
            look,
            format!("{key}/decline"),
            "Decline",
            busy,
            move |app, tx| {
                send(app, &declines, Answer::Decline, tx);
            },
        ));
    let head = col()
        .gap(8.0)
        .children(asker)
        .child(
            col()
                .gap(6.0)
                .child(head)
                .child(bits::reason(look, &key, &ask.reason, ask.url.as_deref())),
        );

    let (first, second) = match read.mode {
        Mode::Reset => reset_rows(app, &ask, &read, c, &key),
        Mode::Locked => locked_rows(app, &ask, &read, c, &key),
        _ => answer_rows(app, &ask, &read, c, &key),
    };
    let (mode, of) = (read.mode, ask.clone());
    let controls = first
        .key(format!("{key}/{mode:?}"))
        .on_mount(move |app: &mut App, tx: &mut Tx| shown(app, &of, mode, tx));

    let share = |shown: bool| (shown && read.mode == Mode::Paste).then(|| share_button(app, &ask, &read, c, &key));
    let new_pass = read.needs_passphrase.then(|| {
        row()
            .items_center()
            .gap(8.0)
            .children(new_passphrase(app, &ask, c, &key))
            .children(share(true))
    });
    let unlock = read.save_locked.then(|| {
        row()
            .items_center()
            .gap(8.0)
            .child(unlock_field(app, &ask, &read, c, "Vault passphrase"))
            .children(share(true))
    });
    let pick = read
        .says_pick
        .then(|| vault_menu::pick_trigger(app, &ask, &read, busy, &key));
    let error = match read.wait {
        0 => c.error.clone(),
        wait => Some(too_many_tries(wait)),
    };
    let body = col()
        .gap(12.0)
        .children(pick)
        .child(controls)
        .child(second)
        .children(new_pass.filter(|_| read.mode != Mode::Reset))
        .children(unlock.filter(|_| read.mode != Mode::Reset))
        .children(error.map(|e| bits::error(look, &e)));

    let (mounts, leaves) = (ask.clone(), ask.clone());
    let shell = bits::shell(look, 18.0, 18.0, 14.0, 16.0).child(head).child(body);
    bits::frame(
        secret_form(app, shell, &read.fields(&ask.id)),
        Some(bits::foot(look, read.life.line())),
    )
    .key(frame_key(&ask.id, false))
    .on_mount(move |app: &mut App, _: &mut Tx| {
        mounted(app, &frame_key(&mounts.id, false));
        app.part_mut::<State>().groups.remove(&mounts.id);
        card(app, &mounts);
        read_missing(app);
    })
    .on_unmount(move |app: &mut App, _: &mut Tx| {
        vault_menu::shut(app, std::slice::from_ref(&leaves));
        unmounted(app, &leaves.session, &leaves.id, &frame_key(&leaves.id, false));
    })
}

fn share_button(app: &App, ask: &Arc<Ask>, read: &Read, c: &Single, key: &str) -> El {
    let said = if c.sending == Some(Answer::Paste) {
        "Sharing…"
    } else {
        "Share"
    };
    let off = !read.ready(c);
    let of = ask.clone();
    pressed(
        bits::waiting(
            bits::main_button(app.look(), format!("{key}/share"), &hero::SHIELD_CHECK, said, off),
            read.wait,
        ),
        off,
        move |app, tx| send(app, &of, Answer::Paste, tx),
    )
}

/// The two fields a first passphrase takes.
fn new_passphrase(app: &App, ask: &Arc<Ask>, c: &Single, key: &str) -> [El; 2] {
    new_pass_fields(
        app,
        key,
        &c.new_pass,
        c.busy(),
        |e| bind(ask, e, |c| &mut c.new_pass.passphrase),
        |e| bind(ask, e, |c| &mut c.new_pass.repeat),
    )
}

/// `NewPassphraseRow`'s fields, for either card.
pub fn new_pass_fields(
    app: &App,
    key: &str,
    pass: &crate::state::NewPass,
    busy: bool,
    first: impl FnOnce(El) -> El,
    repeat: impl FnOnce(El) -> El,
) -> [El; 2] {
    let state = FieldState {
        invalid: pass.differs(),
        busy,
        ..FieldState::default()
    };
    let again = passphrase_input(
        app.look(),
        &format!("{key}/repeat"),
        &pass.repeat,
        "Repeat",
        state,
        |e| repeat(e.label("Repeat passphrase")),
    );
    [
        bits::passphrase(
            app.look(),
            &format!("{key}/new"),
            ["New vault passphrase", "New passphrase"],
            &pass.passphrase,
            false,
            busy,
            first,
        ),
        // Its padding counts on the web, where the first field's wrapper has none.
        again.grow(1.0).shrink().flex_basis(22.0),
    ]
}

/// "Let agents use it without asking you".
fn auto_switch(app: &App, ask: &Arc<Ask>, c: &Single, key: &str) -> El {
    let of = ask.clone();
    bits::labelled_switch(
        app.look(),
        format!("{key}/auto"),
        "Let agents use it without asking you",
        c.auto,
        c.busy(),
        false,
        move |app, on| card(app, &of).auto = on,
    )
}

fn reset_rows(app: &App, ask: &Arc<Ask>, read: &Read, c: &Single, key: &str) -> (El, El) {
    let look = app.look();
    let mark = machines::mark(app, &server_of_session(app, &ask.session));
    let count = match ask.saved_names.len() {
        1 => "1 secret".to_string(),
        n => format!("{n} secrets"),
    };
    let quiet = look.c.muted_foreground;
    let vault = row()
        .grow(1.0)
        .shrink()
        .flex_basis(0.0)
        .h(32.0)
        .items_center()
        .gap(8.0)
        .px(10.0)
        .radius(radius::LG)
        .fill(look.c.muted)
        .child(icon(mark, 16.0).color(look.c.foreground))
        .child(
            text(read.here.clone())
                .font(SM)
                .color(look.c.foreground)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(icon(&hero::KEY, 14.0).color(quiet))
        .child(text(count).font(SM).color(quiet));
    let busy = c.busy();
    let said = if c.reset_sending { "Resetting…" } else { "Reset vault" };
    // Solid red, the one thing a card deletes. Not the dialogs' `Danger`, which has a shadow.
    let red = look.c.destructive;
    let button = Button::new(format!("{key}/reset"))
        .size(Size::Sm)
        .variant(Variant::Destructive)
        .icon(&hero::TRASH)
        .icon_size(16.0)
        .label(said)
        .ink(rune::Color::WHITE)
        .disabled(busy)
        .build(look)
        .h(32.0)
        .fill(red)
        .hover_fill(fade(red, 0.9));
    let (of, backs) = (ask.clone(), ask.clone());
    let button = pressed(button, busy, move |app, _| reset(app, &of));
    let back = pressed(
        bits::quiet(
            look,
            format!("{key}/reset-back"),
            "Back",
            type_::medium(SM),
            look.c.foreground,
            busy,
        )
        .mr(-10.0),
        busy,
        move |app, _| card(app, &backs).resetting = false,
    );
    (
        row().items_center().gap(8.0).child(vault).child(button),
        row().justify_end().child(back),
    )
}

fn locked_rows(app: &App, ask: &Arc<Ask>, read: &Read, c: &Single, key: &str) -> (El, El) {
    let look = app.look();
    let busy = c.busy();
    let said = if c.sending == Some(Answer::Saved) {
        "Unlocking…"
    } else {
        "Unlock and share"
    };
    let off = !read.ready(c);
    let of = ask.clone();
    let unlock = pressed(
        bits::waiting(
            bits::main_button(look, format!("{key}/open"), &hero::LOCK_OPEN, said, off),
            read.wait,
        ),
        off,
        move |app, tx| send(app, &of, Answer::Saved, tx),
    );
    let field = row()
        .items_center()
        .gap(8.0)
        .child(unlock_field(app, ask, read, c, "Passphrase"))
        .child(unlock);
    // An empty field keeps Paste in reach, the one way on during a wait.
    let forgot = (c.wrong || (read.wait > 0 && !c.unlock.is_empty())) && read.resettable;
    let (said, name) = if forgot {
        ("Forgot passphrase", "forgot")
    } else {
        ("Paste a new one", "paste")
    };
    let (of, from) = (ask.clone(), read.choice.clone());
    let other = pressed(
        bits::quiet(
            look,
            format!("{key}/{name}"),
            said,
            type_::medium(SM),
            look.c.muted_foreground,
            busy,
        )
        .mr(-10.0),
        busy,
        move |app, tx| {
            if forgot {
                card(app, &of).resetting = true;
            } else {
                to_paste(app, &of, from.clone(), tx);
            }
        },
    );
    let under = row()
        .items_center()
        .justify_between()
        .gap(20.0)
        .child(auto_switch(app, ask, c, key))
        .child(other);
    (field, under)
}

/// The paste field, or the saved one it stands in for, with the switches under it.
fn answer_rows(app: &App, ask: &Arc<Ask>, read: &Read, c: &Single, key: &str) -> (El, El) {
    let look = app.look();
    let first = match read.mode {
        Mode::Paste => paste_row(app, ask, read, c, key),
        _ => saved_row(app, ask, read, c, key),
    };
    let elsewhere = read.mode == Mode::Elsewhere;
    let save = (read.mode == Mode::Paste).then(|| {
        let of = ask.clone();
        let keep = bits::labelled_switch(
            look,
            format!("{key}/keep"),
            "Save to Vault",
            read.keeps,
            c.busy() || c.auto,
            true,
            move |app, on| card(app, &of).keep = on,
        );
        let of = ask.clone();
        let picker = read.keeps.then(|| {
            machine_picker::draw(
                app,
                ask,
                &format!("{key}/machine"),
                &read.choices,
                &read.current,
                c.busy(),
                move |app, place| card(app, &of).place = place,
            )
        });
        row()
            .key(format!("{key}/save"))
            .h(28.0)
            .max_w_full()
            .items_center()
            .gap(8.0)
            .child(keep)
            .children(picker)
    });
    let auto =
        (!elsewhere || read.keeps_from_elsewhere).then(|| auto_switch(app, ask, c, key).key(format!("{key}/agents")));
    // A row each: side by side leaves no room for the machine's name.
    let under = col().items_start().gap(8.0).children(save).children(auto);
    (first, under)
}

fn paste_row(app: &App, ask: &Arc<Ask>, read: &Read, c: &Single, key: &str) -> El {
    let look = app.look();
    let busy = c.busy();
    let some = !read.rows.is_empty();
    let back = c.back.clone().map(|to| {
        let name = match &to.server {
            Some(server) => format!("Use from {}", machine_label(app, server)),
            None => "Use saved".into(),
        };
        let of = ask.clone();
        pressed(
            bits::back_arrow(look, format!("{key}/back"), &name, busy),
            busy,
            move |app, _| {
                let c = card(app, &of);
                c.chosen = Some(Choice::Row(to.clone()));
                c.back = None;
            },
        )
    });
    let menu = some.then(|| vault_menu::field_trigger(app, ask, read, busy, key));
    let of = ask.clone();
    let field = Input {
        placeholder: if some {
            "Paste the value, or pick a saved one"
        } else {
            "Paste the value"
        },
        masked: true,
        busy,
        invalid: c.error.is_some(),
        right: if some { 36.0 } else { 10.0 },
        ..Input::new(
            format!("{key}/value"),
            ask.label.as_ref().unwrap_or(&ask.name),
            &c.value,
        )
    }
    .build(
        look,
        |e| answers(ask, e.on_edit(move |app: &mut App| &mut card(app, &of).value)),
        menu,
    )
    // What the menu hangs off: the field's right edge.
    .key(format!("{key}/field"))
    .focus_within_ring_except(format!("{key}/saved"));
    let share = (!read.needs_passphrase && !read.save_locked).then(|| share_button(app, ask, read, c, key));
    row()
        .items_center()
        .gap(8.0)
        .children(back)
        .child(field)
        .children(share)
}

fn saved_row(app: &App, ask: &Arc<Ask>, read: &Read, c: &Single, key: &str) -> El {
    let look = app.look();
    let busy = c.busy();
    let (mark, said) = match read.elsewhere() {
        Some((name, server)) => (
            machines::mark(app, server),
            match name {
                _ if c.sending == Some(Answer::Elsewhere) => "Sending…".into(),
                name if name == ask.name => format!("Use from {}", machine_label(app, server)),
                name => format!("Use {name} from {}", machine_label(app, server)),
            },
        ),
        None => (&hero::KEY, format!("Use saved {}", read.pick)),
    };
    let split = read.rows.len() > 1;
    let off = !read.ready(c);
    let (of, answer) = (ask.clone(), read.answer());
    let main = pressed(
        bits::use_button(look, format!("{key}/main"), mark, &said, off)
            .pipe_if(split, |e| e.corners([radius::MD, 0.0, 0.0, radius::MD])),
        off,
        move |app, tx| send(app, &of, answer, tx),
    );
    let (of, from) = (ask.clone(), read.choice.clone());
    let paste = pressed(
        bits::quiet(
            look,
            format!("{key}/paste"),
            "Paste a new one",
            type_::medium(SM),
            look.c.foreground,
            busy,
        ),
        busy,
        move |app, tx| to_paste(app, &of, from.clone(), tx),
    );
    let pair = row()
        .shrink()
        .gap(2.0)
        .child(main)
        .children(split.then(|| vault_menu::split_trigger(app, ask, read, busy, key)));
    row().items_center().gap(8.0).child(pair).child(paste)
}

/// The key glyph and ⌄ of the vault menu's trigger inside the field.
pub fn trigger_glyphs(look: &ui_base::kit::Look, open: bool) -> El {
    let ink = if open {
        look.c.foreground
    } else {
        look.c.muted_foreground
    };
    let lit = look.c.foreground;
    row()
        .items_center()
        .gap(4.0)
        .child(icon(&hero::KEY, 14.0).color(ink).group_color(lit))
        .child(icon(&lucide::CHEVRON_DOWN, 12.0).color(ink).group_color(lit))
}

/// Settings' word for this machine, which the picker dialog uses.
pub fn machine_of(app: &App, session: &str) -> String {
    match server_of_session(app, session).as_str() {
        LOCAL => "this machine".into(),
        server => machine_label(app, server),
    }
}

/// The 13px medium name of a machine that is not a choice.
pub fn machine_name(look: &ui_base::kit::Look, mark: &'static rune::Icon, name: &str) -> El {
    row()
        .h(28.0)
        .shrink()
        .items_center()
        .gap(6.0)
        .child(icon(mark, 14.0).color(look.c.foreground))
        .child(
            text(name.to_string())
                .font(type_::medium(type_::UI))
                .color(look.c.foreground)
                .truncate()
                .shrink(),
        )
}
