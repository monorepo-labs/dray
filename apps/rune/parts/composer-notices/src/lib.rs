//! What sits above the composer when it can't send, or when something waits:
//! offline, logged out, agent missing, sandbox asleep, usage limit reached.
//!
//! One line at a time. [`choose`] decides which, [`view`] draws it.

mod auth;
mod away;
mod choose;
mod handlers;
mod view;

use rune::El;
use ui_base::{App, Part, Place};

pub use away::{Away, Boat, Failure, Phase, Server, Status, Step};

pub struct ComposerNotices;

/// What the reader has already acted on, and what a press is waiting for.
#[derive(Default)]
pub struct Notices {
    pub away: Away,
    /// The failed turn whose cure the reader has taken. By event id, so the
    /// next failure brings the notice back with nothing to reset.
    login_handled: Option<String>,
    /// The server and agent whose sign-in the reader has taken.
    acp_handled: Option<String>,
    /// The project started on Cloud without a base.
    bare_ok: Option<String>,
    /// The agent signing in from here rather than a terminal.
    signing_in: bool,
    pub shown: Shown,
    /// Counts the notices gone, the copies and the failures, so what comes
    /// late can't touch what replaced it.
    gone: u64,
    copies: u64,
    failures: u64,
}

/// What a notice knows only while it is on screen, as React's own state does.
#[derive(Default)]
pub struct Shown {
    pub login_error: Option<String>,
    pub acp_error: Option<String>,
    acp_busy: bool,
    copied: bool,
}

impl Part for ComposerNotices {
    fn id(&self) -> &'static str {
        "composer-notices"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::AboveComposer(session) = place else {
            return None;
        };
        let notice = choose::current(app, session)?;
        // One key per component, so a change of component is a new notice and a
        // change of session is not. Unkeyed, the composer below would lose its
        // place as a notice comes and goes.
        let key = format!("composer-notice/{}", notice.component());
        Some(view::draw(app, session, notice).key(key).on_unmount(handlers::gone))
    }

    fn blocks_send(&self, session: Option<&str>, app: &App) -> bool {
        choose::current(app, session).is_some_and(|n| n.blocks())
    }
}
