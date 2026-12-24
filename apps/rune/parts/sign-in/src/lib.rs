//! The account gate and its nudge (#1277, #1590): the page a signed-out reader
//! meets in place of the app or over it, and when a reader who skipped it must
//! sign in after all.

mod gate;
mod marks;
mod nudge;
mod page;
#[cfg(test)]
mod tests;

use rune::{El, Tx};
use ui_base::sign_in::gates_sign_in;
use ui_base::{Action, App, Cover, Part, Place, Value};

use gate::Gate;
pub use gate::{launch, stand};

const ID: &str = "sign-in";

pub struct SignIn;

impl Part for SignIn {
    fn id(&self) -> &'static str {
        ID
    }

    fn init(&self, app: &mut App) {
        let now = gate::clock(app);
        nudge::note_use_day(&mut app.prefs, now);
        if gates_sign_in() {
            launch(app);
        }
    }

    fn cover(&self, app: &App) -> Option<Cover> {
        app.part::<Gate>()?.cover()
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Cover).then_some(())?;
        Some(page::page(app, app.part::<Gate>()?.view()))
    }

    // A restarted server sends no event this side hears.
    fn connected(&self, app: &mut App) {
        if app.part::<Gate>().is_some() {
            gate::load(app);
        }
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        if name == "account_changed" && app.part::<Gate>().is_some() {
            gate::load(app);
        }
    }

    fn focus(&self, focused: bool, app: &mut App, tx: &mut Tx) {
        if focused {
            let now = gate::clock(app);
            nudge::note_use_day(&mut app.prefs, now);
        }
        if app.part::<Gate>().is_some() {
            gate::focus(app, focused, tx);
        }
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        let gated = app.part::<Gate>().is_some();
        match action {
            Action::SignIn if gated => gate::ask(app, tx),
            Action::SignedOut if gated => gate::signed_out(app),
            Action::Uncovered if gated => gate::settle(app),
            Action::PrMerged => nudge::note_pr_merged(&mut app.prefs),
            _ => return false,
        }
        // Another part may want to know of the last too.
        *action != Action::Uncovered
    }
}
