//! Settling a task, and the worktree it leaves behind (`App.tsx`'s
//! `handleSetSessionFlags` and `askAboutWorktree`, `useSessions.ts`'s `removeWorktree`).

use rune::Tx;
use serde_json::json;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::worktree::{Disposition, worktree_notice};
use ui_base::store::{Flags, Origin, Store};
use ui_base::{Action, App, Notice, NoticeKind, Page, Sound};

use crate::{gate, push, sound};

/// Settles `session`. Nothing follows a write that did not happen.
pub fn settle(app: &mut App, session: String) {
    let was = app.store.session(&session).cloned();
    let of_a_bot = in_bot_tree(&app.store, &session);
    let was_open = app.on_screen() == Some(&session);
    let id = session.clone();
    let settle = move |store: &mut Store, then| store.set_flags(&id, Flags::settled(true), then);
    app.chats_then(settle, move |app, settled, tx| {
        if !settled {
            return;
        }
        sound::play(app, Sound::Celebration);
        if let Some(item) = &was {
            let path = item.project_path.clone();
            app.part_mut::<gate::Settled>().0.insert(session.clone(), path);
        }
        if let Some(item) = was.filter(|i| i.worktree_name.is_some()) {
            // A bot's tree is its own working copy, and never asked about.
            if of_a_bot {
                app.chats(|store| store.remove_worktree(&session, Origin::Asked));
            } else {
                offer(app, item);
            }
        }
        // Left open, it would show nothing but the bar that unsettles it.
        if was_open {
            app.act(Action::Go(Page::NewTask), tx);
        }
    });
}

/// Offers to delete the tree of a task just settled, naming what it would cost.
/// One whose state can't be read keeps its tree and says nothing.
fn offer(app: &mut App, item: SessionIndexItem) {
    let args = json!({ "sessionId": item.session_id });
    app.call("worktree_disposition", args, move |app, reply, tx| {
        let tree = reply.ok().and_then(|r| serde_json::from_value::<Disposition>(r).ok());
        let Some(tree) = tree else { return };
        let id = &item.session_id;
        if !tree.exists {
            // Gone by hand already, so there is nothing to ask. The reader
            // asked for nothing either, and hears nothing of a failure.
            let session = id.clone();
            let tidy = Action::DeleteWorktree {
                session,
                ask: false,
                quiet: true,
            };
            return app.act(tidy, tx);
        }
        // The reader may have moved to another space since.
        if !gate::can_announce(app, id, None) {
            return;
        }
        let card = Notice::new(id, NoticeKind::Worktree, "Delete worktree?")
            .subject(&item.title)
            .detail(worktree_notice(&tree));
        push(app, card, tx);
    });
}

/// A held settle's removal that was refused, once its machine came back.
pub fn failed(app: &mut App, session: String, title: String, why: String, tx: &mut Tx) {
    if !gate::can_announce(app, &session, None) {
        return;
    }
    let card = Notice::new(session, NoticeKind::WorktreeFailed, "Worktree cleanup failed")
        .subject(title)
        .detail(why);
    push(app, card, tx);
}

/// Whether `session` is a bot's chat or anything it started, at any depth.
/// Bounded, so an entry that is its own ancestor costs a wrong answer, not a hang.
fn in_bot_tree(store: &Store, session: &str) -> bool {
    let mut at = store.session(session);
    for _ in 0..8 {
        let Some(item) = at else { return false };
        if store.bot_at(&item.cwd).is_some() {
            return true;
        }
        // A settled or deleted parent may not be held: the adoption bridges it.
        let held = |id: &Option<String>| id.as_deref().and_then(|id| store.session(id));
        at = held(&item.parent_session_id).or_else(|| held(&item.adopted_by));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `bots.test.ts`'s `inBotTree`, on a bot whose folder is `/bots/b`.
    #[test]
    fn a_bots_tree_is_its_chat_and_everything_under_it() {
        use ui_base::store::fixture;
        let mut app = App::bare();
        app.store.land_bots(json!([{
            "id": "b", "name": "B", "path": "/bots/b", "created": "2025-12-01T09:00:00Z",
            "avatar": { "shape": "cloud", "hue": 250.0, "colour": "blue" },
        }]));
        let item = |id: &str, cwd: &str, parent: Option<&str>, adopted: Option<&str>| {
            let mut item = fixture::session(id, id, "2026-01-01T00:00:00Z");
            item.cwd = cwd.into();
            item.parent_session_id = parent.map(str::to_string);
            item.adopted_by = adopted.map(str::to_string);
            item
        };
        app.store.sessions = vec![
            item("chat", "/bots/b", None, None),
            item("child", "/repo/wt", Some("chat"), None),
            item("grand", "/repo/wt2", Some("child"), None),
            item("other", "/repo", None, None),
            item("sub", "/repo/wt3", Some("settled"), Some("chat")),
        ];
        let held = |id| in_bot_tree(&app.store, id);
        assert!(held("chat") && held("grand"));
        assert!(!held("other"));
        // Its parent is settled, so only the adoption leads back.
        assert!(held("sub"));
    }
}
