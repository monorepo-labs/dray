//! Analytics and error reports.
//!
//! What the UI alone sees goes to the server, which reads the reader's opt-out
//! and cuts every report down again before anything leaves: features, onboarding
//! and the sign-in gate ([`report`]), a day of use, and calls that fail
//! ([`calls`]). What this process alone sees it sends itself, through the same
//! core and the same opt-out: its launch, its crashes and the Feed ([`process`]).
//!
//! It draws nothing. Nothing here may fail loudly either: a feature must never
//! break because counting it did.

mod calls;
mod process;
mod report;

use std::collections::HashSet;

use rune::Tx;
use serde_json::{Value, json};
use ui_base::{Action, App, FailedCall, Part, Report};

pub struct Telemetry;

/// What this run has reported and must not again.
#[derive(Default)]
struct Sent(HashSet<String>);

/// `DRAY_NO_ANALYTICS`, which the server cannot see: it may be one the app only
/// attached to, or a machine of somebody else's.
#[derive(Default)]
struct Silent(bool);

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
        app.part_mut::<Silent>().0 = std::env::var_os("DRAY_NO_ANALYTICS").is_some();
        // A snapshot has no handle, and is nobody using the app.
        if app.handle().is_some() {
            process::watch_panics();
        }
    }

    fn opened(&self, app: &mut App) {
        process::launched(app.feed_on());
    }

    fn act(&self, action: &Action, app: &mut App, _tx: &mut Tx) -> bool {
        // A send is a day of use too, for a window left open and in front overnight.
        if matches!(action, Action::Sent { .. }) && app.feed_on() {
            process::feed_day();
        }
        let Action::Report(what) = action else { return false };
        match what {
            Report::FeedTurned(off) => process::feed_turned(*off),
            Report::Feed(what) => process::feed_count(*what),
            _ => {}
        }
        if let Some((cmd, args)) = report::frame(what, app.part_mut()) {
            tell(app, cmd, args);
        }
        true
    }

    /// Coming back to check on a session an agent is running sends no prompt,
    /// so no other count sees it. The server keeps this to one a day.
    fn focus(&self, focused: bool, app: &mut App, _tx: &mut Tx) {
        if focused {
            tell(app, "track_active_day", json!({}));
            if app.feed_on() {
                process::feed_day();
            }
        }
    }

    fn call_failed(&self, call: &FailedCall, app: &mut App) {
        if let Some(args) = calls::report(call, app.part_mut()) {
            tell(app, "track_call_failed", args);
        }
    }

    fn quit(&self, _app: &mut App) {
        process::quit();
    }
}

/// [`App::call`] for a report, whose failure is nobody's business.
fn tell(app: &mut App, cmd: &str, args: Value) {
    if !app.part_mut::<Silent>().0 {
        app.call(cmd, args, |_, _, _| {});
    }
}

#[cfg(test)]
mod tests {
    use rune::Tx;
    use ui_base::Work;

    use super::*;

    /// Hears what is sent by refusing it.
    struct Ear;

    #[derive(Default)]
    struct Tried(Vec<String>);

    impl Part for Ear {
        fn id(&self) -> &'static str {
            "ear"
        }

        fn answer(&self, _: &str, _: &Value, _: &mut App) -> Option<Work> {
            Some(Box::new(|| Err("heard".into())))
        }

        fn call_failed(&self, call: &FailedCall, app: &mut App) {
            app.part_mut::<Tried>().0.push(call.cmd.into());
        }
    }

    fn tried(silent: bool) -> Vec<String> {
        let mut app = App::with_parts(&[&Telemetry, &Ear]);
        app.part_mut::<Silent>().0 = silent;
        app.act(Action::Report(Report::Feature("space_created")), &mut Tx::default());
        Telemetry.focus(true, &mut app, &mut Tx::default());
        app.part::<Tried>().map(|t| t.0.clone()).unwrap_or_default()
    }

    #[test]
    fn nothing_is_told_where_the_environment_says_no() {
        assert_eq!(tried(false), ["track_feature", "track_active_day"]);
        assert!(tried(true).is_empty());
    }
}
