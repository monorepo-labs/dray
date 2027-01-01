//! `SignInRequest.tsx`: an agent asking the reader to sign in somewhere. The
//! secret card's shell, with Open and Done in place of a field.

use std::sync::Arc;
use std::time::Duration;

use rune::{Align, Cursor, El, TextStyle, Tx, col, el, icon, row, text};
use ui_base::dray_core::events::SignIn;
use ui_base::icons::hero;
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, error_text, fade, json, type_};

use ui_vault::{keep_caret, secret_form};

use crate::ask::Ask;
use crate::bits::{self, Input, Party, SM, card_fill, host, pressed, state};
use crate::machines;
use crate::state::{SignAnswer, SignInCard, State, frame_key, mounted, takes_caret, unmounted};

/// How long Copy says it did.
pub const COPIED: Duration = Duration::from_millis(1600);

/// How long Open says the code is copied before the browser covers it.
pub const READ: Duration = Duration::from_millis(700);

fn card<'a>(app: &'a mut App, ask: &Ask) -> &'a mut SignInCard {
    app.part_mut::<State>().sign_in(&ask.id)
}

fn code_key(ask: &Ask) -> String {
    format!("secret/{}/value", ask.id)
}

/// Puts the caret in the code field, once each time its chat is come to.
pub fn take_caret(app: &mut App, ask: &Ask, tx: &mut Tx) {
    let takes = takes_caret(app, &ask.session) && ask.sign_in.as_ref().is_some_and(|s| s.paste);
    let visit = Some(app.part_mut::<State>().visit);
    if std::mem::replace(&mut card(app, ask).focused, visit) != visit && takes {
        tx.focus(code_key(ask), false);
    }
}

fn send(app: &mut App, ask: &Arc<Ask>, answer: SignAnswer, tx: &mut Tx) {
    let c = card(app, ask);
    let code = c.code.text.trim().to_string();
    if c.sending.is_some() || (answer == SignAnswer::Send && code.is_empty()) {
        return;
    }
    c.sending = Some(answer);
    c.error = None;
    if answer == SignAnswer::Send {
        keep_caret(app, &[code_key(ask)], tx);
    }
    let id = &ask.id;
    let reply = match answer {
        SignAnswer::Done => json!({ "requestId": id, "done": true }),
        SignAnswer::Send => json!({ "requestId": id, "value": code }),
        SignAnswer::Decline => json!({ "requestId": id }),
    };
    let of = ask.clone();
    let server = app.wire().server_of_session(&ask.session);
    let args = json!({ "sessionId": ask.session, "answers": [reply] });
    app.call_to(Some(&server), machines::ANSWER, args, move |app, done, _| {
        let Some(c) = app.part_mut::<State>().sign_ins.get_mut(&of.id) else {
            return;
        };
        match done {
            Ok(_) => c.code.clear(),
            Err(e) => {
                c.error = Some(error_text(&e));
                c.sending = None;
            }
        }
    });
}

/// Opens the page, a code the card shows copied first and said to be.
fn open(app: &mut App, ask: &Arc<Ask>, tx: &mut Tx) {
    let code = ask.sign_in.as_ref().filter(|s| !s.paste).and_then(|s| s.code.clone());
    let Some(code) = code else {
        return browse(app, ask, tx);
    };
    if std::mem::replace(&mut card(app, ask).opening, true) {
        return;
    }
    let of = ask.clone();
    copy_then(app, ask, &code, tx, move |app, copied, tx| {
        if let Some(c) = held(app, &of) {
            c.said = copied.then_some(c.copies);
        }
        if !copied {
            return browse(app, &of, tx);
        }
        bits::after(app, READ, move |app, tx| browse(app, &of, tx));
    });
}

/// The card's state while it has any: none is made for a card already gone.
fn held<'a>(app: &'a mut App, ask: &Ask) -> Option<&'a mut SignInCard> {
    app.part_mut::<State>().sign_ins.get_mut(&ask.id)
}

/// The system browser, never the session's: the agent can drive that one.
fn browse(app: &mut App, ask: &Arc<Ask>, tx: &mut Tx) {
    let url = ask.url.clone().unwrap_or_default();
    let (of, failed) = (ask.clone(), format!("Couldn't open {}", host(&url)));
    let said = failed.clone();
    let asked = tx.open_url_then(&bits::openable(&url), move |app: &mut App, opened, _: &mut Tx| {
        if opened.is_err()
            && let Some(c) = held(app, &of)
        {
            c.error = Some(said);
        }
    });
    if let Some(c) = held(app, ask) {
        c.opening = false;
        if asked.is_err() {
            c.error = Some(failed);
        }
    }
}

fn copy(app: &mut App, ask: &Arc<Ask>, code: &str, tx: &mut Tx) {
    copy_then(app, ask, code, tx, |_, _, _| {});
}

/// Copies the code and checks Copy, then runs `then` with whether it did.
fn copy_then(
    app: &mut App,
    ask: &Arc<Ask>,
    code: &str,
    tx: &mut Tx,
    then: impl FnOnce(&mut App, bool, &mut Tx) + 'static,
) {
    // Made here where a second drawing of the card took it along as it left.
    card(app, ask);
    let of = ask.clone();
    tx.copy_then(code, move |app: &mut App, wrote, tx: &mut Tx| {
        if let Err(e) = wrote {
            // No check mark is the honest answer; a button has nowhere to say why.
            log::warn!("failed to copy: {e:?}");
            return then(app, false, tx);
        }
        if let Some(c) = held(app, &of) {
            c.copies += 1;
            let this = c.copies;
            c.copied = Some(this);
            bits::after(app, COPIED, move |app, _| {
                if let Some(c) = held(app, &of) {
                    c.copied = c.copied.filter(|n| *n != this);
                    c.said = c.said.filter(|n| *n != this);
                }
            });
        }
        then(app, true, tx);
    });
}

pub fn draw(app: &App, ask: Arc<Ask>, sign_in: &SignIn) -> El {
    let fresh = SignInCard::default();
    let c = state(app).sign_ins.get(&ask.id).unwrap_or(&fresh);
    let look = app.look();
    let busy = c.sending.is_some();
    let key = format!("secret/{}", ask.id);

    let of = ask.clone();
    let decline = bits::decline(look, format!("{key}/decline"), "Decline", busy, move |app, tx| {
        send(app, &of, SignAnswer::Decline, tx);
    });
    let title = |cross: Option<El>| {
        row()
            .items_start()
            .gap(12.0)
            .child(bits::title(
                look,
                &hero::ARROW_RIGHT_END_ON_RECTANGLE,
                &format!("Sign in to {}", sign_in.service),
                false,
            ))
            .children(cross)
    };
    let (asker, title) = match ask.task.as_ref().map(Party::task) {
        Some(p) => {
            // Its box holds the text line; the face is drawn a step larger in it.
            let face = p.face(look, 16.0).scale(1.18);
            let who = bits::asker(look, format!("{key}/asker"), &p, face).grow(1.0).shrink();
            (
                Some(row().items_center().gap(12.0).child(who).child(decline)),
                title(None),
            )
        }
        None => (None, title(Some(decline))),
    };
    let reason = text(ask.reason.clone()).font(SM).color(look.c.muted_foreground).wrap();
    let head = col()
        .gap(12.0)
        .children(asker)
        .child(col().gap(6.0).child(title).child(reason));

    let body = if sign_in.paste {
        steps(app, &ask, sign_in, c, &key)
    } else if let Some(code) = &sign_in.code {
        col()
            .gap(12.0)
            .child(code_tile(app, &ask, code, c, &key))
            .child(actions(app, &ask, c, &key))
    } else {
        actions(app, &ask, c, &key)
    };
    let error = c.error.as_ref().map(|e| {
        let e = bits::error(look, e);
        if sign_in.paste { e.mt(-12.0).mb(12.0) } else { e }
    });
    // The steps tile sits 4px off the card's foot as off its sides.
    let foot = if sign_in.paste { 4.0 } else { 16.0 };
    let (mounts, leaves) = (ask.clone(), ask.clone());
    let card = bits::shell(look, 18.0, 18.0, 14.0, foot)
        .child(head)
        .child(body)
        .children(error);
    bits::frame(secret_form(app, card, &[code_key(&ask)]), None)
        .key(frame_key(&ask.id, false))
        .on_mount(move |app: &mut App, tx: &mut Tx| {
            mounted(app, &frame_key(&mounts.id, false));
            take_caret(app, &mounts, tx);
        })
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            unmounted(app, &leaves.session, &leaves.id, &frame_key(&leaves.id, false));
        })
}

/// A grey small button that opens the page, 32px tall. `copied` has it say
/// the code is, before the browser opens.
fn open_button(app: &App, ask: &Arc<Ask>, said: &str, copied: bool, busy: bool, key: &str) -> El {
    let look = app.look();
    let (mark, said) = if copied {
        (&hero::CHECK, "Code copied")
    } else {
        (&hero::ARROW_TOP_RIGHT_ON_SQUARE, said)
    };
    let ink = look.var("--secondary-foreground");
    let of = ask.clone();
    let b = Button::new(format!("{key}/open"))
        .name(said)
        .size(Size::Sm)
        .variant(Variant::Secondary)
        .trailing(
            row()
                .items_center()
                .gap(4.0)
                .shrink()
                .child(icon(mark, 16.0).color(ink))
                .child(text(said.to_string()).font(bits::LABEL).color(ink).truncate().shrink()),
        )
        .disabled(busy)
        .build(look)
        .h(32.0);
    pressed(b, busy, move |app, tx| open(app, &of, tx))
}

/// Open and Done share the row, each half a target big enough to hit.
fn actions(app: &App, ask: &Arc<Ask>, c: &SignInCard, key: &str) -> El {
    let busy = c.sending.is_some();
    let site = host(ask.url.as_deref().unwrap_or_default());
    let said = if c.sending == Some(SignAnswer::Done) {
        "Done…"
    } else {
        "Done"
    };
    let of = ask.clone();
    let done = pressed(
        bits::main_button(app.look(), format!("{key}/done"), &hero::CHECK, said, busy),
        busy,
        move |app, tx| send(app, &of, SignAnswer::Done, tx),
    );
    row()
        .gap(8.0)
        .child(
            open_button(app, ask, &format!("Open {site}"), c.said.is_some(), busy, key)
                .grow(1.0)
                .flex_basis(0.0)
                .shrink(),
        )
        .child(done.grow(1.0).flex_basis(0.0).shrink())
}

/// The device code, big, copied by a press on it or on Copy.
fn code_tile(app: &App, ask: &Arc<Ask>, code: &str, c: &SignInCard, key: &str) -> El {
    const CODE: TextStyle = TextStyle {
        line_height: 32.0,
        tracking: 1.2,
        features: "tnum",
        ..TextStyle::new(20.0, 500.0)
    };
    let look = app.look();
    let ink = look.var("--secondary-foreground");
    let copied = c.copied.is_some();
    let mark = if copied {
        &hero::CHECK
    } else {
        &hero::DOCUMENT_DUPLICATE
    };
    let (of, said) = (ask.clone(), code.to_string());
    let button = Button::new(format!("{key}/copy"))
        .name("Copy")
        .size(Size::Icon)
        .variant(Variant::Secondary)
        .trailing(icon(mark, 16.0).color(ink))
        .build(look)
        .help(if copied { "Copied" } else { "Copy" })
        .focusable(true)
        .press_on_return()
        .on_press(move |app: &mut App, tx: &mut Tx| copy(app, &of, &said, tx));
    let (of, said) = (ask.clone(), code.to_string());
    let shown = text(code.to_string())
        .key(format!("{key}/code"))
        .role("button")
        .label(format!("Copy {code}"))
        .focusable(true)
        .press_on_return()
        .font(CODE)
        .color(look.c.foreground)
        .align(Align::Center)
        .wrap_anywhere()
        .grow(1.0)
        .flex_basis(0.0)
        .shrink()
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, tx: &mut Tx| copy(app, &of, &said, tx));
    row()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(16.0)
        .fill(look.var("--veil-raised"))
        // Holds the code centred against Copy on the other side.
        .child(el().size(32.0, 32.0))
        .child(shown)
        .child(button)
}

/// Open the page, then paste the code it shows.
fn steps(app: &App, ask: &Arc<Ask>, sign_in: &SignIn, c: &SignInCard, key: &str) -> El {
    let look = app.look();
    let busy = c.sending.is_some();
    let line = || row().items_center().gap(8.0).px(12.0).py(8.0);
    let site = host(ask.url.as_deref().unwrap_or_default());
    let first = line()
        .child(step(app, 1))
        .child(
            text(site)
                .font(SM)
                .color(look.c.foreground)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(open_button(app, ask, "Open", false, busy, key));

    let (of, sends) = (ask.clone(), ask.clone());
    let field = Input {
        placeholder: "Paste the code",
        busy,
        invalid: c.error.is_some(),
        fill: (!look.dark).then(|| card_fill(look)),
        ..Input::new(code_key(ask), &format!("Code from {}", sign_in.service), &c.code)
    }
    .build(
        look,
        |e| {
            e.on_edit(move |app: &mut App| &mut card(app, &of).code)
                .on_submit(move |app: &mut App, tx: &mut Tx| send(app, &sends, SignAnswer::Send, tx))
        },
        None,
    );
    let off = busy || c.code.text.trim().is_empty();
    let said = if c.sending == Some(SignAnswer::Send) {
        "Sending…"
    } else {
        "Send"
    };
    let of = ask.clone();
    let send_button = pressed(
        bits::main_button(look, format!("{key}/send"), &hero::CHECK, said, off),
        off,
        move |app, tx| send(app, &of, SignAnswer::Send, tx),
    );
    let second = line().child(step(app, 2)).child(field).child(send_button);
    bits::tile(look, [first, second])
}

/// A step's number: greys, no white and no shadow.
fn step(app: &App, n: u8) -> El {
    let c = &app.look().c;
    row()
        .size(20.0, 20.0)
        .center()
        .radius(10.0)
        .fill(fade(c.foreground, 0.08))
        .a11y_hidden()
        .child(
            text(n.to_string())
                .font(type_::medium(type_::XS))
                .color(c.muted_foreground),
        )
}
