//! What the page holds, and the steps React takes in its effects. Those run
//! here from [`settle`], after anything they watch has moved.

use std::collections::HashMap;

use rune::Tx;
use ui_base::cloud::{
    Cancel, CloudBotsState, Error, LOCAL, MachineSignIns, Server, ServerStatus, SignInAgent, server_of_path,
};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::default_model_for;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::new_task::{models_of, usable_pick};
use ui_base::store::time;
use ui_base::{Action, App, ModelPick, Reply, Value, error_text, json};

use crate::agents;
use crate::page::{ADD_MENU, HOURS_MENU};
use crate::signin;

const GH_SKIPPED: &str = "dray.cloudSetup.ghSkipped";
/// What a bot made here is called.
pub const BOT_NAME: &str = "Cloud Bot";

/// What the tab holds beside `app.cloud`, where the plan, the server list and
/// the sign-ins last read are.
#[derive(Default)]
pub struct CloudTab {
    /// The server list has been told since this connection's own read of it.
    heard: bool,
    /// The server list has landed. Until it has, whether a bot lives on Cloud
    /// can't be told, and `dray-serve` alone has no word for it.
    listed: bool,
    /// The bots on each server but this one. `machines` is to own these.
    pub bots: HashMap<String, Vec<Bot>>,
    /// What the page was last brought in line with.
    seen: Seen,
    /// The page, while it is on screen.
    pub page: Option<Page>,
    /// Counts openings, and each time the steps go up.
    visits: u64,
}

/// What `app.cloud` said when last looked at.
#[derive(Default)]
struct Seen {
    account: CloudBotsState,
    servers: Vec<Server>,
}

impl Seen {
    fn now(app: &App) -> Seen {
        Seen {
            account: app.cloud.cloud_bots(),
            servers: app.cloud.servers(),
        }
    }

    fn same_account(&self, other: &Seen) -> bool {
        // Each read makes a new one, so one held twice is one read.
        let held = |s: &Seen| s.account.bots.as_ref().map(std::sync::Arc::as_ptr);
        held(self) == held(other) && self.account.error == other.account.error
    }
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

/// A machine's sign-ins as read.
#[derive(Default)]
pub struct Signs {
    /// The machine and whether it was up when last looked at.
    at: Option<(Option<String>, bool)>,
    pub all: Option<MachineSignIns>,
}

impl Signs {
    pub fn who(&self, agent: SignInAgent) -> Option<&str> {
        self.all.as_ref()?.get(&agent).map(String::as_str)
    }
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

/// The machine the reader's cloud bots share.
pub fn machine(app: &App) -> Option<Server> {
    app.cloud.servers().into_iter().find(|s| s.cloud_bot)
}

fn up(server: &Server) -> bool {
    server.status == ServerStatus::Connected
}

/// Whether the account's last read failed for want of a Dray sign-in.
pub fn signed_out(error: Option<&str>) -> bool {
    error.is_some_and(|e| e.contains("signed_out"))
}

impl Page {
    pub fn signs(&self) -> Option<&Signs> {
        match &self.body {
            Body::Unread => None,
            Body::Setup(s) => Some(&s.signs),
            Body::Machine(s) => Some(s),
        }
    }
}

impl CloudTab {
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
    pub fn agent(&self) -> Option<SignInAgent> {
        agents::all().find(|a| self.signs.who(*a).is_some())
    }

    /// Whether the two sign-ins before step 3 are done with.
    pub fn can_add(&self, github_skipped: bool) -> bool {
        self.agent().is_some() && (self.signs.who(SignInAgent::Gh).is_some() || github_skipped)
    }
}

/// Whether GitHub was skipped, here or on an earlier launch.
pub fn github_skipped(app: &App) -> bool {
    app.prefs.bool(GH_SKIPPED).unwrap_or(false)
}

/// The page came on screen. A scene may have set one up already, and keeps it.
pub fn opened(app: &mut App) {
    let tab = app.part_mut::<CloudTab>();
    if tab.page.is_some() {
        return;
    }
    tab.visits += 1;
    tab.page = Some(Page {
        visit: tab.visits,
        ..Page::default()
    });
    settle(app, false);
    refresh(app);
}

/// Reads the account again. A failed read keeps what was last read.
pub fn refresh(app: &mut App) {
    app.wait(app.cloud.refresh_cloud_bots(), |app, _, _| settle(app, false));
}

/// The page went, and everything on it but the account.
pub fn closed(app: &mut App) {
    app.part_mut::<CloudTab>().page = None;
    drop_floats(app);
}

/// Closes what the page had open. A menu whose button has gone would open by
/// itself with the next one.
fn drop_floats(app: &mut App) {
    signin::forget(app);
    let (hours, add) = (app.menu(HOURS_MENU).is_some(), app.menu(ADD_MENU).is_some());
    if hours || add {
        app.menu = None;
    }
}

/// Reads the server list as a connection opens. Told of a newer one before the
/// answer lands, it keeps that.
pub fn read_machines(app: &mut App) {
    app.part_mut::<CloudTab>().heard = false;
    app.call("list_servers", json!({}), |app, reply, _| land_first(app, reply));
}

/// That read's answer.
pub(crate) fn land_first(app: &mut App, reply: Reply) {
    match reply {
        _ if app.part_mut::<CloudTab>().heard => {}
        Ok(list) => land_machines(app, list),
        Err(e) => log::warn!("list_servers: {}", error_text(&e)),
    }
}

/// The server list as told, whenever it moves.
pub fn hear_machines(app: &mut App, list: Value) {
    app.part_mut::<CloudTab>().heard = true;
    land_machines(app, list);
}

pub fn land_machines(app: &mut App, list: Value) {
    let Ok(servers) = serde_json::from_value::<Vec<Server>>(list) else {
        return log::warn!("could not read the server list");
    };
    let was = app.cloud.servers();
    let came_up: Vec<String> = servers
        .iter()
        .filter(|s| up(s) && !was.iter().any(|w| w.id == s.id && up(w)))
        .map(|s| s.id.clone())
        .collect();
    app.cloud.set_servers(servers);
    app.part_mut::<CloudTab>().listed = true;
    for id in came_up {
        read_bots(app, &id, |_, _| {});
    }
    settle(app, true);
}

/// Reads the bots on `server` again. One that can't be reached keeps what it last said.
pub fn read_bots(app: &mut App, server: &str, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let id = server.to_string();
    app.call_to(Some(server), "list_bots", json!({}), move |app, reply, tx| {
        let bots = match reply {
            Ok(list) => serde_json::from_value(list).ok(),
            // From before bots: it has none to list.
            Err(e) => error_text(&e).contains("unknown command").then(Vec::new),
        };
        if let Some(bots) = bots {
            app.part_mut::<CloudTab>().bots.insert(id, bots);
            settle(app, false);
        }
        then(app, tx);
    });
}

/// Settles the page where `app.cloud` moved under it: another part may read the
/// account or land the server list too. Answers whether it did.
pub fn catch_up(app: &mut App) -> bool {
    let Some(tab) = app.part::<CloudTab>().filter(|t| t.page.is_some()) else {
        return false;
    };
    let now = Seen::now(app);
    let moved = now.servers != tab.seen.servers;
    if !moved && now.same_account(&tab.seen) {
        return false;
    }
    settle(app, moved);
    true
}

/// Brings the page in line with what it is drawn from, as React's effects do:
/// which half shows, the machine's start, the sign-ins' next read.
/// `machines_moved` says a new server list landed, whatever it says.
pub fn settle(app: &mut App, machines_moved: bool) {
    let seen = Seen::now(app);
    let machine = seen.servers.iter().find(|s| s.cloud_bot);
    let id = machine.map(|m| m.id.clone());
    let up = machine.is_some_and(up);
    let on = machine.filter(|m| m.on).map(|m| m.id.clone());
    let shown = match signed_out(seen.account.error.as_deref()) {
        true => None,
        false => seen.account.bots.as_ref().map(|b| b.plan.is_some()),
    };
    let tab = app.part_mut::<CloudTab>();
    tab.seen = seen;
    let has_bot = on.is_some_and(|id| tab.bots.get(&id).is_some_and(|b| !b.is_empty()));
    tab.visits += 1;
    let made = tab.visits;
    let Some(page) = &mut tab.page else { return };

    let Some(planned) = shown else {
        page.body = Body::Unread;
        page.plan = Flow::default();
        page.hours_error = None;
        return drop_floats(app);
    };
    if !planned {
        page.hours_error = None;
    }
    let wants_setup = planned && tab.listed && (!has_bot || page.adding);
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

    let was = page.signs().and_then(|s| s.at.clone()).and_then(|(id, _)| id);
    let moved_on = swapped || was != id;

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
    if (moved_on && app.menu(ADD_MENU).is_some()) || (!planned && app.menu(HOURS_MENU).is_some()) {
        app.menu = None;
    }
    if moved_on {
        signin::forget(app);
    }
    keep_step_3(app);
}

/// Step 3 starts over once it goes back to waiting, as its row does in React.
fn keep_step_3(app: &mut App) {
    let skipped = github_skipped(app);
    let machine = machine(app).is_some();
    if let Some(setup) = app.part_mut::<CloudTab>().setup_mut()
        && !(machine && setup.can_add(skipped))
    {
        setup.picked = None;
        setup.add = Flow::default();
    }
}

/// Reads who is signed in on the machine. Asleep, it answers nothing, so the
/// rows keep what it last said: looking never wakes it.
fn read_signs(app: &mut App) {
    let Some(server) = machine(app) else { return };
    let kept = app.cloud.kept_sign_ins(&server.id);
    let tab = app.part_mut::<CloudTab>();
    let visit = tab.visit_now();
    let steps = tab.steps_now();
    // The steps wait for the machine's own word; its rows start from the last.
    if steps.is_none()
        && let Some(signs) = tab.signs_mut()
        && (!up(&server) || signs.all.is_none())
    {
        signs.all = kept;
    }
    if !up(&server) {
        return;
    }
    app.wait(app.cloud.signed_in(&server.id), move |app, all, _| {
        let tab = app.part_mut::<CloudTab>();
        // One half's read must not land in the other: they start apart.
        if tab.visit(visit).is_some()
            && tab.steps_now() == steps
            && let Some(signs) = tab.signs_mut()
        {
            signs.all = Some(all);
            // Step 1 is done, and its menu's button gone with it.
            let done = tab.setup_mut().is_some_and(|s| s.agent().is_some());
            if done && app.menu(ADD_MENU).is_some() {
                app.menu = None;
            }
            keep_step_3(app);
        }
    });
}

/// Starts the machine, or wakes it. Retry's press too.
pub fn start_machine(app: &mut App) {
    let tab = app.part_mut::<CloudTab>();
    let visit = tab.visit_now();
    let steps = tab.steps_now();
    let Some(setup) = tab.setup_mut() else { return };
    setup.asked = true;
    setup.start = Flow {
        busy: true,
        error: None,
    };
    app.wait(app.cloud.start_bot_machine(), move |app, started, _| {
        let tab = app.part_mut::<CloudTab>();
        if tab.visit(visit).is_none() || tab.steps_now() != steps {
            return;
        }
        if let Some(setup) = tab.setup_mut() {
            // Answered once connected: a later pause, which every idle bot
            // machine takes, is woken again the next time it is seen down.
            setup.asked = started.is_err();
            setup.start = Flow {
                busy: false,
                error: started.err().map(|e| e.text),
            };
        }
    });
}

/// Opens `agent`'s sign-in on the machine.
pub fn sign_in(app: &mut App, agent: SignInAgent) {
    if let Some(machine) = machine(app) {
        signin::open(app, &machine.id, agent);
    }
}

/// Its dialog closed. `done` where somebody signed in.
pub fn signed_in(app: &mut App, done: bool) {
    if done {
        read_signs(app);
    }
}

pub fn skip_github(app: &mut App) {
    app.prefs.set(GH_SKIPPED, true);
}

pub fn pick(app: &mut App, bot: Option<String>) {
    if let Some(setup) = app.part_mut::<CloudTab>().setup_mut() {
        setup.picked = bot;
    }
}

/// What Subscribe and Buy hours do until `machines` lands: this app can't start
/// the machine, so nobody may pay for one here. [`subscribe`] and the hours menu,
/// with [`buy_hours`] behind it, are theirs again then.
pub fn not_yet(app: &mut App, tx: &mut Tx) {
    let note = "Can't buy this here yet\nThis app can't start Cloud machines yet, so nothing was opened or charged.";
    app.act(Action::Notice(note.into()), tx);
}

/// Opens the plan's checkout and follows it. It goes on past the page closing:
/// the reader is in their browser.
pub fn subscribe(app: &mut App) {
    let tab = app.part_mut::<CloudTab>();
    let visit = tab.visit_now();
    let Some(page) = &mut tab.page else { return };
    page.plan = Flow {
        busy: true,
        error: None,
    };
    app.wait(app.cloud.subscribe(Cancel::default()), move |app, done, _| {
        if let Some(page) = app.part_mut::<CloudTab>().visit(visit) {
            page.plan = Flow {
                busy: false,
                error: done.err().map(|e| e.text),
            };
        }
        settle(app, false);
    });
}

pub fn manage(app: &mut App) {
    let visit = app.part_mut::<CloudTab>().visit_now();
    app.wait(app.cloud.manage_bots(), move |app, done, _| {
        // As React leaves it: a failure stays until Subscribe clears it.
        if let (Some(page), Err(e)) = (app.part_mut::<CloudTab>().visit(visit), done) {
            page.plan.error = Some(e.text);
        }
    });
}

pub fn buy_hours(app: &mut App, dollars: f64) {
    let visit = app.part_mut::<CloudTab>().visit_now();
    app.wait(app.cloud.buy_hours(dollars), move |app, done, _| {
        if let (Some(page), Err(e)) = (app.part_mut::<CloudTab>().visit(visit), done) {
            page.hours_error = Some(e.text);
        }
    });
}

/// The bots on this machine, which are the ones that can move.
pub fn bots_here(app: &App) -> impl Iterator<Item = &Bot> {
    app.store.bots.iter().filter(|b| server_of_path(&b.path) == LOCAL)
}

/// This machine's bot picked to move, if it is still here.
pub fn picked(app: &App) -> Option<&Bot> {
    let Body::Setup(setup) = &app.part::<CloudTab>()?.page.as_ref()?.body else {
        return None;
    };
    let picked = setup.picked.as_ref()?;
    bots_here(app).find(|b| b.id == *picked)
}

/// What step 3's button says.
pub fn add_label(app: &App) -> String {
    picked(app).map_or_else(|| format!("Create {BOT_NAME}"), |b| format!("Move {}", b.name))
}

/// Makes Cloud Bot on the machine, or moves the picked bot there, and opens its chat.
pub fn add_bot(app: &mut App) {
    let bot = picked(app).cloned();
    let Some(to) = machine(app).map(|m| m.id) else { return };
    let tab = app.part_mut::<CloudTab>();
    let visit = tab.visit_now();
    let Some(page) = &mut tab.page else { return };
    let Body::Setup(setup) = &mut page.body else { return };
    let Some(agent) = setup.agent() else { return };
    page.adding = true;
    setup.add = Flow {
        busy: true,
        error: None,
    };
    let done = move |app: &mut App, chat: Reply, tx: &mut Tx| {
        // The chat opens even where the reader has left the page, as React's does.
        let opened = chat.map(|chat| open_chat(app, chat, tx));
        let tab = app.part_mut::<CloudTab>();
        if let Some(page) = tab.visit(visit) {
            page.adding = false;
            if let Body::Setup(setup) = &mut page.body
                && setup.add.busy
            {
                setup.add = Flow {
                    busy: false,
                    error: opened.err().map(|e| error_text(&e)),
                };
            }
        }
        settle(app, false);
    };
    match bot {
        Some(bot) => move_here(app, bot, to, agent, done),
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
    agent: SignInAgent,
    done: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    // `DEFAULT_AVATAR`: white, over the hue a build with no colour names draws.
    let avatar = json!({ "shape": "round", "hue": 250, "colour": "white" });
    let args = json!({ "name": BOT_NAME, "avatar": avatar });
    let server = to.clone();
    app.call_to(Some(&server), "create_bot", args, move |app, made, tx| {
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
    agent: SignInAgent,
    done: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    app.wait(app.cloud.move_bot(&bot.id, LOCAL, &to), move |app, moved, tx| {
        let moved = match moved {
            Ok((bot, _)) => bot,
            Err(Error { text, .. }) => return done(app, Err(text.into()), tx),
        };
        app.read(ui_base::store::Read::Bots);
        let server = to.clone();
        read_bots(app, &server, move |app, _| {
            // Read from the machine itself: this app hears of the moved chat in
            // its own time, and looking too soon would start a second one.
            let args = json!({ "archived": false });
            let server = to.clone();
            app.call_to(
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
    agent: SignInAgent,
    done: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    // Of what the machine signs in to, GitHub alone is no agent.
    let on = agent.harness().unwrap_or(Harness::ClaudeCode);
    let args = json!({ "harness": on });
    let server = to.clone();
    app.call_to(Some(&server), "list_models", args, move |app, models, _| {
        // The agent's default where the machine serves it, else its first.
        let first = ModelPick {
            harness: on,
            model: default_model_for(on).unwrap_or_default(),
            effort: None,
            fast: false,
        };
        let model = usable_pick(first, &models_of(models.ok())).model;
        let stance = app.store.stance_for(on, ApprovalPolicy::Auto, true, &to);
        let args = json!({
            "id": bot,
            "harness": on,
            "model": model,
            "effort": null,
            "fast": false,
            "permissionMode": stance,
        });
        app.call_to(Some(&to), "start_bot", args, done);
    });
}
