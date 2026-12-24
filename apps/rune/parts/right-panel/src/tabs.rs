//! Which tabs a session's panel has, and which it shows.

use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::{Load, time};
use ui_base::turns::listed_runs;
use ui_base::{App, More, PanelTab, Place};

use crate::State;

/// The bot whose folder the session runs in, by id.
pub fn bot<'a>(app: &'a App, session: &str) -> Option<&'a str> {
    let item = app.store.session(session)?;
    app.store.bot_at(&item.cwd).map(|b| b.id.as_str())
}

/// The tabs, in the order they stand. `More` is last always: a catch-all has no
/// business ahead of a tab that names what is in it.
pub fn tabs(app: &App, state: &State, session: &str) -> Vec<PanelTab> {
    use PanelTab::*;
    let has = |tab| app.panel_tab(tab, session).is_some();
    let issues = || app.store.session(session).is_some_and(|i| !i.issues.is_empty());
    let mut tabs = match bot(app, session) {
        Some(_) => vec![Tasks],
        None if has(Pull) => vec![Pull, Changes],
        None => vec![Changes],
    };
    tabs.extend(has(Docs).then_some(Docs));
    tabs.extend((issues() || has(Issue)).then_some(Issue));
    tabs.extend(state.plans.contains_key(session).then_some(Plan));
    tabs.extend(has_more(app, state, session).then_some(More));
    tabs
}

fn has_more(app: &App, state: &State, session: &str) -> bool {
    // A bot's runs live in its Tasks tab instead.
    let runs = || {
        bot(app, session).is_none()
            && (app.store.tasks.get(session).is_some_and(|t| !t.is_empty())
                || app
                    .transcript(session)
                    .is_some_and(|t| !listed_runs(t.runs(), None).is_empty()))
    };
    let held = state.reads.as_ref().is_some_and(|r| r.session == session);
    (held && (state.todos.is_some() || state.attachments.logs.is_some()))
        || runs()
        || app.panel_tab(PanelTab::More, session).is_some()
        || app.draw(Place::More(More::Detail, session)).is_some()
}

/// The reader's pick while it is still drawn, else where the panel opens on its
/// own: an open pull request over the last turn's changes.
pub fn active(app: &App, state: &State, session: &str, tabs: &[PanelTab]) -> PanelTab {
    let pick = state.picks.get(row(app, session)).filter(|t| tabs.contains(t));
    if let Some(pick) = pick {
        return *pick;
    }
    let pull = || app.panel_tab(PanelTab::Pull, session).is_some_and(|f| f.leads);
    match tabs.first() {
        Some(PanelTab::Tasks) => PanelTab::Tasks,
        Some(PanelTab::Pull) if pull() => PanelTab::Pull,
        _ => PanelTab::Changes,
    }
}

/// Whose panel this is: a bot's chat and the tasks open in its row share one.
pub fn row<'a>(app: &'a App, session: &'a str) -> &'a str {
    app.nav
        .row
        .as_deref()
        .filter(|_| app.nav.session.as_deref() == Some(session))
        .unwrap_or(session)
}

/// Whose open flag it answers to: a split group is one arrangement.
pub fn open_key(app: &App, session: &str) -> String {
    match &app.nav.group {
        Some(group) if app.nav.session.as_deref() == Some(session) => format!("group:{group}"),
        _ => row(app, session).into(),
    }
}

/// The sessions whose pictures one chat holds, newest first: an agent switch
/// splits a bot's into several. It stops at the first not read yet.
pub fn logs(app: &App, session: &str) -> Vec<String> {
    let mut logs = vec![session.to_string()];
    let Some(bot) = bot(app, session) else { return logs };
    let of_bot = |i: &&SessionIndexItem| {
        !i.archived && i.routine_run.is_none() && app.store.bot_at(&i.cwd).is_some_and(|b| b.id == bot)
    };
    let mut chat: Vec<_> = app.store.sessions.iter().filter(of_bot).collect();
    chat.sort_by_key(|i| time::millis(&i.created));
    let at = chat.iter().position(|i| i.session_id == session).unwrap_or(chat.len());
    let ready = |i: &&&SessionIndexItem| {
        app.store
            .chats
            .get(&i.session_id)
            .is_some_and(|c| c.load == Load::Ready)
    };
    logs.extend(chat[..at].iter().rev().take_while(ready).map(|i| i.session_id.clone()));
    logs
}
