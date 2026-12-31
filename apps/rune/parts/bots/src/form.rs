//! What New bot and Edit bot hold, and what their button does.

use rune::{TextEdit, Tx};
use serde_json::json;
use ui_base::cloud::{Cancel, Error, LOCAL, SignInAgent, server_of_path};
use ui_base::dray_core::bots::{Bot, BotAvatar};
use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::dray_core::models::{Effort, Model, ModelId};
use ui_base::dray_core::session::Harness;
use ui_base::new_task::models_of;
use ui_base::store::{Agent, Controls};
use ui_base::{Action, App, ModelPick, Page, faces};
use ui_signin::{AgentAccounts, accounts, dialog};

use crate::State;
use crate::pick::usable_pick;
use crate::server::{CLOUD, Then, call, is_cloud_bots, refresh_bots, refused, said};

/// The sign-in's own dialog, over this one.
pub const SIGN_IN: &str = "bot-form";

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
    pub error: Option<Error>,
    pub busy: bool,
    /// A bot already made whose first chat failed to start: a retry starts it
    /// again rather than making a second beside it.
    pub made: Option<Bot>,
    /// The Cloud machine made for this bot, kept for the same reason.
    pub placed: Option<String>,
    /// The agents known to be signed out where a new bot will run.
    pub signed_out: Vec<Harness>,
    /// What one that [`has_free`] lists there, while it is signed out.
    listed: Vec<Model>,
    wanted: Option<Wanted>,
}

/// A model waiting on whether the sign-in it asked for covers it.
struct Wanted {
    model: ModelId,
    effort: Option<Effort>,
    from: (Harness, ModelId),
}

impl Form {
    fn new(editing: Option<Bot>, stance: ApprovalPolicy) -> Form {
        let name = TextEdit::new(editing.as_ref().map_or("", |b| &b.name));
        let saved = editing.as_ref().and_then(|b| b.avatar.clone());
        Form {
            name,
            avatar: saved.unwrap_or_else(|| faces::Avatar::default().into()),
            editing,
            server: LOCAL.into(),
            move_to: None,
            stance,
            seeded: stance,
            error: None,
            busy: false,
            made: None,
            placed: None,
            signed_out: Vec::new(),
            listed: Vec::new(),
            wanted: None,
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
    open(app, Form::new(None, ApprovalPolicy::Auto));
    app.part_mut::<State>().named = true;
}

/// Opens Edit bot where the reader is: it never touches the shared picker.
pub fn open_edit(app: &mut App, bot: Bot) {
    let stance = app.store.bot_session(&bot).map(|chat| chat.permission_mode);
    open(app, Form::new(Some(bot), stance.unwrap_or_default()));
}

fn open(app: &mut App, form: Form) {
    app.menu = None;
    app.part_mut::<State>().form = Some(form);
    app.cloud.want_bots();
    read_sign_ins(app);
}

/// Where a new bot will run. `None` for a Cloud machine not made yet.
pub fn runs_on(app: &App, form: &Form) -> Option<String> {
    if form.server != CLOUD {
        return Some(form.server.clone());
    }
    let shared = || app.cloud.servers().into_iter().find(|s| s.cloud_bot).map(|s| s.id);
    form.placed.clone().or_else(shared)
}

/// That machine and whether it is up.
fn machine_now(app: &App) -> Option<(String, bool)> {
    let on = runs_on(app, form(app).filter(|f| f.editing.is_none())?)?;
    let up = app.machines.servers.connected(&on);
    Some((on, up))
}

/// Asks the machine a new bot will run on which agents are signed out there.
/// Until it answers, and where it can't, none is.
pub fn read_sign_ins(app: &mut App) {
    let now = machine_now(app);
    let state = app.part_mut::<State>();
    state.reads += 1;
    state.asked = now.clone();
    let read = state.reads;
    let Some((on, _)) = now else {
        return change(app, |f| f.signed_out.clear());
    };
    accounts::read(app, &on.clone(), move |app, agents, tx| {
        if app.part_mut::<State>().reads != read {
            return;
        }
        pick_wanted(app, &agents, tx);
        let out = agents.iter().filter(|a| a.signed_out()).map(|a| a.harness);
        let out: Vec<Harness> = out.filter(|h| ui_signin::SignInAgent::of(*h).is_some()).collect();
        let by_model = out.iter().copied().find(|h| has_free(*h));
        change(app, |f| {
            // Held once its models are in, or it would hold the free ones too.
            let known = |h: &Harness| !has_free(*h) || f.signed_out.contains(h);
            f.signed_out = out.into_iter().filter(known).collect();
        });
        let Some(harness) = by_model else { return };
        call(
            app,
            &on,
            "list_models",
            json!({ "harness": harness }),
            move |app, reply, _| {
                if app.part_mut::<State>().reads != read {
                    return;
                }
                change(app, |f| {
                    f.listed = models_of(reply.ok());
                    if !f.signed_out.contains(&harness) {
                        f.signed_out.push(harness);
                    }
                });
            },
        );
    });
}

/// Picks the model a sign-in was for, where that signed in to its provider and
/// the reader has picked nothing since.
fn pick_wanted(app: &mut App, agents: &[AgentAccounts], tx: &mut Tx) {
    let mut wanted = None;
    change(app, |f| wanted = f.wanted.take());
    let Some(Wanted { model, effort, from }) = wanted else {
        return;
    };
    let (harness, now) = (app.store.controls.harness, &app.store.controls.model);
    let provider = model.as_str().split_once('/').map_or("", |(provider, _)| provider);
    let held = agents.iter().any(|a| a.harness == harness && a.holds(provider));
    if held && (harness, now) == (from.0, &from.1) {
        app.chats(|store| store.set_model(model, effort));
        app.act(Action::Picked, tx);
    }
}

/// Asks again once that machine came up, or there is one at last.
pub fn follow_sign_ins(app: &mut App) {
    let now = machine_now(app);
    if app.part::<State>().is_some_and(|s| s.asked == now) {
        return;
    }
    if now.as_ref().is_some_and(|(_, up)| *up) {
        return read_sign_ins(app);
    }
    app.part_mut::<State>().asked = now;
}

/// Whether `harness` runs some of its models with no sign-in, so that it is the
/// model that needs one.
fn has_free(harness: Harness) -> bool {
    harness == Harness::OpenCode
}

/// The agents to mark as signed out.
pub fn marked(form: &Form) -> Vec<Harness> {
    form.signed_out.iter().copied().filter(|h| !has_free(*h)).collect()
}

/// `harness` as the machine a new bot will run on lists it, where it isn't
/// installed there.
fn missing<'a>(app: &'a App, form: &Form, harness: Harness) -> Option<&'a Agent> {
    app.store.missing_on(&runs_on(app, form)?, harness)
}

/// Whether a signed-out agent runs `model` by its own word. With none picked it
/// takes one it lists itself.
fn runs_free(form: &Form, model: &ModelId) -> bool {
    let free = |m: &Model| m.free == Some(true);
    match model.is_unset() {
        true => !form.listed.is_empty() && form.listed.iter().all(free),
        false => form.listed.iter().any(|m| m.id == *model && free(m)),
    }
}

/// Takes a new bot's pick of an agent that is signed out or not installed, and
/// signs it in first, which installs it.
/// The chord's own `step` goes past it, and nothing is signed in while the bot
/// is being made.
pub fn pick_agent(app: &mut App, harness: Harness, step: bool) -> bool {
    let Some(form) = form(app).filter(|f| f.editing.is_none()) else {
        return false;
    };
    if dialog::is_open(app, SIGN_IN) {
        return true;
    }
    let out = marked(form).contains(&harness) || missing(app, form, harness).is_some();
    let busy = form.busy;
    if out && !step && !busy {
        sign_in_to_pick(app, harness, None);
    }
    out
}

/// [`pick_agent`], for a model a signed-out agent doesn't say is free.
pub fn pick_model(app: &mut App, model: &ModelId, effort: Option<Effort>, step: bool) -> bool {
    let Some(form) = form(app).filter(|f| f.editing.is_none()) else {
        return false;
    };
    if dialog::is_open(app, SIGN_IN) {
        return true;
    }
    let agent = app.store.controls.harness;
    // A new effort on the model already picked moves nothing.
    if !has_free(agent) || !form.signed_out.contains(&agent) || *model == app.store.controls.model {
        return false;
    }
    if runs_free(form, model) {
        return false;
    }
    if !step && !form.busy {
        sign_in_to_pick(app, agent, Some((model.clone(), effort)));
    }
    true
}

/// Signs `harness` in where the bot will run, installed there first where it is
/// missing, then picks it, and `model` where that sign-in covers it. Closed
/// before that, the pick stays where it was.
fn sign_in_to_pick(app: &mut App, harness: Harness, model: Option<(ModelId, Option<Effort>)>) {
    let on = form(app).and_then(|form| runs_on(app, form));
    let Some((on, agent)) = on.zip(ui_signin::SignInAgent::of(harness)) else {
        return;
    };
    app.menu = None;
    let there = on.clone();
    let missing = app.store.missing_on(&on, harness).is_some();
    dialog::open(app, SIGN_IN, &on, agent, move |app, signed_in, _, tx| {
        if missing {
            // Closed early, it may still have been installed.
            app.chats(|store| {
                if signed_in {
                    store.installed_on(&there, harness);
                }
                store.read_agents(&there);
            });
        }
        if !signed_in {
            return;
        }
        let from = (harness, app.store.controls.model.clone());
        let wanted = model.clone().map(|(model, effort)| Wanted { model, effort, from });
        change(app, |f| {
            f.signed_out.retain(|h| *h != harness);
            f.wanted = wanted;
        });
        // Signed out, either server may have listed none.
        if there != app.store.active_server() {
            call(app, &there, "refresh_models", json!({}), |_, _, _| ());
        }
        app.chats(|store| {
            if store.controls.harness != harness {
                store.set_harness(harness);
            }
            store.refresh_models();
        });
        app.act(Action::Picked, tx);
        read_sign_ins(app);
    });
}

/// Closes it, unless it is at work: closed and opened again meanwhile, the old
/// one's finish would close the new opening.
pub fn close(app: &mut App) {
    if form(app).is_some_and(|f| !f.busy) {
        shut(app);
    }
}

pub fn shut(app: &mut App) {
    dialog::forget(app, SIGN_IN);
    app.menu = None;
    let state = app.part_mut::<State>();
    (state.form, state.named) = (None, false);
}

/// What the reader had set when they pressed the button. The fields stay live
/// while it works, which can be a whole checkout.
struct Asked {
    name: String,
    avatar: BotAvatar,
    stance: ApprovalPolicy,
    controls: Controls,
}

/// The agent the stance menu is for: the composer's, or an edited bot's chat's.
/// `None` for one with no chat, whose stance has nowhere to be kept yet.
pub fn harness(app: &App, form: &Form) -> Option<Harness> {
    match &form.editing {
        Some(bot) => app.store.bot_session(bot).map(|chat| chat.harness),
        None => Some(app.store.controls.harness),
    }
}

/// The stance `harness` runs when handed `mode`. An added agent's are read off
/// whichever server has named them, as React does here.
pub fn stance_for(app: &App, harness: Harness, mode: ApprovalPolicy) -> ApprovalPolicy {
    app.store.stance_for(harness, mode, true, "")
}

/// The server the picker shows: Cloud for the bots' own machine, by either road.
pub fn shown_server(app: &App, form: &Form) -> String {
    let Some(bot) = &form.editing else {
        return form.server.clone();
    };
    form.move_to.clone().unwrap_or_else(|| home(app, bot))
}

fn home(app: &App, bot: &Bot) -> String {
    let home = server_of_path(&bot.path);
    if is_cloud_bots(app, home) { CLOUD } else { home }.into()
}

/// The edited bot has a turn running, so it stays where it is.
pub fn working(app: &App, form: &Form) -> bool {
    form.editing.as_ref().is_some_and(|bot| app.store.bot_working(&bot.id))
}

/// Whether the button may be pressed.
pub fn can_submit(app: &App, form: &Form) -> bool {
    form.ready() && !(moving(app, form) && working(app, form))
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
    let cloud = app.cloud.cloud_bots().bots;
    if to_cloud && form.placed.is_none() && cloud.as_ref().is_none_or(|c| c.plan.is_none()) {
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
    let Some(form) = form(app).filter(|f| can_submit(app, f)) else {
        return;
    };
    let on = &app.store.controls;
    let agent = on.harness;
    let runs = has_free(agent) && runs_free(form, &on.model);
    if form.editing.is_none() {
        let gone = missing(app, form, agent);
        if let Some(gone) = gone.filter(|_| ui_signin::SignInAgent::of(agent).is_none()) {
            let why = said(gone.reason.clone());
            return failed(app, why);
        }
        if gone.is_some() || (form.signed_out.contains(&agent) && !runs) {
            return sign_in_to_pick(app, agent, None);
        }
    }
    let editing = form.editing.clone();
    let to = form.move_to.clone().filter(|_| moving(app, form));
    let harness = harness(app, form);
    let (name, avatar, stance) = (form.name(), form.avatar.clone(), form.stance);
    app.menu = None;
    change(app, |f| f.busy = true);
    let Some(bot) = editing else {
        let asked = Asked {
            name,
            avatar,
            stance,
            controls: app.store.controls.clone(),
        };
        return create(app, asked, tx);
    };
    let saved = move |app: &mut App, saved: Result<Bot, Error>, tx: &mut Tx| match (saved, to) {
        (Ok(bot), Some(to)) => relocate(app, bot, harness, to, tx),
        (Ok(_), None) => shut(app),
        (Err(e), _) => failed(app, e),
    };
    save(app, bot, Box::new(saved));
}

fn failed(app: &mut App, why: Error) {
    change(app, |f| {
        f.error = Some(why);
        f.busy = false;
    });
}

fn save(app: &mut App, bot: Bot, then: Then<Bot>) {
    let Some(form) = form(app) else { return };
    let mut args = json!({ "id": bot.id, "name": form.name(), "avatar": form.avatar });
    if let Some(harness) = harness(app, form) {
        let stance = stance_for(app, harness, form.stance);
        if stance != stance_for(app, harness, form.seeded) {
            args["permissionMode"] = json!(stance);
        }
    }
    let at = server_of_path(&bot.path).to_string();
    call(app, &at.clone(), "edit_bot", args, move |app, reply, tx| match reply {
        Ok(_) => refresh_bots(app, &at, |app, tx| then(app, Ok(bot), tx)),
        Err(e) => then(app, Err(refused(e)), tx),
    });
}

fn create(app: &mut App, asked: Asked, tx: &mut Tx) {
    let Some(form) = form(app) else { return };
    if let Some(bot) = form.made.clone() {
        return start(app, bot, asked);
    }
    let on = form.server.clone();
    let make = move |app: &mut App, on: Result<String, Error>, _: &mut Tx| match on {
        Ok(on) => make(app, on, asked),
        Err(e) => failed(app, e),
    };
    if on == CLOUD {
        machine(app, tx, Box::new(make));
    } else {
        make(app, Ok(on), tx);
    }
}

/// The Cloud machine the reader's bots share, the plan bought first where
/// there is none. Kept on the form, so a retry uses it.
fn machine(app: &mut App, tx: &mut Tx, then: Then<String>) {
    if let Some(placed) = form(app).and_then(|f| f.placed.clone()) {
        return then(app, Ok(placed), tx);
    }
    let cloud = app.cloud.clone();
    let started = async move {
        let planned = cloud.cloud_bots().bots.is_some_and(|c| c.plan.is_some());
        if !planned {
            bought(cloud.subscribe(Cancel::default()).await)?;
        }
        cloud.start_bot_machine().await
    };
    app.wait(started, |app, on, tx| {
        if let Ok(on) = &on {
            change(app, |f| f.placed = Some(on.clone()));
        }
        then(app, on, tx);
    });
}

/// React prints the `Error` it throws, name and all.
pub fn bought(paid: Result<bool, Error>) -> Result<(), Error> {
    match paid? {
        true => Ok(()),
        false => Err(said("Error: No plan yet.")),
    }
}

fn make(app: &mut App, on: String, asked: Asked) {
    let args = json!({ "name": asked.name, "avatar": asked.avatar, "space": app.space() });
    call(app, &on.clone(), "create_bot", args, move |app, reply, _| {
        let made = reply
            .map_err(refused)
            .and_then(|bot| serde_json::from_value::<Bot>(bot).map_err(|e| said(e.to_string())));
        match made {
            Ok(bot) => {
                change(app, |f| f.made = Some(bot.clone()));
                refresh_bots(app, &on, |app, _| start(app, bot, asked));
            }
            Err(e) => failed(app, e),
        }
    });
}

/// Starts the bot's chat, the bot speaking first, and opens it. Its model is
/// held to what the machine it is on lists, Cloud's own included. The models are
/// read here and not before the bot is made, or a server that is down would be
/// waited on twice before it is said.
fn start(app: &mut App, bot: Bot, asked: Asked) {
    let stance = asked.stance;
    let on = server_of_path(&bot.path).to_string();
    usable_pick(app, asked.controls, &on, move |app, pick, _| {
        start_on(app, bot, pick, stance);
    });
}

fn start_on(app: &mut App, bot: Bot, pick: ModelPick, stance: ApprovalPolicy) {
    let stance = stance_for(app, pick.harness, stance);
    let args = json!({
        "id": bot.id, "harness": pick.harness, "model": pick.model, "effort": pick.effort,
        "fast": pick.fast, "permissionMode": stance,
    });
    let at = server_of_path(&bot.path).to_string();
    call(app, &at, "start_bot", args, |app, reply, tx| match reply {
        Ok(chat) => {
            shut(app);
            // Its own event may still be on the way, and opening needs the entry.
            app.chats(|store| store.event("session_created", &chat));
            if let Some(id) = chat["sessionId"].as_str() {
                app.act(Action::Open(id.into()), tx);
            }
        }
        Err(e) => failed(app, refused(e)),
    });
}

/// Moves a saved bot, and asks for its agent's sign-in where the new machine
/// has none.
fn relocate(app: &mut App, bot: Bot, harness: Option<Harness>, to: String, tx: &mut Tx) {
    let moved = move |app: &mut App, to: Result<String, Error>, _: &mut Tx| {
        let to = match to {
            Ok(to) => to,
            Err(e) => return failed(app, e),
        };
        let from = server_of_path(&bot.path).to_string();
        let (left, there) = (from.clone(), to.clone());
        let landed = app.cloud.move_bot(&bot, &from, &to);
        app.wait(landed, move |app, landed, _| match landed {
            Ok(bot) => refresh_bots(app, &left, move |app, _| {
                refresh_bots(app, &there.clone(), move |app, tx| {
                    arrived(app, bot, harness, there, tx)
                });
            }),
            Err(e) => failed(app, e),
        });
    };
    if to == CLOUD {
        machine(app, tx, Box::new(moved));
    } else {
        moved(app, Ok(to), tx);
    }
}

fn arrived(app: &mut App, bot: Bot, harness: Option<Harness>, on: String, tx: &mut Tx) {
    app.part_mut::<State>().moved = Some(bot);
    crate::open_moved(app, tx);
    let (harness, agent) = match harness {
        Some(h @ Harness::ClaudeCode) => (h, SignInAgent::Claude),
        Some(h @ Harness::Codex) => (h, SignInAgent::Codex),
        _ => return shut(app),
    };
    if !is_cloud_bots(app, &on) {
        return shut(app);
    }
    app.wait(app.cloud.signed_in(&on), move |app, signed, _| {
        if signed.contains_key(&agent) {
            return shut(app);
        }
        change(app, |f| f.busy = false);
        sign_in(app, &on, harness);
    });
}

/// Signs the moved bot's agent in on its new machine. Closing that is what
/// closes the form.
pub fn sign_in(app: &mut App, server: &str, harness: Harness) {
    let Some(agent) = ui_signin::SignInAgent::of(harness) else {
        return shut(app);
    };
    dialog::open(app, SIGN_IN, server, agent, |app, _, _, _| {
        // React mounts a fresh one each time.
        shut(app);
    });
}
