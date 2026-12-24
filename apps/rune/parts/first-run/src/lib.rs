//! First launch, the second half (#2190): the reader makes Dray Bot their own
//! (face, colour, name, agent), brings in sessions from their other agents and
//! picks its first task. It stands over the app, past the sign-in gate, so it
//! greets a signed-in reader by name, and it ends in Dray Bot's chat, the task
//! sent there. `onboarding` draws the first half.
//!
//! Also what a first launch sets up unseen: the bundled `dray` command, and the
//! mark of a reader who went through all this in the app before this one.

mod carry;
mod cli;
mod colour;
mod face;
mod flow;
mod harness;
mod import;
mod name;
mod page;
mod reader_name;
mod task;
#[cfg(test)]
mod tests;
mod tween;

use rune::{El, KeyEvent, Tx};
use ui_base::{Action, App, Cover, Part, Place};

pub use flow::{Step, advance, hold, start};

/// The part's own id, and the name its reading of the accounts goes by.
const ID: &str = "first-run";

pub struct FirstRun;

/// Presses a key on the page, as a snapshot does.
pub fn press(app: &mut App, key: rune::Key) {
    flow::key(app, &key.into(), &mut Tx::default());
}

/// Types the bot's name.
pub fn name(app: &mut App, name: &str) {
    flow::flow(app).name.replace_text(name);
}

/// Opens the list of projects under the first task's headline.
pub fn switch_project(app: &mut App) {
    task::toggle(app);
}

impl Part for FirstRun {
    fn id(&self) -> &'static str {
        ID
    }

    // Listed ahead of `onboarding`, whose own `init` works out what this launch owes.
    fn init(&self, app: &mut App) {
        carry::over(app);
    }

    fn opened(&self, app: &mut App) {
        cli::install(app);
    }

    fn cover(&self, app: &App) -> Option<Cover> {
        flow::shown(app).map(|_| Cover::Over)
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Cover => flow::page(app),
            _ => None,
        }
    }

    // Setup ends after this part's `frame` has had its turn, and the app must not
    // show in between.
    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        if *action == Action::Uncovered {
            flow::follow_setup(app);
        }
        false
    }

    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        flow::frame(clock, app, tx)
    }

    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        flow::key(app, key, tx)
    }

    fn focus(&self, focused: bool, app: &mut App, _: &mut Tx) {
        if focused {
            flow::focused(app);
        }
    }
}
