//! Analytics and error reports.
//!
//! What the UI alone sees goes to the server, which reads the reader's opt-out
//! and cuts every report down again before anything leaves: features, onboarding
//! and the sign-in gate ([`report`]), a day of use, and calls that fail
//! ([`calls`]). What this process alone sees it sends itself, through the same
//! core and the same opt-out: its launch and its crashes ([`process`]).
//!
//! It draws nothing. Nothing here may fail loudly either: a feature must never
//! break because counting it did.

mod calls;
mod process;
mod report;

use std::collections::HashSet;

use rune::Tx;
use serde_json::{Value, json};
use ui_base::{Action, App, FailedCall, Part};

pub struct Telemetry;

/// What this run has reported and must not again.
#[derive(Default)]
struct Sent(HashSet<String>);

impl Sent {
    fn first(&mut self, what: String) -> bool {
        self.0.insert(what)
    }
}

impl Part for Telemetry {
    fn id(&self) -> &'static str {
        "telemetry"
    }

    fn init(&self, app: &mut App) {
        // A snapshot has no handle, and is nobody using the app.
        if app.handle().is_some() {
            process::watch_panics();
        }
    }

    fn opened(&self, _app: &mut App) {
        process::launched();
    }

    fn act(&self, action: &Action, app: &mut App, _tx: &mut Tx) -> bool {
        let Action::Report(what) = action else { return false };
        if let Some((cmd, args)) = report::frame(what, app.part_mut()) {
            tell(app, cmd, args);
        }
        true
    }

    /// Coming back to check on a session an agent is running sends no prompt,
    /// so no other count sees it. The server keeps this to one a day.
    fn focused(&self, focused: bool, app: &mut App, _tx: &mut Tx) {
        if focused {
            tell(app, "track_active_day", json!({}));
        }
    }

    fn call_failed(&self, call: &FailedCall, app: &mut App) {
        if let Some(args) = calls::report(call, app.part_mut()) {
            tell(app, "track_call_failed", args);
        }
    }

    fn quitting(&self, _app: &mut App) {
        process::quit();
    }
}

/// [`App::call`] for a report, whose failure is nobody's business.
fn tell(app: &mut App, cmd: &str, args: Value) {
    app.call(cmd, args, |_, _, _| {});
}
