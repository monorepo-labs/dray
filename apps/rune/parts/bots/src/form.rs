//! What New bot and Edit bot hold, and what their button does.

use rune::{TextEdit, Tx};
use serde_json::json;
use ui_base::dray_core::bots::{Bot, BotAvatar};
use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::dray_core::session::Harness;
use ui_base::{Action, App, Page};

use crate::pick::{Pick, pick, usable_pick};
use crate::server::{CLOUD, Failure, LOCAL, Then, call, is_cloud_bots, refresh_bots, server_of};
use crate::{State, cloud, face, stance::stance_for};

/// The dialog while it is up. Closing drops it, so each opening starts clean.
pub struct Form {
    /// The bot being edited, as it was when the dialog opened.
    pub editing: Option<Bot>,
    pub name: TextEdit,
    pub avatar: BotAvatar,
    /// Where a new bot is made.
    pub server: String,
    /// Where an edited bot is to run, once the reader picks another.
    pub move_to: Option<String>,
    pub stance: ApprovalPolicy,
    /// The stance it opened on, so Save sends one only when the reader moved
    /// it: a rename must not write back a stance it merely read.
    seeded: ApprovalPolicy,
    pub error: Option<Failure>,
    pub busy: bool,
    /// A bot already made whose first chat failed to start: a retry starts it
    /// again rather than making a second beside it.
    pub made: Option<Bot>,
    /// The Cloud machine made for this bot, kept for the same reason.
    pub placed: Option<String>,
    /// An agent the bot's new machine is not signed in to, asked after a move.
    pub sign_in: Option<SignIn>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignIn {
    pub server: String,
    /// The agent's name, as a reader knows it.
    pub agent: &'static str,
}

impl Form {
    fn new(editing: Option<Bot>, stance: ApprovalPolicy) -> Form {
        let name = TextEdit::new(editing.as_ref().map_or("", |b| &b.name));
        let saved = editing.as_ref().and_then(|b| b.avatar.clone());
        Form {
            name,
            avatar: saved.unwrap_or_else(face::default_avatar),
            editing,
            server: LOCAL.into(),
            move_to: None,
            stance,
            seeded: stance,
            error: None,
            busy: false,
            made: None,
            placed: None,
            sign_in: None,
        }
    }

    fn name(&self) -> String {
        self.name.text.trim().to_string()
    }

    pub fn ready(&self) -> bool {
        !self.busy && !self.name().is_empty()
    }
}

pub fn form(app: &App) -> Option<&Form> {
    app.part::<State>()?.form.as_ref()
}

/// Changes the open form. Nothing to change once it has closed.
pub fn change(app: &mut App, f: impl FnOnce(&mut Form)) {
    if let Some(form) = app.part_mut::<State>().form.as_mut() {
        f(form);
    }
}

/// Opens New bot over the new-task page, whose picker it shares: on an open
/// chat that one would change the chat's model instead. On Auto whatever the
/// composer holds, which says nothing about how the bot should run.
pub fn open_new(app: &mut App, tx: &mut Tx) {
    app.act(Action::Go(Page::NewTask), tx);
    open(app, Form::new(None, ApprovalPolicy::Auto), tx);
}

/// Opens Edit bot where the reader is: it never touches the shared picker.
pub fn open_edit(app: &mut App, bot: Bot, tx: &mut Tx) {
    let stance = app.store.bot_session(&bot).map(|chat| chat.permission_mode);
    open(app, Form::new(Some(bot), stance.unwrap_or_default()), tx);
}

fn open(app: &mut App, form: Form, tx: &mut Tx) {
    app.menu = None;
    app.part_mut::<State>().form = Some(form);
    cloud::refresh(app, tx, |_, _| {});
}

/// Closes it, unless it is at work: closed and opened again meanwhile, the old
/// one's finish would close the new opening.
pub fn close(app: &mut App) {
    if form(app).is_some_and(|f| !f.busy) {
        shut(app);
    }
}

pub fn shut(app: &mut App) {
    app.menu = None;
    app.part_mut::<State>().form = None;
}

/// What the reader had set when they pressed the button. The fields stay live
/// while it works, which can be a whole checkout.
struct Asked {
    name: String,
    avatar: BotAvatar,
    stance: ApprovalPolicy,
    pick: Pick,
}

/// The agent the stance menu is for: the composer's, or an edited bot's chat's.
/// `None` for one with no chat, whose stance has nowhere to be kept yet.
pub fn harness(app: &App, form: &Form) -> Option<Harness> {
    match &form.editing {
        Some(bot) => app.store.bot_session(bot).map(|chat| chat.harness),
        None => Some(pick(app).harness),
    }
}

/// The server the picker shows: Cloud for the bots' own machine, by either road.
pub fn shown_server(app: &App, form: &Form) -> String {
    let Some(bot) = &form.editing else {
        return form.server.clone();
    };
    form.move_to.clone().unwrap_or_else(|| home(app, bot))
}

fn home(app: &App, bot: &Bot) -> String {
    let home = server_of(&bot.path);
    if is_cloud_bots(app, home) { CLOUD } else { home }.into()
}

fn moving(app: &App, form: &Form) -> bool {
    let bot = form.editing.as_ref();
    bot.zip(form.move_to.as_ref())
        .is_some_and(|(bot, to)| *to != home(app, bot))
}

/// The button's word, which is the price where pressing it buys the plan.
pub fn verb(app: &App, form: &Form) -> String {
    let moving = moving(app, form);
    let to_cloud = match form.editing {
        Some(_) => moving && form.move_to.as_deref() == Some(CLOUD),
        None => form.server == CLOUD,
    };
    let cloud = app.part::<State>().and_then(|s| s.cloud.as_ref());
    if to_cloud && form.placed.is_none() && cloud.is_none_or(|c| c.plan.is_none()) {
        return format!("Subscribe · ${}/mo", cloud.map_or(1200.0, |c| c.price_cents) / 100.0);
    }
    match (&form.editing, moving) {
        (Some(_), true) => "Move",
        (Some(_), false) => "Save",
        (None, _) => "Create",
    }
    .into()
}

/// Saves, moves or makes the bot, whichever the dialog is for.
pub fn submit(app: &mut App, tx: &mut Tx) {
    let Some(form) = form(app).filter(|f| f.ready()) else {
        return;
    };
    let editing = form.editing.clone();
    let to = form.move_to.clone().filter(|_| moving(app, form));
    let harness = harness(app, form);
    let (name, avatar, stance) = (form.name(), form.avatar.clone(), form.stance);
    let server = form.server.clone();
    app.menu = None;
    change(app, |f| f.busy = true);
    let Some(bot) = editing else {
        return usable_pick(app, &server, tx, move |app, pick, tx| {
            let asked = Asked {
                name,
                avatar,
                stance,
                pick,
            };
            create(app, asked, tx);
        });
    };
    let saved = move |app: &mut App, saved: Result<Bot, Failure>, tx: &mut Tx| match (saved, to) {
        (Ok(bot), Some(to)) => relocate(app, bot, harness, to, tx),
        (Ok(_), None) => shut(app),
        (Err(e), _) => failed(app, e),
    };
    save(app, bot, tx, Box::new(saved));
}

fn failed(app: &mut App, why: Failure) {
    change(app, |f| {
        f.error = Some(why);
        f.busy = false;
    });
}

fn save(app: &mut App, bot: Bot, tx: &mut Tx, then: Then<Bot>) {
    let Some(form) = form(app) else { return };
    let mut args = json!({ "id": bot.id, "name": form.name(), "avatar": form.avatar });
    if let Some(harness) = harness(app, form) {
        let stance = stance_for(harness, form.stance);
        if stance != stance_for(harness, form.seeded) {
            args["permissionMode"] = json!(stance);
        }
    }
    let at = server_of(&bot.path).to_string();
    call(
        app,
        &at.clone(),
        "edit_bot",
        args,
        tx,
        move |app, reply, tx| match reply {
            Ok(_) => refresh_bots(app, &at, tx, |app, tx| then(app, Ok(bot), tx)),
            Err(e) => then(app, Err(e.into()), tx),
        },
    );
}

fn create(app: &mut App, asked: Asked, tx: &mut Tx) {
    let Some(form) = form(app) else { return };
    if let Some(bot) = form.made.clone() {
        return start(app, bot, asked, tx);
    }
    let on = form.server.clone();
    let make = move |app: &mut App, on: Result<String, Failure>, tx: &mut Tx| match on {
        Ok(on) => make(app, on, asked, tx),
        Err(e) => failed(app, e),
    };
    if on == CLOUD {
        cloud::machine(app, tx, Box::new(make));
    } else {
        make(app, Ok(on), tx);
    }
}

fn make(app: &mut App, on: String, asked: Asked, tx: &mut Tx) {
    let args = json!({ "name": asked.name, "avatar": asked.avatar });
    call(app, &on.clone(), "create_bot", args, tx, move |app, reply, tx| {
        let made = reply
            .map_err(Failure::from)
            .and_then(|bot| serde_json::from_value::<Bot>(bot).map_err(|e| Failure::Said(e.to_string())));
        match made {
            Ok(bot) => {
                change(app, |f| f.made = Some(bot.clone()));
                refresh_bots(app, &on, tx, |app, tx| start(app, bot, asked, tx));
            }
            Err(e) => failed(app, e),
        }
    });
}

/// Starts the bot's chat, the bot speaking first, and opens it.
fn start(app: &mut App, bot: Bot, asked: Asked, tx: &mut Tx) {
    let pick = asked.pick;
    let args = json!({
        "id": bot.id, "harness": pick.harness, "model": pick.model, "effort": pick.effort,
        "fast": pick.fast, "permissionMode": stance_for(pick.harness, asked.stance),
    });
    let at = server_of(&bot.path).to_string();
    call(app, &at, "start_bot", args, tx, |app, reply, tx| match reply {
        Ok(chat) => {
            shut(app);
            // Its own event may still be on the way, and opening needs the entry.
            for read in app.store.event("session_created", &chat) {
                app.read(read);
            }
            if let Some(id) = chat["sessionId"].as_str() {
                app.act(Action::Open(id.into()), tx);
            }
        }
        Err(e) => failed(app, e.into()),
    });
}

/// Moves a saved bot, and asks for its agent's sign-in where the new machine
/// has none.
fn relocate(app: &mut App, bot: Bot, harness: Option<Harness>, to: String, tx: &mut Tx) {
    let moved = move |app: &mut App, to: Result<String, Failure>, tx: &mut Tx| {
        let to = match to {
            Ok(to) => to,
            Err(e) => return failed(app, e),
        };
        let from = server_of(&bot.path).to_string();
        let (left, there) = (from.clone(), to.clone());
        let landed = move |app: &mut App, landed: Result<Bot, Failure>, tx: &mut Tx| match landed {
            Ok(landed) => refresh_bots(app, &left, tx, move |app, tx| {
                refresh_bots(app, &there.clone(), tx, move |app, tx| {
                    arrived(app, landed, harness, there, tx)
                });
            }),
            Err(e) => failed(app, e),
        };
        cloud::move_bot(app, &bot, &from, &to, tx, Box::new(landed));
    };
    if to == CLOUD {
        cloud::machine(app, tx, Box::new(moved));
    } else {
        moved(app, Ok(to), tx);
    }
}

fn arrived(app: &mut App, bot: Bot, harness: Option<Harness>, on: String, tx: &mut Tx) {
    app.part_mut::<State>().moved = Some(bot);
    crate::open_moved(app, tx);
    let agent = match harness {
        Some(Harness::ClaudeCode) => ("claude", "Claude Code"),
        Some(Harness::Codex) => ("codex", "Codex"),
        _ => return shut(app),
    };
    if !is_cloud_bots(app, &on) {
        return shut(app);
    }
    cloud::signed_in(app, &on.clone(), tx, move |app, signed, _| {
        if signed[agent.0].is_string() {
            return shut(app);
        }
        change(app, |f| {
            f.busy = false;
            f.sign_in = Some(SignIn {
                server: on,
                agent: agent.1,
            });
        });
    });
}
