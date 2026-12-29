//! Which notice the composer wears: `App.tsx`'s `notice ?? pending`.

use ui_base::App;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::Agent;

use crate::away::{Reach, Server, Step};
use crate::{Notices, auth};

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    ServerOffline(Server),
    AgentMissing(Agent),
    /// With the turn that failed and where a login runs.
    LoginExpired {
        agent: Agent,
        turn: String,
        cwd: String,
    },
    CloudFailed(String),
    Placing(Step, Option<String>),
    /// A project with no base, by its `owner/repo`.
    CloudUnbuilt(String),
    Asleep(Server),
    AcpSignIn {
        agent: Agent,
        turn: Option<String>,
        /// What a press marks as handled: the machine and the agent.
        key: Option<String>,
    },
    /// The next message moves the task to another agent.
    Moving(Harness),
    AutoContinue {
        at: String,
        off: bool,
    },
}

impl Notice {
    /// The rest say what waits; a send may still go. One to a sandbox is held
    /// until its link is back.
    pub fn blocks(&self) -> bool {
        match self {
            Notice::ServerOffline(server) => !server.cloud,
            Notice::AgentMissing(_) | Notice::LoginExpired { .. } => true,
            _ => false,
        }
    }

    /// The React component that draws it.
    pub fn component(&self) -> &'static str {
        match self {
            Notice::ServerOffline(_) => "offline",
            Notice::AgentMissing(_) => "missing",
            Notice::LoginExpired { .. } => "login",
            Notice::CloudFailed(_) => "cloud-failed",
            Notice::Placing(..) => "placing",
            Notice::CloudUnbuilt(_) => "unbuilt",
            Notice::Asleep(_) => "asleep",
            Notice::AcpSignIn { .. } => "acp",
            Notice::Moving(_) => "moving",
            Notice::AutoContinue { .. } => "auto-continue",
        }
    }
}

struct Facts<'a> {
    /// `None` on the new-task page.
    session: Option<&'a SessionIndexItem>,
    harness: Harness,
    agents: &'a [Agent],
    auth_turn: Option<&'a str>,
    held: &'a Notices,
    reach: &'a Reach,
}

/// The notice over `session`'s composer now. `None` for a settled task, whose
/// composer is a bar with nothing to send from.
pub fn current(app: &App, session: Option<&str>) -> Option<Notice> {
    let item = match session {
        Some(id) => Some(app.store.session(id).filter(|i| !i.archived)?),
        None => None,
    };
    let chat = session.and_then(|id| app.store.chats.get(id));
    let fresh = Notices::default();
    let reach = Reach::of(app, session);
    choose(&Facts {
        session: item,
        harness: app.harness(session),
        agents: app.store.agents_on(&reach.active).unwrap_or_default(),
        auth_turn: chat.and_then(|c| auth::failed_turn(&c.events)),
        held: app.part::<Notices>().unwrap_or(&fresh),
        reach: &reach,
    })
}

fn choose(f: &Facts) -> Option<Notice> {
    let away = &f.held.away;
    let new_task = f.session.is_none();
    // A cloud machine is never asleep, as a send wakes it, and offline only
    // once its link is known to be lost.
    let server = f.reach.server.as_ref().filter(|s| !s.cloud || s.lost);
    let asleep = server.filter(|s| s.asleep());
    let agent = f.agents.iter().find(|a| a.harness == f.harness);
    let moving = f.session.is_some_and(|s| s.harness != f.harness);

    // The CLI ran well enough to say it is logged out, so it is no missing one.
    let turn = f.auth_turn.filter(|t| Some(*t) != f.held.login_handled.as_deref());
    let logged_out = agent.filter(|_| turn.is_some());
    // An added agent says so on its own, before any turn could fail.
    let signed_out = agent.filter(|a| a.acp.as_ref().is_some_and(|acp| acp.signed_out));
    let key = signed_out.map(|a| format!("{}:{}", f.reach.active, a.harness.wire_name()));
    let acp = logged_out
        .filter(|a| is_acp(a.harness))
        .or(signed_out.filter(|a| is_acp(a.harness) && key != f.held.acp_handled));

    if asleep.is_none() {
        if let Some(s) = server.filter(|s| !new_task && s.status != crate::away::Status::Connected) {
            return Some(Notice::ServerOffline(s.clone()));
        }
        // A session's own agent already ran, so only a picked one can be missing.
        let elsewhere = new_task && (away.cloud_task || away.provider.is_some());
        if let Some(a) = agent.filter(|a| !a.available && (new_task || moving) && !elsewhere) {
            return Some(Notice::AgentMissing(a.clone()));
        }
        if let (Some(a), Some(turn), Some(s), None) = (logged_out, turn, f.session, acp) {
            return Some(Notice::LoginExpired {
                agent: a.clone(),
                turn: turn.into(),
                cwd: s.cwd.clone(),
            });
        }
    }

    let id = f.session.map(|s| s.session_id.as_str());
    if let Some(failure) = away.failure.as_ref().filter(|x| x.session.as_deref() == id) {
        return Some(Notice::CloudFailed(failure.message.clone()));
    }
    if let Some(step) = away.placing.filter(|_| new_task) {
        return Some(Notice::Placing(step, away.provider.clone()));
    }
    let unbuilt = away.unbuilt.as_ref().filter(|_| new_task && away.cloud_task);
    if let Some(slug) = unbuilt.filter(|slug| f.held.bare_ok.as_ref() != Some(slug)) {
        return Some(Notice::CloudUnbuilt(slug.clone()));
    }
    if let Some(s) = asleep {
        return Some(Notice::Asleep(s.clone()));
    }
    if let Some(a) = acp {
        return Some(Notice::AcpSignIn {
            agent: a.clone(),
            turn: f.auth_turn.map(str::to_string),
            key,
        });
    }
    if moving {
        return Some(Notice::Moving(f.harness));
    }
    let s = f.session?;
    Some(Notice::AutoContinue {
        at: s.continue_at.clone()?,
        off: s.continue_off,
    })
}

pub fn is_acp(harness: Harness) -> bool {
    matches!(harness, Harness::Acp(_))
}

/// Which agent signs in from here: the bots' cloud machine has no terminal to
/// open, so its agents' own logins run there.
pub fn signs_in_here(server: Option<&Server>, harness: Harness) -> bool {
    server.is_some_and(|s| s.cloud_bot) && matches!(harness, Harness::ClaudeCode | Harness::Codex)
}

#[cfg(test)]
mod tests;
