//! Tells the reader when a pull request becomes ready to merge (`usePrReady.ts`).
//!
//! Raised wherever the reader is, which no other card is: nothing on screen
//! says it happened, so being on the pull request is not having noticed.

use std::collections::HashMap;

use rune::Tx;
use ui_base::{App, Notice, NoticeKind, Sound};
use ui_prs::{pr_for, ready_to_announce, ready_transitions, session_branch};

use crate::{gate, push, sound};

/// What each session's pull request last said.
#[derive(Default)]
struct WasReady(HashMap<String, bool>);

/// Takes one read of the marks, and raises a card for each that turned ready.
pub fn read(app: &mut App, tx: &mut Tx) {
    let was = std::mem::take(&mut app.part_mut::<WasReady>().0);
    // The sessions the sidebar lists, and those with a mark: no mark is also a
    // repo not read yet, and a no written there would announce its first reading.
    let listed = app.store.sessions.iter().filter(|i| gate::listed(app, &i.project_path));
    let observed = listed.filter_map(|i| {
        let branch = session_branch(i, None);
        let mark = pr_for(app, &i.project_path, branch.as_deref())?;
        Some((i.session_id.as_str(), ready_to_announce(mark)))
    });
    let (next, became) = ready_transitions(&was, observed);
    app.part_mut::<WasReady>().0 = next;
    for session in became {
        if !gate::can_announce(app, &session, Some(NoticeKind::Pr)) {
            continue;
        }
        sound::unless_viewed(app, &session, Sound::Notification);
        push(app, Notice::new(session, NoticeKind::Pr, "Ready to merge"), tx);
    }
}
