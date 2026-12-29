//! Desktop banners (`lib/notify.ts`). Posting one is `desktop`'s.

use serde_json::json;
use ui_base::{App, NoticeKind, Sound};

/// The kind as `notify_session` reads it, which picks a Mac banner's sound.
const fn wire(kind: NoticeKind) -> &'static str {
    match kind {
        NoticeKind::Completed => "completed",
        NoticeKind::Asking => "asking",
        NoticeKind::Worktree => "worktree",
        NoticeKind::Pr => "pr",
        NoticeKind::WorktreeFailed => "worktree-failed",
        NoticeKind::IssueFailed => "issue-failed",
        NoticeKind::DraftSaved => "draft-saved",
    }
}

/// Posts a banner whose click brings the window forward on `session`. A failure
/// is silent: the sidebar's mark survives it either way.
pub fn post(app: &mut App, session: &str, kind: NoticeKind, title: &str, body: &str) {
    #[cfg(test)]
    app.part_mut::<crate::Said>()
        .0
        .push(format!("banner: {title} / {body}"));
    // A server's own sound there is whatever that desktop chose, often none.
    if cfg!(target_os = "linux") {
        crate::sound::play(app, Sound::Notification);
    }
    let args = json!({ "sessionId": session, "kind": wire(kind), "title": title, "body": body });
    app.call("notify_session", args, |_, _, _| {});
}
