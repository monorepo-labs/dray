//! What sits above the composer when it can't send, or when something waits:
//! offline, logged out, agent missing, sandbox asleep, usage limit reached.
//!
//! One line at a time. [`choose`] decides which, [`view`] draws it.

mod auth;
mod away;
mod choose;
mod handlers;
mod view;

use rune::{El, Tx};
use ui_base::{Action, App, Part, Place};

pub use away::{Away, Boat, Failure, Phase, Server, Status, Step};

pub struct ComposerNotices;

/// What the reader has already acted on, and what a press is waiting for.
#[derive(Default)]
pub struct Notices {
    pub away: Away,
    /// The failed turn whose cure the reader has taken. By event id, so the
    /// next failure brings the notice back with nothing to reset.
    login_handled: Option<String>,
    pub login_error: Option<String>,
    /// The server and agent whose sign-in the reader has taken.
    acp_handled: Option<String>,
    pub acp_error: Option<String>,
    acp_busy: bool,
    /// The project started on Cloud without a base.
    bare_ok: Option<String>,
    copied: bool,
    /// Counts what `copied` and `login_error` were set by, so an old timer
    /// can't clear a newer one.
    copies: u64,
    failures: u64,
    /// The agent signing in from here rather than a terminal.
    signing_in: bool,
}

impl Part for ComposerNotices {
    fn id(&self) -> &'static str {
        "composer-notices"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::AboveComposer(session) = place else {
            return None;
        };
        Some(view::draw(app, session, choose::current(app, session)?))
    }

    fn blocks_send(&self, session: Option<&str>, app: &App) -> bool {
        choose::current(app, session).is_some_and(|n| n.blocks())
    }

    /// React's notice forgets a failure as it leaves the screen.
    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        if matches!(action, Action::Open(_) | Action::Go(_)) {
            let held = app.part_mut::<Notices>();
            held.login_error = None;
            held.acp_error = None;
            held.copied = false;
        }
        false
    }
}
