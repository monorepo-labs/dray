//! Whether a session may be announced, and who else is already showing it.
//!
//! The space rules are `lib/space.ts`'s and `left_to_parent` is `lib/crew.ts`'s,
//! here until the store has them.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rune::Tx;
use serde_json::{Value, json};
use ui_base::dray_core::projects::Project;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::{App, NoticeKind};

/// The space in force. A stored name nobody has any more reads as none.
pub fn active_space(app: &App) -> Option<&str> {
    let stored = app.prefs.str("ade.space")?;
    let declared = app.prefs.get("ade.spaces").and_then(Value::as_array);
    let known = declared.is_some_and(|d| d.iter().any(|s| s == stored))
        || app.store.projects.iter().any(|p| p.space.as_deref() == Some(stored));
    known.then_some(stored)
}

/// A path nobody knows is refused while a space is up: a notice names the
/// session out loud, which is what choosing a space asks not to see.
pub fn allowed_in_space(projects: &[Project], space: Option<&str>, path: Option<&str>) -> bool {
    let Some(space) = space else { return true };
    path.is_some_and(|path| {
        dray_proto::is_scratch_path(path)
            || projects
                .iter()
                .any(|p| p.path == path && p.space.as_deref() == Some(space))
    })
}

/// A hidden session's done and ready-to-merge are its parent's to report.
pub fn left_to_parent(item: Option<&SessionIndexItem>, kind: Option<NoticeKind>) -> bool {
    item.is_some_and(|i| i.hidden) && matches!(kind, Some(NoticeKind::Completed | NoticeKind::Pr))
}

/// Whether a session may say anything at all right now.
pub fn can_announce(app: &App, session: &str, kind: Option<NoticeKind>) -> bool {
    let item = app.store.session(session);
    !left_to_parent(item, kind)
        && allowed_in_space(
            &app.store.projects,
            active_space(app),
            item.map(|i| i.project_path.as_str()),
        )
}

/// An answer slower than this is no answer: an alert lost to a slow link is
/// worse than one the phone also shows.
const ASK: Duration = Duration::from_millis(1_500);

/// Runs `then` unless another client, the reader's phone say, has this chat on
/// screen. Anything but a quick yes is no, an older server's refusal included.
pub fn unless_viewed(app: &mut App, session: &str, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let once = Arc::new(Mutex::new(Some(then)));
    let take = |once: &Mutex<Option<_>>| once.lock().unwrap_or_else(PoisonError::into_inner).take();
    let late = once.clone();
    app.call(
        "viewed_elsewhere",
        json!({ "sessionId": session }),
        move |app, reply, tx| {
            if let Some(then) = take(&once)
                && reply != Ok(Value::Bool(true))
            {
                then(app, tx);
            }
        },
    );
    if let Some(handle) = app.handle() {
        std::thread::spawn(move || {
            std::thread::sleep(ASK);
            handle.update_if(move |app, tx| take(&late).map(|then| then(app, tx)).is_some());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::store::fixture;

    fn project(path: &str, space: Option<&str>) -> Project {
        Project {
            space: space.map(str::to_string),
            ..fixture::project(path)
        }
    }

    fn projects() -> Vec<Project> {
        vec![
            project("/work/api", Some("Work")),
            project("/work/web", Some("Work")),
            project("/me/blog", Some("Personal")),
            project("/me/scratch", None),
        ]
    }

    #[test]
    fn a_stored_space_that_is_gone_falls_back_to_every_project() {
        let mut app = App::bare();
        app.store.projects = projects();
        app.prefs.set("ade.space", "Work");
        assert_eq!(active_space(&app), Some("Work"));
        app.prefs.set("ade.space", "Gone");
        assert_eq!(active_space(&app), None);
        // An empty space is still a space.
        app.prefs.set("ade.space", "Side");
        app.prefs.set("ade.spaces", json!(["Side"]));
        assert_eq!(active_space(&app), Some("Side"));
    }

    #[test]
    fn a_session_nobody_can_place_is_refused_while_a_space_is_up() {
        let projects = projects();
        assert!(!allowed_in_space(&projects, Some("Work"), None));
        assert!(!allowed_in_space(&projects, Some("Work"), Some("/me/blog")));
        assert!(!allowed_in_space(&projects, Some("Work"), Some("/me/scratch")));
        assert!(allowed_in_space(&projects, Some("Work"), Some("/work/api")));
        assert!(allowed_in_space(&projects, None, None));
        let no_project = "/h/.dray/scratch/2026-12-07-notes-a1b2c3";
        assert!(allowed_in_space(&projects, Some("Work"), Some(no_project)));
    }

    #[test]
    fn quiets_a_hidden_sessions_done_and_ready_never_its_cards() {
        let mut hidden = fixture::session("h", "H", "2026-01-01T00:00:00Z");
        hidden.hidden = true;
        assert!(left_to_parent(Some(&hidden), Some(NoticeKind::Completed)));
        assert!(left_to_parent(Some(&hidden), Some(NoticeKind::Pr)));
        assert!(!left_to_parent(Some(&hidden), Some(NoticeKind::Asking)));
        assert!(!left_to_parent(Some(&hidden), None));
        let shown = fixture::session("v", "V", "2026-01-01T00:00:00Z");
        assert!(!left_to_parent(Some(&shown), Some(NoticeKind::Completed)));
        assert!(!left_to_parent(None, Some(NoticeKind::Completed)));
    }
}
