//! Attaching or cloning a project, switching branch over uncommitted files,
//! deleting a task's worktree.
//!
//! Three dialogs other parts open by [`Action`]: the new task's pickers, the
//! issues page, the settled task's own bar.

pub mod attach;
mod attach_view;
mod branch;
pub mod gh;
pub mod servers;
#[cfg(test)]
mod testing;
pub mod worktree;

use rune::{El, KeyEvent, Tx};
use serde_json::Value;
use ui_base::store::Origin;
use ui_base::{Action, App, Part, Place};

pub struct AttachProject;

impl Part for AttachProject {
    fn id(&self) -> &'static str {
        "attach-project"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        if matches!(place, Place::Overlay) {
            attach_view::float(app);
            branch::float(app);
            worktree::float(app);
        }
        None
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        if name == "clone_progress" {
            attach::progress(app, payload);
        }
    }

    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        branch::tab_in(app, key, tx)
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match action {
            Action::AttachProject(server) => attach::open(app, server.clone()),
            Action::AskSwitch { branch, dirty, over } => branch::ask(app, branch, *dirty, over),
            Action::DeleteWorktree { session, ask: true, .. } => worktree::ask(app, session),
            // Started and not waited for: git can be slow over a large tree. A
            // refusal comes back as a card, unsaid where `quiet`.
            Action::DeleteWorktree { session, quiet, .. } => {
                let origin = if *quiet { Origin::Tidy } else { Origin::Asked };
                app.chats(|store| store.remove_worktree(session, origin));
            }
            _ => return false,
        }
        true
    }
}
