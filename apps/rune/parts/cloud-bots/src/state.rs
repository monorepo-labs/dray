//! What the page holds, and the steps React takes in its effects. Those run
//! here from [`settle`], after anything they watch has moved.

use std::collections::HashMap;

use rune::Tx;
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::time;
use ui_base::{Action, App, Value, json};

use crate::account::{self, Account, Land, SignIns};
use crate::agents::{self, Agent, SignIn};
use crate::machines::{Machine, call_on};
use crate::page::{ADD_MENU, HOURS_MENU};

const GH_SKIPPED: &str = "dray.cloudSetup.ghSkipped";
/// What a bot made here is called.
pub const BOT_NAME: &str = "Cloud Bot";

#[derive(Default)]
pub struct Cloud {
    /// The account and the last read's failure outlive the page, so opening it
    /// again draws at once.
    pub account: Option<Account>,
    pub error: Option<String>,
    /// Who the machine's other servers are, and the bots on each. `machines`
    /// is to own both.
    pub machines: Vec<Machine>,
    /// The server list has been told since launch, so a read of it is older news.
    heard: bool,
    pub bots: HashMap<String, Vec<Bot>>,
    /// The page, while it is on screen.
    pub page: Option<Page>,
    /// Counts openings, and each time the steps go up.
    visits: u64,
}

/// Everything that goes when the page does.
#[derive(Default)]
pub struct Page {
    /// Tells this opening from the last, for a reply that outlives one.
    visit: u64,
    pub plan: Flow,
    pub hours_error: Option<String>,
    /// Held while Create or Move runs: the bot lands on Cloud before its chat
    /// opens, and without this the steps would go first.
    pub adding: bool,
    pub body: Body,
}

/// A button's call: on its way, or how it failed.
#[derive(Default)]
pub struct Flow {
    pub busy: bool,
    pub error: Option<String>,
}

/// What stands around the plan: the steps before a bot lives on Cloud, the
/// machine after. Neither before the account is read.
#[derive(Default)]
pub enum Body {
    #[default]
    Unread,
    Setup(Setup),
    Machine(Signs),
}

/// A machine's sign-ins as read, and the one being signed in.
#[derive(Default)]
pub struct Signs {
    /// The machine and whether it was up when last looked at.
    at: Option<(Option<String>, bool)>,
    pub who: Option<SignIns>,
    pub open: Option<SignIn>,
}

#[derive(Default)]
pub struct Setup {
    /// Tells these steps from the last, for a reply that outlives them.
    made: u64,
    pub start: Flow,
    asked: bool,
    pub signs: Signs,
    /// The bot of this machine's to move. `None` makes a new one.
    pub picked: Option<String>,
    pub add: Flow,
}

impl Cloud {
    /// The machine the reader's cloud bots share.
    pub fn machine(&self) -> Option<&Machine> {
        self.machines.iter().find(|m| m.cloud_bot)
    }

    pub fn machine_by_id(&self, id: &str) -> Option<&Machine> {
        self.machines.iter().find(|m| m.id == id)
    }

    fn has_bot(&self) -> bool {
        self.machine()
            .is_some_and(|m| m.on && self.bots.get(&m.id).is_some_and(|b| !b.is_empty()))
    }

    pub fn signed_out(&self) -> bool {
        self.error.as_ref().is_some_and(|e| e.contains("signed_out"))
    }

    pub fn signs(&self) -> Option<&Signs> {
        match &self.page.as_ref()?.body {
            Body::Unread => None,
            Body::Setup(s) => Some(&s.signs),
            Body::Machine(s) => Some(s),
        }
    }

    fn signs_mut(&mut self) -> Option<&mut Signs> {
        match &mut self.page.as_mut()?.body {
            Body::Unread => None,
            Body::Setup(s) => Some(&mut s.signs),
            Body::Machine(s) => Some(s),
        }
    }

    fn setup_mut(&mut self) -> Option<&mut Setup> {
        match &mut self.page.as_mut()?.body {
            Body::Setup(s) => Some(s),
            _ => None,
        }
    }

    /// The page, if it is still the opening a call was made from.
    fn visit(&mut self, visit: u64) -> Option<&mut Page> {
        self.page.as_mut().filter(|p| p.visit == visit)
    }

    fn visit_now(&self) -> u64 {
        self.page.as_ref().map_or(0, |p| p.visit)
    }

    /// Which steps are up; `None` where the machine is, or nothing.
    fn steps_now(&self) -> Option<u64> {
        match &self.page.as_ref()?.body {
            Body::Setup(s) => Some(s.made),
            _ => None,
        }
    }
}

impl Setup {
    /// The first agent signed in there, in the picker's order: what a new
    /// bot's chat runs on.
    pub fn agent(&self) -> Option<SignIn> {
        let who = self.signs.who.as_ref()?;
        agents::all().find(|a| who.who(a.id).is_some())
    }

    /// Whether the two sign-ins before step 3 are done with.
    pub fn can_add(&self, github_skipped: bool) -> bool {
        let github = self.signs.who.as_ref().and_then(|w| w.who(agents::GITHUB.id));
        self.agent().is_some() && (github.is_some() || github_skipped)
    }
}

/// Whether GitHub was skipped, here or on an earlier launch.
pub fn github_skipped(app: &App) -> bool {
    app.prefs.bool(GH_SKIPPED).unwrap_or(false)
}

/// The page came on screen. A scene may have set one up already, and keeps it.
pub fn opened(app: &mut App) {
    let cloud = app.part_mut::<Cloud>();
    if cloud.page.is_some() {
        return;
    }
    cloud.visits += 1;
    cloud.page = Some(Page {
        visit: cloud.visits,
        ..Page::default()
    });
    settle(app, false);
    read_machines(app);
    account::refresh(app, |_, _, _| {});
}

/// The page went, and everything on it but the account.
pub fn closed(app: &mut App) {
    app.part_mut::<Cloud>().page = None;
    drop_menus(app);
}

/// Closes a menu whose button has gone: it would open by itself with the next one.
fn drop_menus(app: &mut App) {
    let (hours, add) = (app.menu(HOURS_MENU).is_some(), app.menu(ADD_MENU).is_some());
    if hours || add {
        app.menu = None;
    }
}

/// Reads the server list, for a client that keeps one.
pub fn read_machines(app: &mut App) {
    call_on(app, None, "list_servers", json!({}), |app, reply, _| {
        // A server with no word for it holds no others.
        if let Ok(list) = reply
            && !app.part_mut::<Cloud>().heard
        {
            land_machines(app, list);
        }
    });
}

/// The server list as told, whenever it moves.
pub fn hear_machines(app: &mut App, list: Value) {
    app.part_mut::<Cloud>().heard = true;
    land_machines(app, list);
}

pub fn land_machines(app: &mut App, list: Value) {
    let Ok(machines) = serde_json::from_value::<Vec<Machine>>(list) else {
        return log::warn!("could not read the server list");
    };
    let cloud = app.part_mut::<Cloud>();
    let was = std::mem::replace(&mut cloud.machines, machines);
    let up = |list: &[Machine], id: &str| list.iter().any(|m| m.id == id && m.connected());
    let came_up: Vec<String> = cloud
        .machines
        .iter()
        .filter(|m| m.connected() && !up(&was, &m.id))
        .map(|m| m.id.clone())
        .collect();
    for id in came_up {
        read_bots(app, &id, |_, _| {});
    }
    settle(app, true);
}

/// Reads the bots on `server` again. One that can't be reached keeps what it last said.
pub fn read_bots(app: &mut App, server: &str, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let id = server.to_string();
    call_on(app, Some(server), "list_bots", json!({}), move |app, reply, tx| {
        let bots = match reply {
            Ok(list) => serde_json::from_value(list).ok(),
            // From before bots: it has none to list.
            Err(e) => e.contains("unknown command").then(Vec::new),
        };
        if let Some(bots) = bots {
            app.part_mut::<Cloud>().bots.insert(id, bots);
            settle(app, false);
        }
        then(app, tx);
    });
}

/// Brings the page in line with what it is drawn from, as React's effects do:
/// which half shows, the machine's start, the sign-ins' next read.
/// `machines_moved` says a new server list landed, whatever it says.
pub fn settle(app: &mut App, machines_moved: bool) {
    let cloud = app.part_mut::<Cloud>();
    let machine = cloud.machine().cloned();
    let id = machine.as_ref().map(|m| m.id.clone());
    let up = machine.as_ref().is_some_and(Machine::connected);
    let (has_bot, signed_out) = (cloud.has_bot(), cloud.signed_out());
    let shown = cloud.account.as_ref().filter(|_| !signed_out).map(|a| a.plan.is_some());
    cloud.visits += 1;
    let made = cloud.visits;
    let Some(page) = &mut cloud.page else { return };

    let Some(planned) = shown else {
        page.body = Body::Unread;
        page.plan = Flow::default();
        page.hours_error = None;
        return drop_menus(app);
    };
    if !planned {
        page.hours_error = None;
    }
    let wants_setup = planned && (!has_bot || page.adding);
    let swapped = match (&page.body, wants_setup) {
        (Body::Setup(_), true) | (Body::Machine(_), false) => false,
        (was, setup) => {
            let first = matches!(was, Body::Unread);
            page.body = match setup {
                true => Body::Setup(Setup {
                    made,
                    ..Setup::default()
                }),
                false => Body::Machine(Signs::default()),
            };
            !first
        }
    };

    match &mut page.body {
        Body::Unread => {}
        Body::Setup(setup) => {
            let moved = setup.signs.at.as_ref().is_none_or(|(_, was)| *was != up);
            let read = up && (moved || machines_moved);
            setup.signs.at = Some((id, up));
            // Made, or woken, as soon as the page sees a plan with no machine
            // up: the first sign-in needs it, and it takes a minute.
            if moved && !up && !setup.asked {
                start_machine(app);
            }
            if read {
                read_signs(app);
            }
        }
        Body::Machine(signs) => {
            let now = (id, up);
            if signs.at.as_ref() != Some(&now) {
                signs.at = Some(now);
                read_signs(app);
            }
        }
    }
    if (swapped && app.menu(ADD_MENU).is_some()) || (!planned && app.menu(HOURS_MENU).is_some()) {
        app.menu = None;
    }
    keep_step_3(app);
}

/// Step 3 starts over once it goes back to waiting, as its row does in React.
fn keep_step_3(app: &mut App) {
    let skipped = github_skipped(app);
    let cloud = app.part_mut::<Cloud>();
    let machine = cloud.machine().is_some();
    if let Some(setup) = cloud.setup_mut()
        && !(machine && setup.can_add(skipped))
    {
        setup.picked = None;
        setup.add = Flow::default();
    }
}

/// Reads who is signed in on the machine. Asleep, it answers nothing, so the
/// rows keep what it last said: looking never wakes it.
fn read_signs(app: &mut App) {
    let cloud = app.part_mut::<Cloud>();
    let visit = cloud.visit_now();
    let Some((id, up)) = cloud.machine().map(|m| (m.id.clone(), m.connected())) else {
        return;
    };
    let steps = cloud.steps_now();
    let setup = steps.is_some();
    let kept = account::kept_sign_ins(app, &id);
    let first = |app: &mut App, who| {
        if let Some(signs) = app.part_mut::<Cloud>().signs_mut() {
            signs.who = who;
        }
    };
    if !up {
        if !setup {
            first(app, kept);
        }
        return;
    }
    // The steps wait for the machine's own word; its rows start from the last.
    let unread = app.part_mut::<Cloud>().signs().is_some_and(|s| s.who.is_none());
    if !setup && unread {
        first(app, kept);
    }
    account::sign_ins(app, &id, move |app, who, _| {
        let cloud = app.part_mut::<Cloud>();
        // One half's read must not land in the other: they start apart.
        if cloud.visit(visit).is_some()
            && cloud.steps_now() == steps
            && let Some(signs) = cloud.signs_mut()
        {
            signs.who = Some(who);
            keep_step_3(app);
        }
    });
}

/// Starts the machine, or wakes it. Retry's press too.
pub fn start_machine(app: &mut App) {
    let cloud = app.part_mut::<Cloud>();
    let visit = cloud.visit_now();
    let steps = cloud.steps_now();
    let Some(setup) = cloud.setup_mut() else { return };
    setup.asked = true;
    setup.start = Flow {
        busy: true,
        error: None,
    };
    account::start_machine(app, move |app, started, _| {
        let cloud = app.part_mut::<Cloud>();
        if cloud.visit(visit).is_none() || cloud.steps_now() != steps {
            return;
        }
        if let Some(setup) = cloud.setup_mut() {
            // Answered once connected: a later pause, which every idle bot
            // machine takes, is woken again the next time it is seen down.
            setup.asked = started.is_err();
            setup.start = Flow {
                busy: false,
                error: started.err(),
            };
        }
    });
}

/// Opens `agent`'s sign-in on the machine.
pub fn sign_in(app: &mut App, agent: SignIn) {
    if let Some(signs) = app.part_mut::<Cloud>().signs_mut() {
        signs.open = Some(agent);
    }
}

/// Its dialog closed. `done` where somebody signed in.
pub fn signed_in(app: &mut App, done: bool) {
    if let Some(signs) = app.part_mut::<Cloud>().signs_mut() {
        signs.open = None;
    }
    if done {
        read_signs(app);
    }
}

pub fn skip_github(app: &mut App) {
    app.prefs.set(GH_SKIPPED, true);
}

pub fn pick(app: &mut App, bot: Option<String>) {
    if let Some(setup) = app.part_mut::<Cloud>().setup_mut() {
        setup.picked = bot;
    }
}

pub fn subscribe(app: &mut App) {
    let cloud = app.part_mut::<Cloud>();
    let visit = cloud.visit_now();
    let Some(page) = &mut cloud.page else { return };
    page.plan = Flow {
        busy: true,
        error: None,
    };
    account::subscribe(app, move |app, done, _| {
        if let Some(page) = app.part_mut::<Cloud>().visit(visit) {
            page.plan = Flow {
                busy: false,
                error: done.err(),
            };
        }
    });
}

pub fn manage(app: &mut App) {
    let visit = app.part_mut::<Cloud>().visit_now();
    account::manage(app, move |app, done, _| {
        // As React leaves it: a failure stays until Subscribe clears it.
        if let (Some(page), Err(e)) = (app.part_mut::<Cloud>().visit(visit), done) {
            page.plan.error = Some(e);
        }
    });
}

pub fn buy_hours(app: &mut App, dollars: u64) {
    let visit = app.part_mut::<Cloud>().visit_now();
    account::buy_hours(app, dollars, move |app, done, _| {
        if let (Some(page), Err(e)) = (app.part_mut::<Cloud>().visit(visit), done) {
            page.hours_error = Some(e);
        }
    });
}

/// This machine's bots by the reader's own order, then the rest as listed (`inOrder`).
pub fn bots_here(app: &App) -> Vec<&Bot> {
    let mut bots: Vec<&Bot> = app.store.bots.iter().collect();
    bots.sort_by_key(|b| b.order.unwrap_or(i64::MAX));
    bots
}

/// This machine's bot picked to move, if it is still here.
pub fn picked(app: &App) -> Option<&Bot> {
    let Body::Setup(setup) = &app.part::<Cloud>()?.page.as_ref()?.body else {
        return None;
    };
    let picked = setup.picked.as_ref()?;
    app.store.bots.iter().find(|b| b.id == *picked)
}

/// What step 3's button says.
pub fn add_label(app: &App) -> String {
    picked(app).map_or_else(|| format!("Create {BOT_NAME}"), |b| format!("Move {}", b.name))
}

/// Makes Cloud Bot on the machine, or moves the picked bot there, and opens its chat.
pub fn add_bot(app: &mut App, tx: &mut Tx) {
    let bot = picked(app).cloned();
    let cloud = app.part_mut::<Cloud>();
    let visit = cloud.visit_now();
    let Some(to) = cloud.machine().map(|m| m.id.clone()) else {
        return;
    };
    let Some(page) = &mut cloud.page else { return };
    let Body::Setup(setup) = &mut page.body else { return };
    let Some(agent) = setup.agent().and_then(|a| a.agent) else {
        return;
    };
    page.adding = true;
    setup.add = Flow {
        busy: true,
        error: None,
    };
    let done = move |app: &mut App, chat: Land<Value>, tx: &mut Tx| {
        // The chat opens even where the reader has left the page, as React's does.
        let opened = chat.map(|chat| open_chat(app, chat, tx));
        let cloud = app.part_mut::<Cloud>();
        if let Some(page) = cloud.visit(visit) {
            page.adding = false;
            if let Body::Setup(setup) = &mut page.body
                && setup.add.busy
            {
                setup.add = Flow {
                    busy: false,
                    error: opened.err(),
                };
            }
        }
        settle(app, false);
    };
    match bot {
        Some(bot) => move_here(app, bot, to, agent, tx, done),
        None => create_here(app, to, agent, done),
    }
}

fn open_chat(app: &mut App, chat: Value, tx: &mut Tx) {
    let Some(id) = chat["sessionId"].as_str().map(String::from) else {
        return log::warn!("a chat with no id");
    };
    app.store.event("session_created", &chat);
    app.act(Action::Open(id), tx);
}

fn create_here(
    app: &mut App,
    to: String,
    agent: Agent,
    done: impl FnOnce(&mut App, Land<Value>, &mut Tx) + Send + 'static,
) {
    // `DEFAULT_AVATAR`: white, over the hue a build with no colour names draws.
    let avatar = json!({ "shape": "round", "hue": 250, "colour": "white" });
    let args = json!({ "name": BOT_NAME, "avatar": avatar });
    let server = to.clone();
    call_on(app, Some(&server), "create_bot", args, move |app, made, tx| {
        let id = match made {
            Ok(bot) => bot["id"].as_str().unwrap_or_default().to_string(),
            Err(e) => return done(app, Err(e), tx),
        };
        let server = to.clone();
        read_bots(app, &server, move |app, _| start_chat(app, to, id, agent, done));
    });
}

/// Moves a bot from this machine: its chat there, or a new one where it never had one.
fn move_here(
    app: &mut App,
    bot: Bot,
    to: String,
    agent: Agent,
    tx: &mut Tx,
    done: impl FnOnce(&mut App, Land<Value>, &mut Tx) + Send + 'static,
) {
    let server = to.clone();
    account::move_bot(app, &bot, &server, tx, move |app, moved, tx| {
        let moved = match moved {
            Ok(bot) => bot,
            Err(e) => return done(app, Err(e), tx),
        };
        app.read(ui_base::store::Read::Bots);
        let server = to.clone();
        read_bots(app, &server, move |app, _| {
            // Read from the machine itself: this app hears of the moved chat in
            // its own time, and looking too soon would start a second one.
            let args = json!({ "archived": false });
            let server = to.clone();
            call_on(
                app,
                Some(&server),
                "list_session_index_items",
                args,
                move |app, items, tx| match items.map(|items| chat_of(&items, &moved)) {
                    Ok(Some(chat)) => done(app, Ok(chat), tx),
                    Ok(None) => start_chat(app, to, moved.id, agent, done),
                    Err(e) => done(app, Err(e), tx),
                },
            );
        });
    });
}

/// `bot`'s chat among `items`: the newest in its folder that is no routine's run.
fn chat_of(items: &Value, bot: &Bot) -> Option<Value> {
    let trim = |p: &str| p.trim_end_matches('/').to_string();
    let at = trim(&bot.path);
    let chat = |v: &&Value| {
        serde_json::from_value::<SessionIndexItem>((*v).clone())
            .is_ok_and(|i| !i.archived && i.routine_run.is_none() && trim(&i.cwd) == at)
    };
    let made = |v: &&Value| time::millis(v["created"].as_str().unwrap_or_default());
    items.as_array()?.iter().filter(chat).max_by_key(made).cloned()
}

/// The chat's model is asked of the machine: what an agent serves depends on
/// the account signed in there, and Codex on a ChatGPT login refuses the API's
/// default outright.
fn start_chat(
    app: &mut App,
    to: String,
    bot: String,
    agent: Agent,
    done: impl FnOnce(&mut App, Land<Value>, &mut Tx) + Send + 'static,
) {
    let args = json!({ "harness": agent.harness });
    let server = to.clone();
    call_on(app, Some(&server), "list_models", args, move |app, models, _| {
        let models = models.unwrap_or_default();
        let ids: Vec<String> = models
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| Some(m["id"].as_str()?.to_string()))
            .collect();
        let args = json!({
            "id": bot,
            "harness": agent.harness,
            "model": agents::usable_model(&ids, agent.model),
            "effort": null,
            "fast": false,
            "permissionMode": agent.stance,
        });
        call_on(app, Some(&to), "start_bot", args, done);
    });
}
