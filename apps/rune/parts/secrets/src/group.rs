//! `SecretGroupRequest`: several names asked at once, like an account id
//! beside its key. A field each with its own Save to Vault and Auto, one Share
//! and one Decline. Each field still answers its own ask.

use std::sync::{Arc, Mutex};

use rune::{Cursor, El, Icon, SecretInput, SecretString, Tx, col, el, row, secret_edit_access, text};
use ui_base::icons::{dray, hero};
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, Value, json, type_};
use ui_vault::{
    holders, keep_caret, locked, machine_label, note_wait, read_missing, seal_from, secret_form, server_of_session,
    too_many_tries, vault_wait,
};

use crate::ask::Ask;
use crate::bits::{self, Input, Party, PipeIf, SM, pressed, reachable, state};
use crate::choices::VaultPlace;
use crate::machines;
use crate::picker;
use crate::single::{Life, VaultPick, machine_of, new_pass_fields, vault_pick};
use crate::state::{Field, Group, Sharing, State, frame_key, mounted, takes_caret, unmounted};
use crate::vault_menu::{drops, machine_menu, machine_row, shut};
use crate::{machine_picker, state::NewPass};

pub type Asks = Arc<Vec<Arc<Ask>>>;

/// One row, as it stands.
struct Row {
    ask: Arc<Ask>,
    filled: bool,
    pick: String,
    keep: bool,
    auto: bool,
    declined: bool,
    /// Its own choice of paste, which Use from stands in front of.
    pasting_picked: bool,
    /// The machine on offer, and the one it would read.
    offered: Option<String>,
    from: Option<String>,
}

impl Row {
    fn of(app: &App, ask: &Arc<Ask>, held: Option<&Field>) -> Row {
        let fresh = Field::fresh(ask);
        let f = held.unwrap_or(&fresh);
        // A row saved nowhere here but on another machine offers that one,
        // sealed there to the machine that asked.
        let offered = if ask.closest.is_some() {
            None
        } else {
            let mut open = holders(app, &server_of_session(app, &ask.session), &ask.name);
            open.retain(|h| !locked(app, h));
            let picked = open.iter().find(|h| Some(*h) == f.source.as_ref());
            picked.or(open.first()).cloned()
        };
        Row {
            ask: ask.clone(),
            filled: f.filled,
            pick: f.pick.clone(),
            keep: f.keep,
            auto: f.auto,
            declined: f.declined,
            pasting_picked: f.pasting,
            from: offered.clone().filter(|_| !f.chose_paste),
            offered,
        }
    }

    fn pasting(&self) -> bool {
        self.pasting_picked && self.from.is_none()
    }

    fn reads_saved(&self) -> bool {
        !self.pasting_picked && self.from.is_none()
    }

    fn kept(&self) -> bool {
        self.keep || self.auto
    }
}

/// The whole card, as it stands.
struct Read {
    rows: Vec<Row>,
    kept: usize,
    /// The vault Share's passphrase opens, where it opens one, and how long
    /// until it takes another try.
    opening: Option<String>,
    wait: u64,
    needs_passphrase: bool,
    pass_ready: bool,
    ready: bool,
    vault: VaultPick,
    life: Life,
}

impl Read {
    /// The keys of the secret fields the card shows, in order.
    fn fields(&self) -> Vec<String> {
        let pasting = self.rows.iter().filter(|r| !r.declined && r.pasting());
        let mut keys: Vec<String> = pasting.map(|r| input_key(&r.ask)).collect();
        let own = |at: &str| format!("secret/{}/{at}/text", self.rows[0].ask.id);
        if self.opening.is_some() {
            keys.push(own("unlock"));
        } else if self.needs_passphrase {
            keys.extend([own("new"), own("repeat")]);
        }
        keys
    }

    fn of(app: &App, asks: &[Arc<Ask>], g: &Group) -> Read {
        let first = &asks[0];
        let server = &server_of_session(app, &first.session);
        let rows: Vec<Row> = asks.iter().map(|a| Row::of(app, a, g.fields.get(&a.id))).collect();
        let open: Vec<&Row> = rows.iter().filter(|r| !r.declined).collect();
        let pasted: Vec<&&Row> = open.iter().filter(|r| r.pasting()).collect();
        let kept = pasted.iter().filter(|r| r.kept()).count();
        let vault = vault_pick(app, first, g.place);
        let here_locked = machines::passphrase_locked(app, server);
        // Each saved row reads where its own ask says: the task's machine, or this one.
        let mut readers = open.iter().filter(|r| r.reads_saved()).map(|r| &r.ask);
        let task_locked = |a: &Ask| a.task.as_ref().is_some_and(|t| t.locked);
        let reads_locked = readers
            .clone()
            .any(|a| if a.saved_there() { task_locked(a) } else { here_locked });
        let readers_there = readers.clone().any(|a| a.saved_there() && task_locked(a));
        // A locked vault the answer reads from or saves into: its passphrase
        // goes with Share and opens it.
        let opens = reads_locked || (kept > 0 && vault.locked);
        let needs_passphrase = !opens
            && ((kept > 0 && vault.no_passphrase)
                || (machines::unset(app, server) && readers.any(|a| !a.saved_there())));
        let opens_there = readers_there || (kept > 0 && vault.current.place == VaultPlace::Task && vault.locked);
        let opening = opens.then(|| machines::opening(app, first, opens_there));
        let wait = opening.as_ref().map_or(0, |v| vault_wait(app, v));
        let pass_ready = if opens {
            wait == 0 && !g.unlock.is_empty()
        } else {
            !needs_passphrase || g.new_pass.ready()
        };
        // Declined rows go out with Share, so every row declined leaves nothing to share.
        let ready = !open.is_empty() && pasted.iter().all(|r| r.filled) && pass_ready;
        let all_kept = !open.is_empty() && kept == pasted.len() && pasted.len() == open.len();
        let life = if all_kept {
            Life::Saved(vault.current.label.clone())
        } else {
            Life::Some
        };
        Read {
            kept,
            opening,
            wait,
            needs_passphrase,
            pass_ready,
            ready,
            vault,
            life,
            rows,
        }
    }
}

fn group<'a>(app: &'a mut App, asks: &Asks) -> &'a mut Group {
    app.part_mut::<State>().group(&asks[0].id)
}

fn field<'a>(app: &'a mut App, asks: &Asks, ask: &Ask) -> &'a mut Field {
    group(app, asks).field(ask)
}

fn input_key(ask: &Ask) -> String {
    format!("secret/{}/field", ask.id)
}

fn share(app: &mut App, asks: &Asks, declines: bool, tx: &mut Tx) {
    group(app, asks);
    let g = &state(app).groups[&asks[0].id];
    let read = Read::of(app, asks, g);
    if g.sending.is_some() || (!declines && !read.pass_ready) {
        return;
    }
    let held = |p: &SecretInput| p.expose_secret(|p| SecretString::new(p));
    let passphrase = match () {
        () if declines => None,
        () if read.opening.is_some() => Some(held(&g.unlock)),
        () if read.needs_passphrase => Some(held(&g.new_pass.passphrase)),
        () => None,
    };
    let on_task = read.vault.current.place == VaultPlace::Task;
    let value = |a: &Ask| {
        g.fields
            .get(&a.id)
            .map_or(String::new(), |f| f.value.text.trim().to_string())
    };
    if !declines {
        let open = read.rows.iter().filter(|r| !r.declined);
        if let Some(empty) = open.clone().find(|r| r.pasting() && value(&r.ask).is_empty()) {
            return tx.focus(input_key(&empty.ask), false);
        }
    }
    let mut seals = Vec::new();
    let answers: Vec<Value> = read
        .rows
        .iter()
        .map(|r| {
            let id = &r.ask.id;
            if declines || r.declined {
                return json!({ "requestId": id });
            }
            if let Some(from) = &r.from {
                seals.push(Seal {
                    ask: r.ask.clone(),
                    from: from.clone(),
                });
                return json!({ "requestId": id });
            }
            if r.reads_saved() {
                return json!({ "requestId": id, "useSaved": true, "always": r.auto, "from": r.pick });
            }
            json!({
                "requestId": id,
                "value": value(&r.ask),
                "keep": r.kept(),
                "always": r.auto,
                "keepOnTask": r.kept() && on_task,
            })
        })
        .collect();
    let fields = read.fields();
    let sending = Sending {
        asks: asks.clone(),
        answers,
        passphrase,
        opening: read.opening.filter(|_| !declines),
    };
    let g = group(app, asks);
    g.sending = Some(if declines { Sharing::Decline } else { Sharing::Share });
    g.error = None;
    if declines {
        return deliver(app, sending);
    }
    keep_caret(app, &fields, tx);
    let session = asks[0].session.clone();
    machines::awake(app, &session, move |app, up| match up {
        Ok(()) => seal_all(app, sending, seals),
        Err(e) => failed(app, &sending.asks, sending.opening, e),
    });
}

/// A card's answers on their way, those from other machines still to be sealed.
struct Sending {
    asks: Asks,
    answers: Vec<Value>,
    passphrase: Option<SecretString>,
    opening: Option<String>,
}

/// A row whose value `from` keeps under the name asked for.
struct Seal {
    ask: Arc<Ask>,
    from: String,
}

/// Asks every keeping machine at once. The first to refuse says why, and
/// nothing is sent; what the others answer after it goes nowhere.
fn seal_all(app: &mut App, sending: Sending, seals: Vec<Seal>) {
    if seals.is_empty() {
        return deliver(app, sending);
    }
    let waiting = Arc::new(Mutex::new(Some((sending, seals.len()))));
    for Seal { ask, from } in seals {
        let waiting = waiting.clone();
        let land = move |app: &mut App, sealed, _: &mut Tx| {
            let mut held = waiting.lock().unwrap_or_else(|e| e.into_inner());
            let Some((mut sending, left)) = held.take() else {
                return;
            };
            let reply = match sealed {
                Ok(sealed) => machines::sealed_reply(sealed),
                Err(e) => return failed(app, &sending.asks, sending.opening, e),
            };
            let of = |a: &&mut Value| a["requestId"] == reply["requestId"];
            if let Some(slot) = sending.answers.iter_mut().find(of) {
                *slot = reply;
            }
            if left > 1 {
                *held = Some((sending, left - 1));
            } else {
                deliver(app, sending);
            }
        };
        seal_from(app, &ask.session, &ask.id, &ask.name, &from, &ask.name, land);
    }
}

fn deliver(app: &mut App, sending: Sending) {
    let Sending {
        asks,
        answers,
        passphrase,
        opening,
    } = sending;
    let of = asks.clone();
    // Every row declined, one by one or together.
    let declined = answers.iter().all(|a| a.as_object().is_some_and(|a| a.len() == 1));
    machines::answer(app, &of, declined, answers, passphrase, move |app, done| match done {
        Ok(()) => {
            if let Some(g) = app.part_mut::<State>().groups.get_mut(&asks[0].id) {
                g.fields.values_mut().for_each(|f| f.value.clear());
            }
        }
        Err(e) => failed(app, &asks, opening, e),
    });
}

/// `opening` is the vault the passphrase sent was for.
fn failed(app: &mut App, asks: &Asks, opening: Option<String>, e: String) {
    let wrong = opening.is_some() && e.contains("wrong passphrase");
    let waits = !wrong && opening.is_some_and(|v| note_wait(app, &v, &e));
    let Some(g) = app.part_mut::<State>().groups.get_mut(&asks[0].id) else {
        return;
    };
    if wrong || waits {
        g.wrong = wrong;
    } else {
        g.error = Some(e);
    }
    g.sending = None;
}

/// Return in any of the card's fields. As in a web form, it does nothing
/// while Share can't be pressed.
fn submit(app: &mut App, asks: &Asks, tx: &mut Tx) {
    group(app, asks);
    if Read::of(app, asks, &state(app).groups[&asks[0].id]).ready {
        share(app, asks, false, tx);
    }
}

fn bind(asks: &Asks, e: El, edit: impl for<'a> Fn(&'a mut Group) -> &'a mut SecretInput + 'static) -> El {
    let (of, sends) = (asks.clone(), asks.clone());
    e.on_secret_edit(secret_edit_access(move |app: &mut App| edit(group(app, &of))))
        .on_submit(move |app: &mut App, tx: &mut Tx| submit(app, &sends, tx))
}

/// Puts the caret in the first paste field. Once, as the card first is in the
/// chat being read: a field the reader is already in keeps it.
pub fn take_caret(app: &mut App, asks: &Asks, tx: &mut Tx) {
    if !takes_caret(app, &asks[0].session) || std::mem::replace(&mut group(app, asks).focused, true) {
        return;
    }
    let lands = |a: &&Arc<Ask>| Row::of(app, a, None).pasting();
    if let Some(ask) = asks.iter().find(|a| a.closest.is_none()).filter(lands) {
        tx.focus(input_key(ask), false);
    }
}

pub fn draw(app: &App, asks: Asks) -> El {
    let first = asks[0].clone();
    let fresh = Group::default();
    let g = state(app).groups.get(&first.id).unwrap_or(&fresh);
    let read = Read::of(app, &asks, g);
    let look = app.look();
    let busy = g.sending.is_some();
    let key = format!("secret/{}", first.id);

    let asker = first.task.as_ref().map(Party::task).map(|p| {
        let face = p.face(look, 16.0);
        row().child(bits::asker(look, format!("{key}/asker"), &p, face).shrink())
    });
    let heading = first.label.clone().unwrap_or_else(|| format!("{} secrets", asks.len()));
    let of = asks.clone();
    let title = row()
        .items_start()
        .gap(12.0)
        .child(bits::title(look, &hero::KEY, &heading, false))
        .child(bits::decline(
            look,
            format!("{key}/decline"),
            "Decline",
            busy,
            move |app, tx| {
                share(app, &of, true, tx);
            },
        ));
    let head = col()
        .gap(8.0)
        .children(asker)
        .child(
            col()
                .gap(4.0)
                .child(title)
                .child(bits::reason(look, &key, &first.reason, first.url.as_deref())),
        );

    let rows = read.rows.iter().map(|r| name_row(app, &asks, r, g, busy));
    let of = asks.clone();
    let picker = || {
        let of = of.clone();
        row().child(machine_picker::draw(
            app,
            &first,
            &format!("{key}/machine"),
            &read.vault.choices,
            &read.vault.current,
            busy,
            move |app, place| group(app, &of).place = place,
        ))
    };
    let asks_passphrase = read.opening.is_some() || read.needs_passphrase;
    let above = (read.kept > 0 && asks_passphrase && read.vault.choices.len() > 1).then(&picker);
    let share_button = share_button(app, &asks, &read, g, &key);
    let foot = row().items_center().gap(8.0);
    let foot = if read.opening.is_some() {
        foot.child(unlock_field(app, &asks, &read, g, busy)).child(share_button)
    } else if read.needs_passphrase {
        foot.children(new_passphrase(app, &asks, &g.new_pass, &key, busy))
            .child(share_button)
    } else {
        foot.child(share_button)
            .children((read.kept > 0).then(|| picker().shrink().self_start()))
    };
    let error = match read.wait {
        0 => g.error.clone(),
        wait => Some(too_many_tries(wait)),
    };
    let body = col()
        .gap(12.0)
        .child(bits::tile(look, rows))
        .children(above)
        .child(foot)
        .children(error.map(|e| bits::error(look, &e)));

    if let Some(picking) = asks.iter().find(|a| g.picking.as_ref() == Some(&a.id)) {
        picker::draw(app, &first.id, picking, g, &machine_of(app, &first.session));
    }
    let (mounts, leaves) = (asks.clone(), asks.clone());
    let card = bits::shell(look, 16.0, 12.0, 12.0, 16.0).child(head).child(body);
    bits::frame(
        secret_form(app, card, &read.fields()),
        Some(bits::foot(look, read.life.line())),
    )
    .key(frame_key(&first.id, true))
    .on_mount(move |app: &mut App, tx: &mut Tx| {
        mounted(app, &frame_key(&mounts[0].id, true));
        let st = app.part_mut::<State>();
        mounts.iter().for_each(|a| drop(st.singles.remove(&a.id)));
        read_missing(app);
        take_caret(app, &mounts, tx);
    })
    .on_unmount(move |app: &mut App, _: &mut Tx| {
        shut(app, &leaves);
        unmounted(app, &leaves[0].session, &leaves[0].id, &frame_key(&leaves[0].id, true));
    })
}

fn share_button(app: &App, asks: &Asks, read: &Read, g: &Group, key: &str) -> El {
    let off = g.sending.is_some() || !read.ready;
    let said = if g.sending == Some(Sharing::Share) {
        "Sharing…"
    } else {
        "Share"
    };
    let of = asks.clone();
    pressed(
        bits::waiting(
            bits::main_button(app.look(), format!("{key}/share"), &hero::SHIELD_CHECK, said, off),
            read.wait,
        ),
        off,
        move |app, tx| share(app, &of, false, tx),
    )
}

fn unlock_field(app: &App, asks: &Asks, read: &Read, g: &Group, busy: bool) -> El {
    let of = asks.clone();
    bits::passphrase(
        app.look(),
        &format!("secret/{}/unlock", asks[0].id),
        ["Vault passphrase"; 2],
        &g.unlock,
        g.wrong || read.wait > 0,
        busy,
        |e| {
            bind(asks, e, |g| &mut g.unlock)
                .on_input_change(move |app: &mut App, _: &mut Tx| group(app, &of).wrong = false)
        },
    )
}

fn new_passphrase(app: &App, asks: &Asks, pass: &NewPass, key: &str, busy: bool) -> [El; 2] {
    new_pass_fields(
        app,
        key,
        pass,
        busy,
        |e| bind(asks, e, |g| &mut g.new_pass.passphrase),
        |e| bind(asks, e, |g| &mut g.new_pass.repeat),
    )
}

/// One secret: its name and its own decline, then the field with Save to
/// Vault and Auto beside it. A declined row folds to its name.
fn name_row(app: &App, asks: &Asks, r: &Row, g: &Group, busy: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let ask = &r.ask;
    let key = format!("secret/{}/row", ask.id);
    let said = text(ask.name.clone())
        .key(format!("{key}/name"))
        .font(type_::medium(SM))
        .truncate()
        .grow(1.0)
        .shrink();
    let name = if r.declined {
        said.color(c.muted_foreground).strike(0, ask.name.len(), None)
    } else {
        let (of, a) = (asks.clone(), ask.clone());
        let (pasting, saved) = (r.pasting(), r.reads_saved() && ask.saved_names.len() > 1);
        said.color(c.foreground).pipe_if(!busy, |e| {
            // A press on a label goes to its field.
            e.on_press(move |app: &mut App, tx: &mut Tx| {
                if pasting {
                    tx.focus(input_key(&a), false);
                } else if saved {
                    picker::open(app, &of[0].id, &a);
                }
            })
            .focusable(false)
            .cursor(Cursor::Default)
        })
    };
    let (of, a) = (asks.clone(), ask.clone());
    let end = if r.declined {
        let undo = Button::new(format!("{key}/undo"))
            .label("Undo")
            .variant(Variant::Secondary)
            .size(Size::Xs)
            .disabled(busy)
            .build(look)
            .my(-2.0);
        row()
            .items_center()
            .gap(8.0)
            .child(text("Declined").font(SM).color(c.muted_foreground))
            .child(pressed(undo, busy, move |app, _| field(app, &of, &a).declined = false))
    } else {
        // Nothing is sent until Share, so the agent hears about the whole card at once.
        bits::decline(
            look,
            format!("{key}/decline"),
            &format!("Decline {}", ask.name),
            busy,
            move |app, _| {
                let f = field(app, &of, &a);
                f.declined = true;
                f.filled = false;
                f.value.clear();
            },
        )
    };
    let top = row().items_center().gap(8.0).child(name).child(end);
    let body = (!r.declined).then(|| {
        let toggles = r.from.is_none().then(|| toggles(app, asks, r, &key, busy));
        row()
            .items_center()
            .gap(8.0)
            .pb(4.0)
            .child(control(app, asks, r, g, &key, busy))
            .children(toggles.into_iter().flatten())
    });
    col().key(key).gap(8.0).px(12.0).py(8.0).child(top).children(body)
}

/// Save to Vault and Auto. A row from another machine keeps nothing, so it has neither.
fn toggles(app: &App, asks: &Asks, r: &Row, key: &str, busy: bool) -> [El; 2] {
    let look = app.look();
    let toggle = |name: &str, mark: &'static Icon, tip: &str, on: bool, off: bool, set: fn(&mut Field)| {
        let (of, a) = (asks.clone(), r.ask.clone());
        pressed(
            bits::icon_toggle(look, format!("{key}/{name}"), mark, tip, on, off),
            off,
            move |app, _| set(field(app, &of, &a)),
        )
    };
    let keep = if r.pasting() {
        toggle(
            "keep",
            &hero::LOCK_CLOSED,
            "Save to Vault",
            r.kept(),
            busy || r.auto,
            |f| f.keep = !f.keep,
        )
    } else {
        // Holds Auto in line with the rows above it.
        el().size(32.0, 32.0)
    };
    let auto = toggle(
        "auto",
        &dray::NEW_BOT,
        "Let agents use it without asking you",
        r.auto,
        busy,
        |f| {
            f.auto = !f.auto;
        },
    );
    [keep, auto]
}

/// The masked field, or the saved one it would send.
fn control(app: &App, asks: &Asks, r: &Row, g: &Group, key: &str, busy: bool) -> El {
    let look = app.look();
    let ask = &r.ask;
    let line = row().grow(1.0).shrink().flex_basis(0.0).items_center().gap(8.0);
    if let Some(from) = &r.from {
        let (of, a) = (asks.clone(), ask.clone());
        let paste = pressed(
            bits::quiet(
                look,
                format!("{key}/paste"),
                "Paste a new one",
                bits::LABEL,
                look.c.muted_foreground,
                busy,
            ),
            busy,
            move |app, tx| {
                let f = field(app, &of, &a);
                f.chose_paste = true;
                f.value.clear();
                tx.focus_when_shown(input_key(&a), false);
            },
        );
        return line.child(use_from(app, asks, r, from, key, busy)).child(paste);
    }
    if r.pasting() {
        let back = (ask.closest.is_some() || r.offered.is_some()).then(|| {
            let name = match &r.offered {
                Some(on) => format!("Use from {}", machine_label(app, on)),
                None => "Use saved".into(),
            };
            let (of, a, offered) = (asks.clone(), ask.clone(), r.offered.is_some());
            pressed(
                bits::back_arrow(look, format!("{key}/back"), &name, busy),
                busy,
                move |app, _| {
                    let f = field(app, &of, &a);
                    f.value.clear();
                    if offered {
                        f.chose_paste = false;
                    } else {
                        f.pasting = false;
                    }
                },
            )
        });
        let empty = crate::state::masked();
        let edit = g.fields.get(&ask.id).map_or(&empty, |f| &f.value);
        let (of, a) = (asks.clone(), ask.clone());
        let (typed, on, sends) = (asks.clone(), ask.clone(), asks.clone());
        let input = Input {
            placeholder: "Paste the value",
            masked: true,
            busy,
            ..Input::new(input_key(ask), &ask.name, edit)
        }
        .build(
            look,
            |e| {
                e.on_edit(move |app: &mut App| &mut field(app, &of, &a).value)
                    .on_input_change(move |app: &mut App, _: &mut Tx| {
                        let f = field(app, &typed, &on);
                        f.filled = !f.value.text.trim().is_empty();
                    })
                    .on_submit(move |app: &mut App, tx: &mut Tx| submit(app, &sends, tx))
            },
            None,
        );
        return line.children(back).child(input);
    }
    let many = ask.saved_names.len() > 1;
    let (lead, a) = (asks[0].id.clone(), ask.clone());
    let saved = bits::saved_pick(look, format!("{key}/saved"), &r.pick, many)
        .grow(1.0)
        .flex_basis(0.0);
    let saved = if many && !busy {
        reachable(saved)
            .cursor(Cursor::Pointer)
            .on_press(move |app: &mut App, _: &mut Tx| picker::open(app, &lead, &a))
    } else {
        saved.disabled(true)
    };
    let (of, a) = (asks.clone(), ask.clone());
    let paste = pressed(
        bits::quiet(
            look,
            format!("{key}/paste"),
            "Paste a new one",
            bits::LABEL,
            look.c.muted_foreground,
            busy,
        ),
        busy,
        move |app, tx| {
            field(app, &of, &a).pasting = true;
            tx.focus_when_shown(input_key(&a), false);
        },
    );
    line.child(saved).child(paste)
}

/// "Use from X", a menu of the machines holding it where there are several.
fn use_from(app: &App, asks: &Asks, r: &Row, from: &str, key: &str, busy: bool) -> El {
    let holders = holders(app, &server_of_session(app, &r.ask.session), &r.ask.name);
    let many = holders.len() > 1;
    let key = format!("{key}/from");
    let name = format!("Use from {}", machine_label(app, from));
    let shape = bits::field_shaped(app.look(), key.clone(), machines::mark(app, from), &name, many, false).w(272.0);
    if !many {
        return shape;
    }
    if app.menu(&key).is_some() {
        let rows = holders.iter().map(|h| {
            let (of, a, to) = (asks.clone(), r.ask.clone(), h.clone());
            let mark = (machines::mark(app, h), 16.0);
            let (name, off) = (machine_label(app, h), locked(app, h));
            machine_row(app, mark, &name, h == from, off, None, move |app| {
                field(app, &of, &a).source = Some(to.clone());
            })
        });
        machine_menu(app, &key, rows.collect());
    }
    let shape = shape
        .label(format!("{name}, or pick another machine"))
        .cursor(Cursor::Pointer)
        .pipe_if(busy, |e| e.disabled(true).dim(0.5));
    drops(shape, key.clone(), key, busy)
}
