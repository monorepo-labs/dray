//! When git is asked again: on arriving at a session, as its turn ends, and
//! when Claude Code says mid-turn that the repo moved. Nothing else inside the
//! app moves a checkout, and polling for an editor would spawn git all day.

use dray_proto::is_scratch_path;
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::store::Load;
use ui_base::{App, Page};
use ui_prs::{PrMarkState, arrive_at_work, pr_for, read_work, session_branch, work_status};

use crate::actions::{self, Offer};

/// The session last looked at.
#[derive(Default)]
struct Followed(Option<Seen>);

#[derive(Clone, PartialEq)]
struct Seen {
    session: String,
    /// `None` where it works in no repo, and until its chat is read: the server
    /// that would answer may not be there yet.
    cwd: Option<String>,
    busy: bool,
}

/// Whether a session has no repo of its own to commit in: a bot's folder is one
/// for its own history alone, and a scratch folder is none at all.
fn no_repo(app: &App, item: &SessionIndexItem) -> bool {
    app.store.bot_at(&item.cwd).is_some() || is_scratch_path(&item.cwd)
}

fn seen(app: &App) -> Option<Seen> {
    let on_one = !matches!(app.nav.page, Page::NewTask | Page::NewBot);
    let id = app.nav.session.as_deref().filter(|_| on_one)?;
    let item = app.store.session(id)?;
    let read = app.store.chats.get(id).is_some_and(|c| c.load == Load::Ready);
    Some(Seen {
        session: id.into(),
        cwd: (read && !no_repo(app, item)).then(|| item.cwd.clone()),
        busy: app.store.status_of(id) == SessionStatus::InProgress,
    })
}

/// Reads git where the reader has arrived at a session, or its turn has ended.
pub fn follow(app: &mut App) {
    let now = seen(app);
    let last = app.part::<Followed>().and_then(|f| f.0.as_ref());
    if last == now.as_ref() {
        return;
    }
    let arrived = now
        .as_ref()
        .is_some_and(|now| last.is_none_or(|was| was.session != now.session || was.cwd != now.cwd));
    let ended = last.is_some_and(|was| was.busy) && now.as_ref().is_some_and(|now| !now.busy);
    let cwd = now.as_ref().and_then(|n| n.cwd.clone());
    app.part_mut::<Followed>().0 = now;
    match cwd {
        Some(cwd) if arrived => arrive_at_work(app, &cwd),
        Some(cwd) if ended => read_work(app, &cwd),
        _ => {}
    }
}

/// The agent in `session` committed or pushed.
pub fn repo_changed(app: &mut App, session: &str) {
    let cwd = seen(app).filter(|s| s.session == session).and_then(|s| s.cwd);
    if let Some(cwd) = cwd {
        read_work(app, &cwd);
    }
}

/// The buttons over `session`'s composer. None in a bot's chat, whose folder
/// holds notes and not work to hand off.
pub fn offers(app: &App, session: &str) -> Vec<Offer> {
    let config = actions::config(app);
    let Some(item) = app.store.session(session) else {
        return actions::offers(None, false, true, &config);
    };
    if no_repo(app, item) {
        return Vec::new();
    }
    let status = work_status(app, &item.cwd);
    let branch = session_branch(item, status.and_then(|s| s.branch.as_deref()));
    // An open one: a branch whose pull request landed, worked on again, wants another.
    let mark = pr_for(app, &item.project_path, branch.as_deref());
    let has_pr = mark.is_some_and(|pr| pr.state == PrMarkState::Open);
    actions::offers(status, has_pr, true, &config)
}
