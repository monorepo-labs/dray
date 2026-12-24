//! Each server's "Waiting on you" cards, as it judged them
//! (`lib/serverStalls.ts`).

use std::collections::{HashMap, HashSet};

use ui_base::dray_core::stalls::{BotStalls, StallKind, StallRow};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::crew::CrewRow;
use ui_base::store::place::qualify;
use ui_base::{App, Reply, Value, error_text, json};
use ui_prs::pr_repo_slug;

use crate::stalled::{Judged, Kind, Stall, Task, Via};
use crate::watch;

/// A server that judges its bots' stalls has a list here, one too old to has
/// `None`, and the app judges those itself. Absent until asked.
#[derive(Default)]
pub struct Cards {
    held: HashMap<String, Option<Vec<BotStalls>>>,
    /// Being asked, with what was heard of each meanwhile: the server's writer
    /// lets events pass a reply, so that reply may be the older of the two.
    asking: HashMap<String, Meanwhile>,
    /// Moves with every card.
    pub version: u64,
}

#[derive(Default)]
struct Meanwhile {
    /// A whole snapshot landed, which voids the reply.
    voided: bool,
    /// Bots whose own card did, which outranks that bot's part of it.
    moved: HashSet<String>,
}

impl Cards {
    /// What `server` last said: `None` before it has, `Some(None)` from one too
    /// old to judge.
    pub fn of(&self, server: &str) -> Option<Option<&[BotStalls]>> {
        self.held.get(server).map(Option::as_deref)
    }

    fn set(&mut self, server: &str, cards: Option<Vec<BotStalls>>) {
        self.held.insert(server.into(), cards);
        self.version += 1;
    }

    /// A connect's `live_state`, which carries every card, or by their absence
    /// says the server judges none.
    pub fn connected(&mut self, server: &str, live: &Value) {
        if let Some(asking) = self.asking.get_mut(server) {
            asking.voided = true;
        }
        let cards = live.get("stalls").filter(|s| !s.is_null()).map(read);
        self.set(server, cards);
    }

    /// `bot_stalls_changed`: one bot's card, over what was held for it.
    pub fn changed(&mut self, server: &str, card: BotStalls) {
        if let Some(asking) = self.asking.get_mut(server) {
            asking.moved.insert(card.bot_id.clone());
        }
        let mut cards = self.held.remove(server).flatten().unwrap_or_default();
        cards.retain(|c| c.bot_id != card.bot_id);
        cards.push(card);
        self.set(server, Some(cards));
    }

    /// Whether `server` has yet to say and nobody is asking it, which this then does.
    fn asks(&mut self, server: &str) -> bool {
        let asks = !self.held.contains_key(server) && !self.asking.contains_key(server);
        if asks {
            self.asking.insert(server.into(), Meanwhile::default());
        }
        asks
    }

    fn land(&mut self, server: &str, reply: Reply) {
        let heard = self.asking.remove(server).unwrap_or_default();
        if heard.voided {
            return;
        }
        match reply {
            Ok(answer) => {
                let held = self.held.remove(server).flatten().unwrap_or_default();
                let newer = held.into_iter().filter(|c| heard.moved.contains(&c.bot_id));
                let mut cards = read(&answer);
                cards.retain(|c| !heard.moved.contains(&c.bot_id));
                cards.extend(newer);
                self.set(server, Some(cards));
            }
            Err(e) if error_text(&e).contains("unknown command") => self.set(server, None),
            // Asked again on its next connect, whose `live_state` says anyway.
            Err(_) => {}
        }
    }
}

/// One card this build cannot read costs that bot's alone.
fn read(cards: &Value) -> Vec<BotStalls> {
    cards.as_array().into_iter().flatten().filter_map(card).collect()
}

pub fn card(value: &Value) -> Option<BotStalls> {
    serde_json::from_value(value.clone())
        .inspect_err(|e| log::warn!("skipped a bot's stalls: {e}"))
        .ok()
}

/// Asks `server` for its cards where it has not said yet.
pub fn ask(app: &mut App, server: &str) {
    if !watch::state_mut(app).cards.asks(server) {
        return;
    }
    let of = server.to_string();
    app.call_to(Some(server), "bot_stalls", json!({}), move |app, reply, tx| {
        watch::state_mut(app).cards.land(&of, reply);
        watch::look(app, tx);
    });
}

/// A task this device set aside or settled while its machine was down.
#[derive(Clone, Debug)]
pub struct HeldFlag {
    pub session: String,
    pub aside: bool,
    pub archived: bool,
}

/// A server's card as the rows the card draws. A task this app holds is drawn
/// from its own row; one it has moved since the server judged it is left out,
/// since the server is a pass behind and a row clears the moment its task
/// moves. One on a machine this app has no connection to is drawn from what the
/// bot's server said, with nothing to open. One set aside or settled here while
/// its machine is down (`flags`) is left out, and so is one its own row says is
/// set aside, which a server reads a poll late.
pub fn server_card(card: Option<&BotStalls>, rows: &[CrewRow], server: &str, flags: &[HeldFlag]) -> Vec<Stall> {
    let Some(card) = card else { return Vec::new() };
    let held: HashMap<&str, &CrewRow> = rows.iter().map(|r| (r.item.session_id.as_str(), r)).collect();
    let away = |id: &str| flags.iter().any(|f| f.session == id && (f.aside || f.archived));
    // A subtask waits on its task, never on the reader: what a server from
    // before that rule still sends of one is left out.
    let judged = card.judged.iter().map(String::as_str);
    let drawn = card.rows.iter().map(|r| r.item.session_id.as_str());
    let tasks: HashSet<&str> = held.keys().copied().chain(judged).chain(drawn).collect();
    let shown = |r: &&StallRow| {
        let sub = r.item.parent_session_id.as_deref().is_some_and(|p| tasks.contains(p));
        let moved = held
            .get(r.item.session_id.as_str())
            .is_some_and(|own| own.item.modified != r.item.modified || own.item.aside || own.busy || own.asking);
        !away(&r.item.session_id) && !sub && !moved
    };
    let stall = |r: &StallRow| {
        let own = held.get(r.item.session_id.as_str());
        let machine = r.machine.as_deref().unwrap_or("Its machine");
        let offline = match r.offline {
            true => format!("{machine} is offline"),
            false => format!("{machine} is not connected here"),
        };
        let repo = r
            .repo
            .clone()
            .or_else(|| pr_repo_slug(&r.pr.as_ref()?.url))
            .filter(|_| own.is_none());
        Stall {
            task: own.map_or_else(|| Task::far(far_item(r, server)), |own| Task::of(own)),
            pr: r.pr.clone(),
            kind: match r.kind {
                StallKind::Ready => Kind::Ready,
                StallKind::Waiting => Kind::Waiting,
            },
            problem: None,
            checking: r.checking,
            since: r.since,
            key: r.key.clone(),
            judged: Some(Judged { need: r.need.clone() }),
            offline: own.is_none().then_some(offline),
            via: repo.map(|repo| Via {
                server: server.into(),
                repo,
            }),
        }
    };
    card.rows.iter().filter(shown).map(stall).collect()
}

/// A task this app does not hold, its paths on a server id no list names, so it
/// reads as offline wherever a path's server is asked about. For drawing only:
/// its merge goes by [`Stall::via`], never by this id.
fn far_item(r: &StallRow, server: &str) -> SessionIndexItem {
    let machine = r.machine.as_ref().map(|m| format!("machine:{m}"));
    let at = machine.as_deref().unwrap_or(server);
    let mut item = r.item.clone();
    item.cwd = qualify(&item.cwd, at);
    item.project_path = qualify(&item.project_path, at);
    item
}

#[cfg(test)]
#[path = "server_stalls_tests.rs"]
mod tests;
