//! The catch-all tab (`MorePanel.tsx`): what the reader checks rather than works in.

use rune::{El, ScrollSpec, col, el};
use ui_base::dray_core::store::SessionStatus;
use ui_base::{App, More, Place, kit};

use crate::{State, attachments};

/// One scroller, its sections at their own height, an empty one drawn as nothing.
pub fn body(app: &App, session: &str, state: &State) -> El {
    let live = app.store.status_of(session) == SessionStatus::InProgress;
    let todos = state.todos.as_ref().map(|todos| {
        let list = kit::todo_list(app.look(), todos, live);
        el().key("todos").w_full().padding(12.0).child(list)
    });
    let part = |more| app.draw(Place::More(more, session));
    let media = &state.attachments;
    let detail = part(More::Detail);
    let sections = col()
        .key("sections")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // Under a detail they hide rather than go, so Back finds a search as it was.
        .hidden(detail.is_some())
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .pb(app.nav.panel_foot)
                .children(todos)
                .children(part(More::Runs))
                .children(part(More::Library))
                .children(media.logs.is_some().then(|| attachments::section(app, media)))
                .children(part(More::Routines)),
        );
    col().w_full().grow(1.0).min_h(0.0).children(detail).child(sections)
}
