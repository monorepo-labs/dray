//! Signing an agent in on the machine, through `ui_signin`'s dialog.

use ui_base::App;
use ui_base::cloud::SignInAgent;
use ui_signin::dialog;

use crate::state;

const DIALOG: &str = "cloud-bots";

/// Opens `agent`'s sign-in on `server`.
pub fn open(app: &mut App, server: &str, agent: SignInAgent) {
    // Both crates have the enum, and one of them is to go (PARTS.md, `signin`).
    let agent = match agent.harness() {
        Some(harness) => ui_signin::SignInAgent::of(harness),
        None => Some(ui_signin::SignInAgent::Gh),
    };
    if let Some(agent) = agent {
        dialog::open(app, DIALOG, server, agent, |app, done, _, _| {
            state::signed_in(app, done)
        });
    }
}

/// Lets it go with what it was opened from, ending a login still waiting.
pub fn forget(app: &mut App) {
    dialog::forget(app, DIALOG);
}

pub fn draw(app: &App) {
    dialog::float(app, DIALOG);
}

#[cfg(test)]
pub fn is_open(app: &App) -> bool {
    dialog::is_open(app, DIALOG)
}
