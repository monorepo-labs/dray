//! Signs an agent in on a server through the agent's own login, run there
//! (`AgentSignIn.tsx`): Claude's and Antigravity's link and pasted code, or a
//! device code for the rest. Where the agent takes an API key, the choice of
//! method comes first. A machine asleep is woken before it, and an agent it
//! lacks is installed. The login lands in the agent's own store on that machine;
//! Dray never sees it.
//!
//! Each screen that can sign an agent in has a dialog of its own, by name. What
//! React does in effects happens here as the things they watch change.

use std::collections::HashMap;
use std::rc::Rc;

use rune::{El, OpenUrlError, TextEdit, TextStyle, Tx, col, row, text};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Dialog, Input, Size, Variant, grow, spinner};
use ui_base::{App, Reply, Value, error_text, json, radius, type_};
use ui_vault::{keep_caret, secret_field, secret_form};

use crate::failure::failure_line;
use crate::machines::{call, machines, name};
use crate::method::{Act, KeyPick, PickAt, choices, sign_in_choice, want_choices};
use crate::wire::read;
use crate::{Failure, LoginStart, SignInAgent};

/// Told whether the agent was signed in, and the failure on screen when the
/// reader gave up.
pub type OnClose = Rc<dyn Fn(&mut App, bool, Option<Failure>, &mut Tx)>;

/// Told of a login that failed, as it happens.
pub type OnFail = Rc<dyn Fn(&mut App, &Failure)>;

/// Fresh codes one opening of the sign-in asks for on its own.
const FRESH_CODES: u32 = 5;

#[derive(Default)]
struct Dialogs {
    open: HashMap<String, SignIn>,
    /// Numbers each run, so a reply to one since dropped is known by it.
    runs: u64,
}

#[derive(Default)]
pub(crate) struct SignIn {
    server: String,
    /// The agent to sign in. None while the dialog is shut.
    agent: Option<SignInAgent>,
    on_close: Option<OnClose>,
    on_fail: Option<OnFail>,
    pub(crate) start: Option<LoginStart>,
    /// What runs before the login can start: the wake, then any install.
    pub(crate) step: Option<String>,
    pub(crate) code: TextEdit,
    pub(crate) busy: bool,
    pub(crate) copied: bool,
    pub(crate) error: Option<Failure>,
    /// The login ended well, so there is none to cancel.
    done: bool,
    pub(crate) pick: KeyPick,
    /// The machine is ready for either method: awake, with the agent on it. A
    /// key saved for an agent it lacks would leave a bot that can't run it.
    pub(crate) ready: bool,
    /// The run getting the machine ready, and the one signing in.
    preparing: Option<u64>,
    login: Option<u64>,
    /// The last login's cancel, until the server answers it. The next one waits
    /// for that, or the cancel could end it instead.
    cancelling: Option<u64>,
}

impl SignIn {
    fn keyed(&self) -> bool {
        self.pick.method.is_some()
    }
}

pub(crate) fn dialog<'a>(app: &'a mut App, id: &str) -> Option<&'a mut SignIn> {
    app.part_mut::<Dialogs>().open.get_mut(id)
}

fn next_run(app: &mut App) -> u64 {
    let dialogs = app.part_mut::<Dialogs>();
    dialogs.runs += 1;
    dialogs.runs
}

/// Opens `id`'s dialog on `agent`'s sign-in on `server`. [`float`] draws it.
///
/// As in React, a dialog kept mounted opens again with the "Installing" line of
/// an install it was closed on. A screen that mounts one only while signing in
/// calls [`forget`] in `on_close`.
pub fn open(
    app: &mut App,
    id: &str,
    server: &str,
    agent: SignInAgent,
    on_close: impl Fn(&mut App, bool, Option<Failure>, &mut Tx) + 'static,
) {
    open_as(app, id, server, agent, Rc::new(on_close), None);
}

/// [`open`], with a login's failure told as it happens too: a reader may quit
/// over the error rather than close it.
pub fn open_telling(
    app: &mut App,
    id: &str,
    server: &str,
    agent: SignInAgent,
    on_close: impl Fn(&mut App, bool, Option<Failure>, &mut Tx) + 'static,
    on_fail: impl Fn(&mut App, &Failure) + 'static,
) {
    open_as(app, id, server, agent, Rc::new(on_close), Some(Rc::new(on_fail)));
}

fn open_as(app: &mut App, id: &str, server: &str, agent: SignInAgent, on_close: OnClose, on_fail: Option<OnFail>) {
    end_login(app, id);
    let it = app.part_mut::<Dialogs>().open.entry(id.into()).or_default();
    it.server = server.into();
    it.agent = Some(agent);
    it.on_close = Some(on_close);
    it.on_fail = on_fail;
    it.pick = KeyPick::default();
    it.start = None;
    it.code = TextEdit::new("");
    if let Some(harness) = agent.harness() {
        want_choices(app, harness);
    }
    prepare(app, id);
}

/// Whether `id`'s dialog is up.
pub fn is_open(app: &App, id: &str) -> bool {
    shown(app, id).is_some()
}

/// Forgets `id`'s dialog as the screen it belongs to goes, ending any login it
/// left waiting. Nothing is told.
pub fn forget(app: &mut App, id: &str) {
    end_login(app, id);
    shut_menus(app, id);
    app.part_mut::<Dialogs>().open.remove(id);
}

fn shut_menus(app: &mut App, id: &str) {
    let menus = format!("sign-in/{id}/");
    app.menu.take_if(|menu| menu.id.starts_with(&menus));
}

/// Changes what is picked in `id`'s dialog, as its own controls do.
pub fn pick(app: &mut App, id: &str, change: impl FnOnce(&mut KeyPick)) {
    if let Some(it) = dialog(app, id) {
        change(&mut it.pick);
        picked(app, id);
    }
}

pub(crate) fn close(app: &mut App, id: &str, signed_in: bool, tx: &mut Tx) {
    end_login(app, id);
    let Some(it) = dialog(app, id) else { return };
    let failure = it.error.clone().filter(|_| !signed_in);
    let on_close = it.on_close.clone();
    it.agent = None;
    it.pick = KeyPick::default();
    it.preparing = None;
    shut_menus(app, id);
    if let Some(on_close) = on_close {
        on_close(app, signed_in, failure, tx);
    }
}

/// Wakes the machine and installs the agent where either is wanted, then
/// starts the login.
fn prepare(app: &mut App, id: &str) {
    let run = next_run(app);
    let Some(it) = dialog(app, id) else { return };
    it.ready = false;
    it.error = None;
    it.preparing = Some(run);
    let server = it.server.clone();
    let machines = machines(app);
    if !(machines.asleep)(app, &server) {
        return find_agent(app, id, run);
    }
    if let Some(it) = dialog(app, id) {
        it.step = Some("Starting".into());
    }
    let (id, on) = (id.to_string(), server.clone());
    let woken = move |app: &mut App, reply: Reply, _: &mut Tx| {
        let Some(it) = preparing(app, &id, run) else { return };
        it.step = None;
        match reply {
            Ok(_) => find_agent(app, &id, run),
            Err(e) => {
                let said = format!("Couldn't start {}: {}", name(app, &on), error_text(&e));
                if let Some(it) = dialog(app, &id) {
                    it.error = Some(Failure::Said(said));
                }
            }
        }
    };
    (machines.wake)(app, &server, false, Box::new(woken));
}

fn preparing<'a>(app: &'a mut App, id: &str, run: u64) -> Option<&'a mut SignIn> {
    dialog(app, id).filter(|it| it.preparing == Some(run))
}

/// Asked only for an agent the machine may lack: it costs a probe there, and
/// the install is the vendor's own script, a minute or more. Claude Code and
/// Codex are on most, so only where the machine has said otherwise.
fn find_agent(app: &mut App, id: &str, run: u64) {
    let Some(it) = preparing(app, id, run) else { return };
    let (id, server) = (id.to_string(), it.server.clone());
    let harness = it.agent.and_then(SignInAgent::harness);
    let usual = |h| matches!(h, Harness::ClaudeCode | Harness::Codex);
    let lacks = |h| !usual(h) || app.store.missing_on(&server, h).is_some();
    let Some(harness) = harness.filter(|h| lacks(*h)) else {
        return ready(app, &id, run);
    };
    call(
        app,
        &server.clone(),
        "agent_availability",
        json!({}),
        move |app, reply, _| {
            let missing = reply.is_ok_and(|all| {
                let ours = all
                    .as_array()
                    .and_then(|all| all.iter().find(|a| a["harness"] == json!(harness)));
                ours.is_some_and(|a| a["available"] == Value::Bool(false))
            });
            let Some(it) = preparing(app, &id, run) else { return };
            if !missing {
                return ready(app, &id, run);
            }
            it.step = Some(format!("Installing {}", harness.label()));
            let args = json!({ "harness": harness });
            call(app, &server.clone(), "install_agent", args, move |app, reply, _| {
                let Some(it) = preparing(app, &id, run) else { return };
                it.step = None;
                match reply {
                    Ok(_) => ready(app, &id, run),
                    Err(e) => it.error = Some(Failure::newer(&e, &server)),
                }
            });
        },
    );
}

fn ready(app: &mut App, id: &str, run: u64) {
    if let Some(it) = preparing(app, id, run) {
        it.ready = true;
        start_login(app, id);
    }
}

/// Starts the agent's own login, where the machine is ready and no key was picked.
fn start_login(app: &mut App, id: &str) {
    let run = next_run(app);
    let Some(it) = dialog(app, id) else { return };
    let Some(agent) = it.agent.filter(|_| it.ready && !it.keyed() && it.login.is_none()) else {
        return;
    };
    it.login = Some(run);
    it.done = false;
    it.start = None;
    // In place, so the field keeps its focus.
    it.code.clear();
    it.copied = false;
    it.error = None;
    if it.cancelling.is_none() {
        begin_login(app, id, agent, run);
    }
}

fn begin_login(app: &mut App, id: &str, agent: SignInAgent, run: u64) {
    let Some(it) = signing_in(app, id, run) else { return };
    let (id, server) = (id.to_string(), it.server.clone());
    ask_login(app, &server.clone(), agent, move |app, started, tx| {
        let Some(it) = signing_in(app, &id, run) else { return };
        match started {
            Ok(start) => it.start = Some(start),
            Err(failure) => return failed(app, &id, failure),
        }
        if !agent.pastes() {
            wait(app, id, server, run, FRESH_CODES, tx);
        }
    });
}

fn ask_login(
    app: &mut App,
    server: &str,
    agent: SignInAgent,
    then: impl FnOnce(&mut App, Result<LoginStart, Failure>, &mut Tx) + Send + 'static,
) {
    let args = json!({ "agent": agent.wire_name() });
    let on = server.to_string();
    call(app, server, "agent_login_start", args, move |app, reply, tx| {
        let started = reply
            .map(|start| read(start).unwrap_or_default())
            .map_err(|e| Failure::newer(&e, &on));
        then(app, started, tx);
    });
}

fn signing_in<'a>(app: &'a mut App, id: &str, run: u64) -> Option<&'a mut SignIn> {
    dialog(app, id).filter(|it| it.login == Some(run))
}

fn failed(app: &mut App, id: &str, failure: Failure) {
    let Some(it) = dialog(app, id) else { return };
    it.error = Some(failure.clone());
    if let Some(on_fail) = it.on_fail.clone() {
        on_fail(app, &failure);
    }
}

/// A device flow ends on the agent's own page. The server holds each ask for a
/// while, then says "not yet". `fresh` is how many more codes it may ask for.
fn wait(app: &mut App, id: String, server: String, run: u64, fresh: u32, _: &mut Tx) {
    call(
        app,
        &server.clone(),
        "agent_login_wait",
        json!({}),
        move |app, reply, tx| {
            let Some(it) = signing_in(app, &id, run) else { return };
            match reply {
                Ok(Value::Bool(true)) => {
                    it.done = true;
                    close(app, &id, true, tx);
                }
                Ok(_) => wait(app, id, server, run, fresh, tx),
                Err(e) => {
                    let ended = Failure::newer(&e, &server);
                    match fresh.checked_sub(1) {
                        Some(left) => again(app, id, server, run, left, ended),
                        None => failed(app, &id, ended),
                    }
                }
            }
        },
    );
}

/// One dropped connection or a lapsed code ends the agent's wait, so a fresh
/// code takes its place rather than an error to start over from. `ended` shows
/// where the server says another would end the same way, or is too old to say.
fn again(app: &mut App, id: String, server: String, run: u64, left: u32, ended: Failure) {
    let Some(it) = signing_in(app, &id, run) else { return };
    let Some(agent) = it.agent else { return };
    let before = it.start.take();
    it.copied = false;
    let args = json!({ "agent": agent.wire_name() });
    call(
        app,
        &server.clone(),
        "agent_login_again",
        args,
        move |app, reply, tx| {
            let Some(it) = signing_in(app, &id, run) else { return };
            let fresh = match reply.map_err(|e| Failure::newer(&e, &server)) {
                Ok(fresh) => read::<Option<LoginStart>>(fresh).flatten(),
                Err(Failure::TooOld { .. }) => None,
                Err(failure) => return failed(app, &id, failure),
            };
            match fresh {
                Some(start) => {
                    it.start = Some(start);
                    wait(app, id, server, run, left, tx);
                }
                None => {
                    it.start = before;
                    failed(app, &id, ended);
                }
            }
        },
    );
}

/// A sign-in left open keeps the agent waiting on that machine.
fn end_login(app: &mut App, id: &str) {
    let run = next_run(app);
    let Some(it) = dialog(app, id) else { return };
    if it.login.take().is_none() {
        return;
    }
    it.busy = false;
    if it.done {
        return;
    }
    it.cancelling = Some(run);
    let (id, server) = (id.to_string(), it.server.clone());
    call(app, &server, "agent_login_cancel", json!({}), move |app, _, _| {
        let Some(it) = dialog(app, &id).filter(|it| it.cancelling == Some(run)) else {
            return;
        };
        it.cancelling = None;
        if let Some((agent, next)) = it.agent.zip(it.login) {
            begin_login(app, &id, agent, next);
        }
    });
}

/// Moves between the login and the key as the method picked says.
fn picked(app: &mut App, id: &str) {
    if dialog(app, id).is_some_and(|it| it.keyed()) {
        end_login(app, id);
    } else {
        start_login(app, id);
    }
}

/// Starts again on a server that has updated.
pub(crate) fn restart(app: &mut App, id: &str) {
    end_login(app, id);
    prepare(app, id);
}

pub(crate) fn submit(app: &mut App, id: &str) {
    let Some(it) = dialog(app, id) else { return };
    if it.keyed() {
        return save_key(app, id);
    }
    let code = it.code.text.trim().to_string();
    if code.is_empty() || it.busy {
        return;
    }
    let Some(run) = it.login else { return };
    it.busy = true;
    it.error = None;
    let (id, server, agent) = (id.to_string(), it.server.clone(), it.agent);
    let args = json!({ "code": code });
    call(
        app,
        &server.clone(),
        "agent_login_finish",
        args,
        move |app, reply, tx| {
            let Some(it) = dialog(app, &id) else { return };
            // Shut or started again since: its answer is no longer this login's.
            let ours = it.login == Some(run);
            let Err(e) = reply else {
                if ours {
                    (it.done, it.busy) = (true, false);
                } else if it.login.is_some() {
                    return;
                }
                return close(app, &id, true, tx);
            };
            if !ours {
                return;
            }
            it.busy = false;
            let refused = Failure::newer(&e, &server);
            it.error = Some(refused.clone());
            // Claude takes one code per link: a fresh link for the next try.
            it.start = None;
            it.code.clear();
            let Some(agent) = agent else { return };
            ask_login(app, &server, agent, move |app, started, _| {
                let error = match started {
                    Ok(start) => {
                        if let Some(it) = signing_in(app, &id, run) {
                            it.start = Some(start);
                        }
                        return;
                    }
                    Err(Failure::Said(again)) => Failure::Said(format!("{} · {again}", refused.words(app))),
                    Err(old) => old,
                };
                if let Some(it) = signing_in(app, &id, run) {
                    it.error = Some(error);
                }
            });
        },
    );
}

fn save_key(app: &mut App, id: &str) {
    let Some(harness) = dialog(app, id).and_then(|it| it.agent?.harness()) else {
        return;
    };
    let choices = choices(app, Some(harness));
    let Some(it) = dialog(app, id) else { return };
    let Some(method) = it.pick.method.clone() else { return };
    if !it.ready || !it.pick.ready(&choices) || it.busy {
        return;
    }
    it.busy = true;
    it.error = None;
    let args = json!({
        "harness": harness,
        "provider": it.pick.provider,
        "auth": method.id,
        "key": it.pick.key.text.trim(),
    });
    let (id, server) = (id.to_string(), it.server.clone());
    call(app, &server, "add_agent_account", args, move |app, reply, tx| {
        let Some(it) = dialog(app, &id) else { return };
        it.busy = false;
        match reply {
            Ok(_) => {
                it.done = true;
                close(app, &id, true, tx);
            }
            Err(e) => it.error = Some(Failure::said(&e)),
        }
    });
}

fn shown<'a>(app: &'a App, id: &str) -> Option<&'a SignIn> {
    let it = app.part::<Dialogs>()?.open.get(id)?;
    it.agent.is_some().then_some(it)
}

/// Puts `id`'s dialog over the window while it is open. Call it after anything
/// it must cover.
pub fn float(app: &App, id: &str) {
    let Some(it) = shown(app, id) else { return };
    let Some(agent) = it.agent else { return };
    let look = app.look();
    let (label, device, keyed) = (agent.label(), !agent.pastes(), it.keyed());
    let key = |part: &str| format!("sign-in/{id}/{part}");
    let choices = choices(app, agent.harness());

    let (on_pick, on_submit) = (id.to_string(), id.to_string());
    // The one secret field the form can show.
    let fields = match keyed {
        true => vec![key("choice/key/text")],
        false => vec![key("code/text")],
    };
    let of = fields.clone();
    let send: Act = Rc::new(move |app, tx| {
        keep_caret(app, &of, tx);
        submit(app, &on_submit);
    });
    let changed: Act = Rc::new(move |app, _| picked(app, &on_pick));
    let mine = id.to_string();
    let at: PickAt = Rc::new(move |app| dialog(app, &mine).map(|it| &mut it.pick));
    let methods = sign_in_choice(app, &key("choice"), &choices, &it.pick, at, changed, send.clone());
    let mut form = col().w_full().gap(12.0).children(methods);

    if let Some(code) = it.start.as_ref().and_then(|s| s.code.as_ref())
        && device
        && !keyed
    {
        form = form.child(device_code(app, id, &key("copy"), code, it.copied));
    }
    if let Some(step) = &it.step {
        let ink = look.c.muted_foreground;
        form = form.child(
            row()
                .gap(8.0)
                .items_center()
                .child(spinner(14.0, ink))
                .child(text(step.clone()).font(type_::UI).color(ink)),
        );
    }
    if !keyed {
        let url = it.start.as_ref().map(|s| s.url.clone());
        let open = Button::new(key("open"))
            .label(format!("Open {label}"))
            .variant(if device { Variant::Default } else { Variant::Outline })
            .icon(&lucide::ARROW_UP_RIGHT)
            .spinning(url.is_none())
            .icon_size(if url.is_none() { 14.0 } else { 16.0 })
            .disabled(url.is_none())
            .build(look)
            .w_full();
        let mine = id.to_string();
        form = form.child(open.on_press(move |app: &mut App, tx: &mut Tx| {
            if let Some(url) = &url {
                open_page(app, &mine, url, tx);
            }
        }));
        if !device {
            form = form.child(code_field(app, id, &key("code"), it, send.clone()));
        }
    }
    let again = id.to_string();
    form = form.children(failure_line(app, &key("failure"), it.error.as_ref(), move |app, _| {
        restart(app, &again)
    }));

    let mut foot = row().w_full().items_center().gap(8.0);
    if !keyed && device && it.start.is_some() && it.error.is_none() {
        foot = foot.child(spinner(14.0, look.c.muted_foreground));
    }
    let shut = id.to_string();
    let cancel = Button::new(key("cancel"))
        .label("Cancel")
        .variant(Variant::Outline)
        .build(look)
        // The keyboard starts here where there is neither a method to pick nor
        // a code to paste: nothing before it can be used yet.
        .autofocus()
        .on_press(move |app: &mut App, tx: &mut Tx| close(app, &shut, false, tx));
    foot = foot.child(grow()).child(cancel);
    let send_button = if keyed {
        Some(("Save", !it.ready || !it.pick.ready(&choices)))
    } else {
        (!device).then(|| ("Sign in", it.start.is_none() || it.code.text.trim().is_empty()))
    };
    foot = foot.children(send_button.map(|(label, held)| {
        Button::new(key("submit"))
            .label(label)
            .spinning(it.busy)
            .icon_size(14.0)
            .disabled(held || it.busy)
            .build(look)
            .on_press(move |app: &mut App, tx: &mut Tx| send(app, tx))
    }));

    let shut = id.to_string();
    let card =
        Dialog::new(key("dialog"), format!("Sign in to {label}")).child(secret_form(app, form.child(foot), &fields));
    app.float(|layer| card.build(look, layer, move |app: &mut App, tx| close(app, &shut, false, tx)));
}

/// Opens the agent's page in the reader's own browser, where they are signed in:
/// never the task's.
fn open_page(app: &mut App, id: &str, url: &str, tx: &mut Tx) {
    if let Some(it) = dialog(app, id) {
        it.error.take_if(|e| matches!(e, Failure::NoBrowser(_)));
    }
    let mine = id.to_string();
    let opened = move |app: &mut App, done: Result<(), OpenUrlError>, _: &mut Tx| page_opened(app, &mine, done);
    if let Err(e) = tx.open_url_redacted_then(url, opened) {
        page_opened(app, id, Err(e));
    }
}

pub(crate) fn page_opened(app: &mut App, id: &str, done: Result<(), OpenUrlError>) {
    if let (Err(e), Some(it)) = (done, dialog(app, id)) {
        it.error = Some(Failure::NoBrowser(e.to_string()));
    }
}

/// The code to type on the agent's page, large enough to read across.
fn device_code(app: &App, id: &str, key: &str, code: &str, copied: bool) -> El {
    let look = app.look();
    let (id, copy) = (id.to_string(), code.to_string());
    let style = TextStyle {
        line_height: 24.0,
        tracking: 16.0 * 0.12,
        ..TextStyle::new(16.0, 400.0).mono()
    };
    let button = Button::new(key)
        .name("Copy")
        .icon(if copied { &lucide::CHECK } else { &lucide::COPY })
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            tx.copy(copy.clone());
            if let Some(it) = dialog(app, &id) {
                it.copied = true;
            }
        });
    let words = format!("{key}/code");
    let shown = text(code.to_string())
        .key(words.clone())
        .font(style)
        .color(look.var("--popover-foreground"))
        .selectable(true)
        // `select-all`: one click takes the whole code.
        .role("none")
        .on_press(move |_: &mut App, tx: &mut Tx| tx.select_all_text(words.clone()))
        .grow(1.0);
    row()
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .items_center()
        .radius(radius::MD)
        .fill(ui_base::fade(look.c.foreground, 0.05))
        .child(shown)
        .child(button)
}

fn code_field(app: &App, id: &str, key: &str, it: &SignIn, send: Act) -> El {
    let look = app.look();
    let off = it.start.is_none() || it.busy;
    let mine = id.to_string();
    Input::new(key, &it.code, "Code").busy(off).build(look, |field| {
        let field = field
            .autofocus()
            .on_edit_opt(move |app: &mut App| dialog(app, &mine).map(|it| &mut it.code))
            .on_submit(move |app: &mut App, tx| send(app, tx));
        secret_field(&format!("{key}/text"), field)
    })
}
