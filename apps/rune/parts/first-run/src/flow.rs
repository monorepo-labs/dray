//! Face, colour, name, agent, imports and first task, from the first to the
//! bot's chat (`BotFlow` in `Onboarding.tsx`).

use std::time::Duration;

use rune::{Color, El, KeyEvent, ScrollSpec, TextEdit, Tx, col, row};
use ui_base::dray_core::analytics::OnboardingStep;
use ui_base::dray_core::dray_account::DrayUser;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::ModelId;
use ui_base::faces::Avatar;
use ui_base::kit::brand_tiles;
use ui_base::onboarding::{self, DrayBotAsk};
use ui_base::shell::TITLEBAR;
use ui_base::store::LOCAL;
use ui_base::{Action, App, Cover, Detail, Outcome, Place, Report, Value, json, window_controls};
use ui_signin::{AccountState, accounts};

use crate::ID;
use crate::colour::Faces;
use crate::face::Carousel;
use crate::harness::Picks;
use crate::import::Import;
use crate::page::RISE;
use crate::reader_name::reader_name;
use crate::task::Task;
use crate::{colour, face, harness, import, name, task};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Face,
    Colour,
    Name,
    Harness,
    Import,
    Task,
}

/// The bot being made: Dray Bot.
#[derive(Clone, Debug, PartialEq)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub avatar: Option<Avatar>,
}

impl Bot {
    /// Reads one off the wire.
    pub fn read(bot: &Value) -> Option<Bot> {
        let avatar = &bot["avatar"];
        let avatar = avatar["shape"].as_str().map(|shape| Avatar {
            shape: shape.into(),
            hue: avatar["hue"].as_f64().unwrap_or_default() as f32,
            colour: avatar["colour"].as_str().map(str::to_string),
        });
        Some(Bot {
            id: bot["id"].as_str()?.into(),
            name: bot["name"].as_str()?.into(),
            avatar,
        })
    }
}

/// Where the flow is, from its first frame to its last.
#[derive(Default)]
pub struct Flow {
    pub on: bool,
    /// Moves with every start and end, so an answer to one that is over lands nowhere.
    pub run: u64,
    pub step: Step,
    /// The window's clock at the frame being drawn.
    pub clock: f64,
    /// The clock when this step came up. `None` before its first frame.
    since: Option<f64>,
    /// The clock every face runs on: when the first of them was drawn.
    breath: Option<f64>,
    /// A snapshot's, which stays at the moment it was put.
    held: bool,
    pub bot: Option<Bot>,
    pub avatar: Avatar,
    pub reader: Option<String>,
    pub name: TextEdit,
    pub name_error: Option<String>,
    pub agent: Option<(Harness, ModelId)>,
    pub carousel: Carousel,
    pub colours: Faces,
    pub picks: Picks,
    pub import: Import,
    pub task: Task,
}

impl Flow {
    /// The bot's name, once it has one of the reader's.
    pub fn bot_name(&self) -> &str {
        self.bot.as_ref().map_or(&self.name.text, |b| &b.name)
    }

    fn wear(&mut self, avatar: Avatar, still: bool) {
        self.avatar = avatar;
        match self.step {
            Step::Face => self.carousel.show(&self.avatar, self.clock),
            Step::Colour => self.colours.show(&self.avatar, self.clock, still),
            _ => {}
        }
    }

    /// Moves everything on to `clock`. Answers whether anything moved.
    fn tick(&mut self, clock: f64, still: bool) -> bool {
        let was = std::mem::replace(&mut self.clock, clock);
        self.breath.get_or_insert(clock);
        let first = self.since.is_none();
        let since = *self.since.get_or_insert(clock);
        let rising = first || (!still && was - since < f64::from(RISE));
        let moved = match self.step {
            Step::Face => self.carousel.frame(clock),
            Step::Colour => self.colours.frame(clock),
            Step::Task => task::frame(&mut self.task, clock, was) && !still,
            _ => false,
        };
        rising | moved
    }
}

/// The flow, for a handler.
pub fn flow(app: &mut App) -> &mut Flow {
    app.part_mut()
}

/// The flow, for drawing. `None` while it is not up.
pub fn shown(app: &App) -> Option<&Flow> {
    app.part::<Flow>().filter(|f| f.on)
}

/// The flow a call was made in, unless it has gone since.
pub fn still(app: &mut App, run: u64) -> Option<&mut Flow> {
    Some(flow(app)).filter(|f| f.on && f.run == run)
}

/// The clock the faces run on.
pub fn breath(app: &App) -> f64 {
    let began = shown(app).and_then(|f| f.breath);
    began.unwrap_or_else(ui_base::faces::now)
}

fn local(app: &mut App, cmd: &str, land: impl FnOnce(&mut App, Value) + Send + 'static) {
    let run = flow(app).run;
    app.call_to(Some(LOCAL), cmd, json!({}), move |app, reply, _| {
        if still(app, run).is_some() {
            land(app, reply.unwrap_or_default());
        }
    });
}

/// Starts on the face.
pub fn start(app: &mut App) {
    let run = flow(app).run + 1;
    let mut it = Flow {
        on: true,
        run,
        ..Flow::default()
    };
    it.carousel.show(&it.avatar, 0.0);
    *flow(app) = it;
    accounts::open(app, ID, LOCAL, "");
    let still = app.window.get().reduced_motion;
    local(app, "list_bots", move |app, bots| {
        let bots = bots.as_array().map_or(&[][..], Vec::as_slice);
        let welcome = |b: &&Value| b["welcome"].as_str().is_some_and(|w| !w.is_empty());
        let bot = bots.iter().find(welcome).or(bots.first()).and_then(Bot::read);
        let it = flow(app);
        if let Some(avatar) = bot.as_ref().and_then(|b| b.avatar.clone()) {
            it.wear(avatar, still);
        }
        it.bot = bot;
    });
    local(app, "account_state", |app, account| {
        let user = serde_json::from_value::<DrayUser>(account["user"].clone()).ok();
        if user.is_some() {
            flow(app).reader = reader_name(user.as_ref(), None);
            return;
        }
        local(app, "get_integrations", |app, found| {
            let github = serde_json::from_value(found["github"].clone()).ok();
            flow(app).reader = reader_name(None, github.as_ref());
        });
    });
    import::scan(app, |_, _| ());
    report(app, OnboardingStep::Bot);
}

fn report(app: &mut App, step: OnboardingStep) {
    app.report(Report::Onboarding(step, Outcome::Shown, Detail::default()));
}

/// Takes it off the screen, wherever it was.
fn stop(app: &mut App) {
    let run = flow(app).run + 1;
    *flow(app) = Flow { run, ..Flow::default() };
    accounts::shut(app, ID);
}

/// It is done, for good: the bot's chat is next, on `ask`.
pub fn end(app: &mut App, ask: DrayBotAsk, tx: &mut Tx) {
    onboarding::finish(app);
    onboarding::ask_to_open_dray_bot(app, ask);
    stop(app);
    app.act(Action::Uncovered, tx);
}

/// Goes to `step`.
pub fn go(app: &mut App, step: Step) {
    let it = flow(app);
    if it.step == step {
        return;
    }
    (it.step, it.since) = (step, None);
    match step {
        Step::Colour => it.colours = Faces::new(&it.avatar),
        Step::Name => it.name.focused = true,
        Step::Harness => harness::follow(app),
        Step::Import => report(app, OnboardingStep::Import),
        Step::Task => task::open(app),
        Step::Face => {}
    }
}

/// The step after the bot has its agent: what there is to import, where there is any.
pub fn after_agent(app: &mut App) {
    let found = flow(app).import.projects.as_ref().is_some_and(|p| !p.is_empty());
    go(app, if found { Step::Import } else { Step::Task });
}

/// The agents signed in here, in the picker's order.
pub fn ready(app: &App) -> Vec<Harness> {
    let known = accounts::shown(app, ID).and_then(|a| a.agents.as_ref());
    let signed_in = |h: &Harness| {
        let agent = known.into_iter().flat_map(|all| all.iter()).find(|a| a.harness == *h);
        agent.is_some_and(|a| a.installed && a.accounts.iter().any(|a| a.state == AccountState::LoggedIn))
    };
    // fx runs on macOS and Linux alone.
    let offered = |h: &Harness| !(cfg!(windows) && *h == Harness::Fx);
    let all = ui_base::agents::AGENTS.into_iter();
    all.filter(|h| offered(h) && signed_in(h)).collect()
}

/// The window came back to the front, maybe from signing an agent in.
pub fn focused(app: &mut App) {
    if flow(app).on {
        accounts::refresh(app, ID);
    }
}

/// Comes up as setup goes, unless the gate is up instead.
pub fn follow_setup(app: &mut App) {
    if shown(app).is_none() && onboarding::bot_due(app) && app.cover() != Some(Cover::Instead) {
        start(app);
    }
}

/// Before each frame. Answers whether what is drawn has moved.
pub fn frame(clock: f64, app: &mut App, tx: &mut Tx) -> bool {
    let on = shown(app).is_some();
    // It is the app's own, so it goes with it behind a gate that takes its place.
    let gated = || app.cover() == Some(Cover::Instead);
    if on && gated() {
        stop(app);
        return true;
    }
    if !on {
        if !onboarding::bot_due(app) || gated() {
            return false;
        }
        start(app);
    }
    if flow(app).step == Step::Harness {
        harness::follow(app);
    }
    let still = app.window.get().reduced_motion;
    let it = flow(app);
    if it.held {
        return false;
    }
    let moved = it.tick(clock, still);
    if moved {
        tx.wake_after(Duration::ZERO);
    }
    moved
}

/// A key pressed anywhere: the page has them all.
pub fn key(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let held = key.mods;
    if shown(app).is_none() || held.cmd || held.ctrl || held.alt || held.logo {
        return false;
    }
    match flow(app).step {
        Step::Face => face::key(app, &key.key, tx),
        Step::Colour => colour::key(app, &key.key, tx),
        Step::Name => name::key(app, &key.key, tx),
        Step::Harness => harness::key(app, &key.key, tx),
        Step::Import => import::key(app, &key.key, tx),
        Step::Task => task::key(app, &key.key, tx),
    }
}

/// The black page the flow draws on, over everything.
pub fn page(app: &App) -> Option<El> {
    let it = shown(app)?;
    let since = it.since.map_or(0.0, |since| (it.clock - since) as f32);
    let t = if app.window.get().reduced_motion { RISE } else { since };
    let step = match it.step {
        Step::Face => face::page(app, t),
        Step::Colour => colour::page(app, t),
        Step::Name => name::page(app, t),
        Step::Harness => harness::page(app, t),
        Step::Import => import::page(app, t),
        Step::Task => task::page(app, t),
    };
    let header = row()
        .key("first-run/titlebar")
        .w_full()
        .h(TITLEBAR)
        .shrink_by(0.0)
        .items_center()
        .justify_end()
        .window_drag()
        .children(app.draw(Place::MuteButton))
        .children(window_controls(app));
    let main = col()
        .key(format!("first-run/{:?}", it.step))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .children(step);
    let page = col()
        .key("first-run")
        .w_full()
        .h_full()
        .clip_x()
        .clip_y()
        .fill(Color::BLACK)
        .instant_changes()
        .child(brand_tiles(app.window.get().size))
        .child(header)
        .child(main);
    Some(page)
}

/// Puts the flow on `step`, all of it landed, and keeps it there: what a
/// snapshot draws.
pub fn hold(app: &mut App, step: Step) {
    go(app, step);
    advance(app, 9.0);
}

/// Moves the flow `secs` on, and keeps it there.
pub fn advance(app: &mut App, secs: f64) {
    let it = flow(app);
    it.held = true;
    // The frame it all sets off on, then the one asked for.
    let now = it.clock;
    it.tick(now, false);
    it.tick(now + secs, false);
}
