//! The steps once the plan is bought and no bot lives on Cloud yet
//! (`CloudBotsSetup.tsx`): the machine, made the moment the plan shows, one
//! agent's sign-in, GitHub's or a skip, and a bot made or moved there, whose
//! chat opens.

use rune::{Color, Cursor, El, GridTrack, col, el, icon, row, text};
use ui_base::cloud::{Server, ServerStatus, SignInAgent};
use ui_base::dray_core::bots::Bot;
use ui_base::kit::{Look, Variant, focus_ring, shadows, spinner};
use ui_base::platform::MACHINE;
use ui_base::{App, faces, fade, icons, radius, type_};

use crate::agents::more_on;
use crate::glyphs;
use crate::marks::mark;
use crate::page::{SPECS, add_agent};
use crate::rows::{button, failed, failure};
use crate::state::{self, BOT_NAME, Setup};
use icons::dray;
use ui_settings_rows::{CardRow, IconTile, Section, Status, card};

pub fn draw(app: &App, machine: Option<&Server>, setup: &Setup) -> El {
    let look = app.look();
    let ready = machine.is_some_and(|m| m.status == ServerStatus::Connected);
    let agent = setup.agent();
    let github = setup.signs.who(SignInAgent::Gh);
    let skipped = state::github_skipped(app);
    let last = match setup.can_add(skipped) && machine.is_some() {
        true => add_bot(app, setup),
        false => CardRow::new("Add a bot")
            .icon(step(look, 3, Step::Waiting))
            .dim(true)
            .build(look),
    };
    let rows = [
        machine_row(look, ready, setup),
        agent_row(app, machine, ready, setup, agent),
        github_row(look, agent.is_some(), github, skipped),
        last,
    ];
    let error = setup.start.error.as_ref().filter(|_| !setup.start.busy);
    Section::new("Set up")
        .child(card(look, rows))
        .children(failure(look, error))
        .build(look)
}

fn machine_row(look: &Look, ready: bool, setup: &Setup) -> El {
    let c = &look.c;
    let tile = IconTile::new(&dray::CLOUD).status(ready.then_some(Status::Connected));
    let row = CardRow::new("Cloud machine").icon(tile.build(look)).detail(SPECS);
    let end = if ready {
        None
    } else if setup.start.error.is_some() && !setup.start.busy {
        let retry = button("cloud/start", "Retry", Variant::Outline).build(look);
        Some(retry.on_press(|app: &mut App| state::start_machine(app)))
    } else {
        let starting = row_of(6.0)
            .px(8.0)
            .child(spinner(14.0, c.muted_foreground))
            .child(text("Starting").font(type_::UI).color(c.muted_foreground));
        Some(starting)
    };
    row.children(end).build(look)
}

fn agent_row(app: &App, machine: Option<&Server>, ready: bool, setup: &Setup, agent: Option<SignInAgent>) -> El {
    let look = app.look();
    let c = &look.c;
    let state = if agent.is_some() { Step::Done } else { Step::Active };
    let row = CardRow::new("Sign in to an agent").icon(step(look, 1, state));
    if let Some(agent) = agent {
        let who = setup.signs.who(agent).unwrap_or_default();
        let line = row_of(4.0).w_full().child(mark(agent, 12.0, c.muted_foreground)).child(
            text(format!("{} · {who}", agent.label()))
                .font(type_::XS)
                .color(c.muted_foreground)
                .wrap()
                .shrink(),
        );
        return row.detail(line).build(look);
    }
    let held = !ready || setup.signs.all.is_none();
    let sign_in = |agent: SignInAgent| {
        button(
            &format!("cloud/sign-in/{}", agent.label()),
            agent.label(),
            Variant::Outline,
        )
        .leading(mark(agent, 14.0, c.foreground))
        .disabled(held)
        .build(look)
        .on_press(move |app: &mut App| state::sign_in(app, agent))
    };
    row.children([sign_in(SignInAgent::Claude), sign_in(SignInAgent::Codex)])
        .children(add_agent(app, more_on(machine), "More", Variant::Secondary, held))
        .build(look)
}

fn github_row(look: &Look, agent: bool, who: Option<&str>, skipped: bool) -> El {
    let state = match (who, skipped, agent) {
        (Some(_), ..) => Step::Done,
        (_, true, _) => Step::Skipped,
        (.., true) => Step::Active,
        _ => Step::Waiting,
    };
    let line = who.or(skipped.then_some("Skipped"));
    let quiet = |key, label| button(key, label, Variant::Ghost).muted().build(look);
    let sign_in = |b: El| b.on_press(|app: &mut App| state::sign_in(app, SignInAgent::Gh));
    let end = match (agent && who.is_none(), skipped) {
        (false, _) => Vec::new(),
        (true, true) => vec![sign_in(quiet("cloud/sign-in/GitHub", "Sign in"))],
        (true, false) => {
            let loud = button("cloud/sign-in/GitHub", "Sign in", Variant::Outline)
                .leading(mark(SignInAgent::Gh, 14.0, look.c.foreground))
                .build(look);
            vec![
                quiet("cloud/skip", "Skip").on_press(|app: &mut App| state::skip_github(app)),
                sign_in(loud),
            ]
        }
    };
    let row = CardRow::new("Sign in to GitHub")
        .icon(step(look, 2, state))
        .dim(!agent && who.is_none() && !skipped)
        .children(end);
    match line {
        Some(line) => row.detail(line),
        None => row,
    }
    .build(look)
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Waiting,
    Active,
    Done,
    Skipped,
}

/// A step's state where a row's tile sits: its number, dark once it is the one
/// to do, then a check or a skip.
fn step(look: &Look, n: u8, state: Step) -> El {
    let c = &look.c;
    let disc = row().size(20.0, 20.0).center().radius(10.0);
    let number = |ink: Color| {
        let font = rune::TextStyle {
            line_height: 16.0,
            ..type_::semibold(type_::TINY)
        };
        text(n.to_string()).font(font).color(ink)
    };
    let (name, disc) = match state {
        Step::Done => (
            "done",
            disc.fill(c.accent_add)
                .child(icon(&glyphs::CHECK, 12.0).color(Color::WHITE)),
        ),
        Step::Skipped => (
            "skipped",
            disc.fill(fade(c.foreground, 0.1))
                .child(icon(&glyphs::SKIP, 12.0).color(c.muted_foreground)),
        ),
        Step::Active => ("active", disc.fill(c.foreground).child(number(c.background))),
        Step::Waiting => (
            "waiting",
            disc.border(1.5, fade(c.foreground, 0.15))
                .child(number(c.muted_foreground)),
        ),
    };
    row()
        .size(32.0, 32.0)
        .center()
        .role("img")
        .label(format!("Step {n}, {name}"))
        .child(disc)
}

/// Step 3: a new bot, or one of this machine's moved over. The pick is a raised
/// tile; one button does it and opens the bot's chat.
fn add_bot(app: &App, setup: &Setup) -> El {
    let look = app.look();
    let c = &look.c;
    let picked = state::picked(app).map(|b| b.id.as_str());
    let plus = row()
        .size(24.0, 24.0)
        .center()
        .radius(12.0)
        .border(1.5, fade(c.foreground, 0.25))
        // Nine dashes round the ring, as Chrome fits them.
        .border_dash(4.5, 3.35)
        .child(icon(&glyphs::PLUS, 12.0).color(c.muted_foreground));
    let mut tiles = vec![choice(look, None, picked.is_none(), BOT_NAME, plus)];
    tiles.extend(state::bots_here(app).map(|b| {
        let on = picked == Some(b.id.as_str());
        choice(look, Some(&b.id), on, &b.name, face(look, b))
    }));
    let grid = el()
        .w_full()
        .role("radiogroup")
        .label("Bot")
        .grid_columns(&[GridTrack::minmax(GridTrack::fixed(0.0), GridTrack::fr(1.0)); 3])
        .gap(8.0)
        .children(tiles);
    let working = picked.is_some_and(|id| app.store.bot_working(id));
    let mut go = button("cloud/add-bot", state::add_label(app), Variant::Default).disabled(setup.add.busy || working);
    if setup.add.busy {
        go = go.leading(spinner(14.0, c.button_primary_foreground));
    }
    let go = go.build(look).on_press(|app: &mut App| state::add_bot(app));
    let mut row = CardRow::new("Add a bot").icon(step(look, 3, Step::Active)).child(go);
    if setup.there.is_none() {
        row = row.below(grid);
    }
    match &setup.add.error {
        Some(e) => row.below(failed(look, e)),
        None => row,
    }
    .build(look)
}

fn face(look: &Look, bot: &Bot) -> El {
    let own = bot.avatar.as_ref().map(|a| faces::Avatar {
        shape: a.shape.clone(),
        hue: a.hue as f32,
        colour: a.colour.clone(),
    });
    faces::Face::new(&bot.id, own.as_ref()).size(24.0).still().el(look)
}

/// One bot to pick: `None` is the new one.
fn choice(look: &Look, bot: Option<&str>, on: bool, name: &str, face: El) -> El {
    let c = &look.c;
    let place = bot.map_or("New".into(), |_| format!("This {MACHINE}"));
    let line = row_of(4.0)
        .children(bot.map(|_| icon(&dray::LAPTOP, 12.0).color(c.muted_foreground)))
        .child(text(place.clone()).font(type_::XS).color(c.muted_foreground));
    let words = col()
        .w_full()
        .min_w(0.0)
        .gap(2.0)
        .child(text(name).font(type_::medium(type_::UI)).color(c.foreground).truncate())
        .child(line);
    let check = || {
        row()
            .size(16.0, 16.0)
            .center()
            .radius(8.0)
            .fill(c.foreground)
            .child(icon(&glyphs::CHECK_BOLD, 10.0).color(c.background))
            .pin(None, Some(12.0), Some(12.0), None)
    };
    let tile = col()
        .key(format!("cloud/bot/{}", bot.unwrap_or("new")))
        .role("radio")
        .label(format!("{name} {place}"))
        .checked(on)
        .min_w(0.0)
        .padding(12.0)
        .gap(8.0)
        .radius(radius::XL)
        .cursor(Cursor::Pointer)
        .child(row().child(face))
        .child(words)
        .children(on.then(check));
    let tile = match on {
        true => shadows(tile.fill(c.popover), RAISED),
        false => tile.fill(fade(c.foreground, 0.04)).hover_fill(fade(c.foreground, 0.07)),
    };
    let id = bot.map(String::from);
    focus_ring(look, tile).on_press(move |app: &mut App| state::pick(app, id.clone()))
}

/// The picked tile's own shadow, black in every palette as React has it.
const RAISED: [rune::Shadow; 2] = [shadow(2.0, 8.0, 0.0, 0.08), shadow(0.0, 0.0, 1.0, 0.06)];

const fn shadow(y: f32, blur: f32, spread: f32, alpha: f32) -> rune::Shadow {
    let color = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: alpha,
    };
    rune::Shadow {
        x: 0.0,
        y,
        blur,
        spread,
        color,
        inset: false,
    }
}

fn row_of(gap: f32) -> El {
    row().gap(gap).items_center()
}
