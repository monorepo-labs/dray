//! What follows a task's merge: it is settled, and its worktree goes
//! (`mergeTask` and `askAboutWorktree(…, "merge")` in `App.tsx`).

use dray_core::store::SessionIndexItem;
use ui_machines::flags;
use ui_store::Flags;
use ui_store::worktree::Disposition;

use crate::{Action, App, error_text, json};

impl App {
    /// Settles a task whose pull request landed, `then` running once that is
    /// answered. Its tree goes without a word, unless unsaved work would go with
    /// it or nobody can say: then the reader is asked. Not for a task at a turn,
    /// which settling would stop. One whose machine is down is settled, and its
    /// tree deleted, once that machine is back.
    pub fn settle_merged(&mut self, task: &SessionIndexItem, then: impl FnOnce(&mut App) + 'static) {
        let id = task.session_id.clone();
        let treed = task.worktree_name.is_some() && !task.worktree_removed;
        let server = self.wire().server_of_session(&id);
        if self.machines.servers.shown_offline(&server) {
            let bot = flags::bot_server_of(&self.store.sessions, self.wire(), &id);
            flags::hold_settle(self, &server, &id, treed, bot, |_, reply| {
                if let Err(e) = reply {
                    log::error!("the held settle: {}", error_text(&e));
                }
            });
            return then(self);
        }
        let session = id.clone();
        self.chats_then(
            move |store, done| store.set_flags(&id, Flags::settled(true), done),
            move |app, settled, _| {
                then(app);
                if settled && treed {
                    tidy(app, session);
                }
            },
        );
    }
}

fn tidy(app: &mut App, session: String) {
    let args = json!({ "sessionId": session });
    app.call("worktree_disposition", args, move |app, reply, tx| {
        let tree = reply.ok().and_then(|r| serde_json::from_value::<Disposition>(r).ok());
        let tree = tree.unwrap_or(Disposition::UNCHECKED);
        let delete = Action::DeleteWorktree {
            session,
            ask: tree.exists && tree.holds_work(),
            quiet: false,
        };
        app.act(delete, tx);
    });
}
