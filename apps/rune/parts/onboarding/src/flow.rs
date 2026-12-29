//! Welcome, then setup, and on to the sign-in gate (`SetupFlow` in `Onboarding.tsx`).

use std::time::Duration;

use rune::{Color, El, Tx, col, row};
use ui_base::dray_core::analytics::{GhFound, OnboardingStep};
use ui_base::shell::TITLEBAR;
use ui_base::{Action, App, Detail, Outcome, Place, window_controls};

use crate::agents::{self, State};
use crate::setup::{Stagger, github_shown};
use crate::track;
use crate::{github, music, setup, shimmer, welcome};

/// How long a finished setup stays on screen before the flow moves on by itself.
const READY_HOLD: f64 = 1.6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Welcome,
    Setup,
}

/// Where the flow is, from its first frame to its last.
#[derive(Default)]
pub struct Flow {
    on: bool,
    pub step: Step,
    /// The window's clock when this step came up. `None` before its first frame.
    since: Option<f64>,
    /// Seconds into the step, as last drawn.
    at: f32,
    stagger: Stagger,
    /// When everything was ready.
    ready: Option<f64>,
    /// Setup's own showing has been told.
    reported: bool,
    /// A snapshot's, which stays where it was put.
    held: bool,
}

fn flow(app: &mut App) -> &mut Flow {
    app.part_mut()
}

/// Whether the flow is running, so its reads follow the window.
pub fn running(app: &App) -> bool {
    app.part::<Flow>().is_some_and(|f| f.on)
}

/// Starts on the welcome. The machine is looked over meanwhile.
pub fn start(app: &mut App) {
    *flow(app) = Flow {
        on: true,
        ..Flow::default()
    };
    agents::open(app);
    github::read(app);
    track::report(app, OnboardingStep::Welcome, Outcome::Shown, Detail::default());
}

/// Before each frame. Answers whether what is drawn has moved.
pub fn frame(clock: f64, app: &mut App, tx: &mut Tx) -> bool {
    if !running(app) {
        return false;
    }
    agents::follow(app);
    let still = app.window.get().reduced_motion;
    let it = flow(app);
    if it.held {
        return false;
    }
    let first = it.since.is_none();
    let t = clock - *it.since.get_or_insert(clock);
    let was = std::mem::replace(&mut it.at, t as f32);
    match it.step {
        Step::Welcome => {
            if first {
                // The music starts with the logo and plays to its end, past onboarding.
                music::start(app, welcome::MUSIC_UP_AT);
                shimmer::play(app, welcome::SHIMMER_AT);
            }
            if t as f32 >= welcome::NEXT_AT {
                next(app, clock);
                tx.wake_after(Duration::ZERO);
                return true;
            }
            let left = welcome::NEXT_AT - t as f32;
            let moves = welcome::moves_in(t as f32).filter(|_| !still);
            wake(tx, moves.map_or(left, |wait| wait.min(left)).into());
            first || (!still && welcome::moves_in(was) == Some(0.0))
        }
        Step::Setup => {
            let rising = !still && was < welcome::RISEN;
            if rising {
                wake(tx, 0.0);
            }
            look(clock, app, tx) || rising
        }
    }
}

fn wake(tx: &mut Tx, secs: f64) {
    tx.wake_after(Duration::from_secs_f64(secs.max(0.0)));
}

fn next(app: &mut App, clock: f64) {
    track::report(app, OnboardingStep::Welcome, Outcome::Done, Detail::default());
    let it = flow(app);
    it.step = Step::Setup;
    it.since = Some(clock);
    it.at = 0.0;
}

/// Setup's own timers: the answers landing, and the move on once all is ready.
fn look(clock: f64, app: &mut App, tx: &mut Tx) -> bool {
    let states: Vec<_> = agents::rows(app).iter().map(|r| r.state).collect();
    let gh = github::state(app).0;
    report_found(app, &states, gh);

    let it = flow(app);
    let was = it.stagger.shown;
    if let Some(wait) = it.stagger.step(clock, &states) {
        wake(tx, wait);
    }
    let landed = it.stagger.shown != was;
    let shown = it.stagger.shown(&states);
    let done = shown.iter().all(|s| *s != State::Checking)
        && states.contains(&State::Ready)
        && github_shown(&shown, gh) == State::Ready;
    if !done {
        it.ready = None;
        return landed;
    }
    let held = clock - *it.ready.get_or_insert(clock);
    if held < READY_HOLD {
        wake(tx, READY_HOLD - held);
        return landed;
    }
    finish(app, tx);
    true
}

/// What the machine had when setup first answered: why a reader stalls here
/// reads off this.
fn report_found(app: &mut App, states: &[State], gh: State) {
    let looked = gh != State::Checking && !states.contains(&State::Checking);
    if !looked || flow(app).reported {
        return;
    }
    flow(app).reported = true;
    let count = |is: fn(&State) -> bool| Some(states.iter().filter(|s| is(s)).count() as u8);
    let found = Detail {
        agents_installed: count(|s| *s != State::Install),
        agents_signed_in: count(|s| *s == State::Ready),
        gh: Some(match gh {
            State::Install => GhFound::Missing,
            State::Ready => GhFound::Ready,
            _ => GhFound::SignedOut,
        }),
        ..Detail::default()
    };
    track::report(app, OnboardingStep::Setup, Outcome::Shown, found);
}

fn finish(app: &mut App, tx: &mut Tx) {
    track::report(app, OnboardingStep::Setup, Outcome::Done, Detail::default());
    ui_base::onboarding::finish_setup(app);
    // First, since the accounts are read for as long as it runs.
    *flow(app) = Flow::default();
    agents::shut(app);
    github::shut(app);
    app.act(Action::Uncovered, tx);
}

/// The window came back to the front.
pub fn focused(app: &mut App) {
    if running(app) {
        agents::focused(app);
        github::read(app);
    }
}

/// The black page the flow draws on, over everything.
pub fn page(app: &App) -> Option<El> {
    let it = app.part::<Flow>().filter(|f| f.on)?;
    let reduced = app.window.get().reduced_motion;
    let (mute, body) = match it.step {
        Step::Welcome => (None, welcome::page(it.at, reduced)),
        Step::Setup => {
            let at = if reduced { welcome::RISEN } else { it.at };
            (app.draw(Place::MuteButton), setup::page(app, it.stagger, at))
        }
    };
    let header = row()
        .key("onboarding/titlebar")
        .w_full()
        .h(TITLEBAR)
        .items_center()
        .justify_end()
        .window_drag()
        .children(mute)
        .children(window_controls(app));
    let page = col()
        .key("onboarding")
        .w_full()
        .h_full()
        .clip_x()
        .clip_y()
        .fill(Color::BLACK)
        .instant_changes()
        .child(header)
        .child(body);
    Some(page)
}

/// Puts the flow `at` seconds into `step` with `shown` of the cards answered, and
/// keeps it there: what a snapshot draws.
pub fn hold(app: &mut App, step: Step, at: f32, shown: usize) {
    let it = flow(app);
    it.step = step;
    it.at = at;
    it.stagger = Stagger::default();
    it.stagger.shown = shown;
    it.held = true;
}
