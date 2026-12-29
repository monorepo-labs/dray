//! Folding one server event in.

use std::collections::HashMap;

use dray_core::events::{AgentEvent, AgentEventPayload as P, BlockType, DeltaEvent};
use dray_core::harness::Harness;
use dray_core::session::QueuedMessage;
use dray_core::store::{SessionIndexItem, SessionStatus};
use serde_json::{Value, json};

use crate::load::parse;
use crate::servers::LOCAL;
use crate::{Read, Store, Title, read, read_ref, request_of, time};

impl Store {
    /// Folds in one event from this machine's server.
    pub fn event(&mut self, name: &str, payload: &Value) {
        self.event_from(LOCAL, name, payload);
    }

    /// Folds in one event from `server`, its paths spelled as [`crate::servers`] says.
    pub fn event_from(&mut self, server: &str, name: &str, payload: &Value) {
        // Not on the stream itself, which says nothing of either and never stops.
        if name == "agent_event" {
            return self.fold(server, name, payload);
        }
        let id = payload["sessionId"].as_str().unwrap_or_default();
        let was = self.preview_key(id);
        self.fold(server, name, payload);
        let now = self.preview_key(id);
        if now.is_some() && now != was {
            self.read_from(server, Read::Previews);
        }
    }

    fn fold(&mut self, server: &str, name: &str, payload: &Value) {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        let item = |what| read::<SessionIndexItem>(what, payload.clone());
        match name {
            "agent_event" => {
                if let Some(event) = read_ref("an event", payload) {
                    self.agent_event(event);
                }
            }
            "live_state" => self.live_state(server, payload),
            "session_status" => {
                let Some(status) = read("a status", payload["status"].clone()) else {
                    return;
                };
                self.status_said(id, status, payload["modified"].as_str());
                self.keep_cloud_chats();
            }
            "session_title" => {
                let title = payload["title"].as_str().unwrap_or_default().to_string();
                self.titled(id, title, payload["titleLocked"] == true);
            }
            "session_created" => {
                if let Some(item) = item("a new session") {
                    self.place(item);
                }
            }
            "session_changed" => {
                if let Some(item) = item("a session") {
                    // Only the read mark's own move: a turn's status comes from
                    // `session_status`, which would announce this one.
                    let mark = [SessionStatus::Idle, SessionStatus::Completed];
                    let (id, status) = (item.session_id.clone(), item.status);
                    let now = self.status_of(&id);
                    // One that says the same leaves no word of its own, or it
                    // would stand over the next row's.
                    let moves = now != status && mark.contains(&now) && mark.contains(&status);
                    self.apply(item);
                    if moves {
                        self.set_status(&id, status);
                        self.unread_working.remove(&id);
                    }
                }
            }
            // A flag held for its server landed: the row, and no news of its read mark.
            "session_landed" => {
                if let Some(item) = item("a session") {
                    self.place(item);
                }
            }
            "session_model_changed" => {
                if let Some(item) = item("a session's model") {
                    self.follow_model(&item);
                }
            }
            "bot_permission_changed" => {
                if let Some(item) = item("a bot's stance") {
                    self.follow_permission(&item);
                }
            }
            "session_deleted" => self.forget(id),
            "queue_changed" => {
                self.servers.note(id, server);
                self.queue_changed(id, queue_of(payload));
            }
            "questions_changed" => {
                self.questions.changed(id, &payload["questions"], &payload["inView"]);
                self.list_version += 1;
            }
            "session_serving" => {
                match read::<Vec<u16>>("a session's ports", payload["ports"].clone()) {
                    Some(ports) if !ports.is_empty() => drop(self.serving.insert(id.into(), ports)),
                    _ => drop(self.serving.remove(id)),
                }
                self.list_version += 1;
            }
            "issues_changed" => self.issues_changed(id, payload["issues"].clone()),
            "models_changed" => self.load_models(),
            "network_changed" if server == LOCAL => self.set_offline(payload == true),
            "projects_changed" => self.land_projects_of(server, payload.clone()),
            "acp_agents_changed" => self.read_from(server, Read::Agents),
            "bots_changed" | "account_changed" => self.read_from(server, Read::Bots),
            _ => {}
        }
    }

    fn agent_event(&mut self, event: AgentEvent) {
        let id = event.session_id.clone();
        if self.deleted.contains(&id) {
            return;
        }
        let model = match &event.payload {
            P::RepoChanged { .. } => return,
            // There is one preview, and a subagent's stream is not it.
            P::Delta(_) if event.subagent.is_some() => return,
            // A move made anywhere lands here even where its `session_changed`
            // was missed: this one is in the log.
            P::AgentSwitched { to, .. } => {
                let to = *to;
                self.patch(&id, |i| i.harness = to);
                None
            }
            P::PermissionRequested { .. } | P::QuestionsAsked { .. } => return self.raised(event),
            P::PermissionDecided { request_id, .. } => {
                let of = |a: &AgentEvent| request_of(a) == Some(request_id) && a.session_id == id;
                self.asks.retain(|a| !of(a));
                return self.asks_moved(&id);
            }
            P::Notice { model, .. } => model.clone(),
            _ => None,
        };
        self.wait_on(&event);
        self.follow_cards(&event);
        if let P::BackgroundTasksChanged { tasks } = &event.payload {
            // The latest set replaces: an empty one is how a dead child's go.
            self.tasks.insert(id.clone(), tasks.clone());
            self.serving.remove(&id);
            if tasks.is_empty() {
                self.tasks.remove(&id);
                self.drop_stranded(&id);
            }
            self.list_version += 1;
        }
        // The agent moved to another model for good, a refusal's fallback. Its
        // next send must not restate the one it left.
        if let Some(model) = model.filter(|_| self.selected.as_ref() == Some(&id)) {
            self.controls.model = model;
        }
        // A relayed prompt was never drawn as a row, so its delivery retires none.
        let waited = matches!(
            event.payload,
            P::UserMessage {
                queued: true,
                from: None,
                ..
            }
        );
        if waited {
            self.delivered(&event);
        }
        if matches!(event.payload, P::UserMessage { .. }) {
            // Any message brings a set-aside task back.
            let now = time::rfc3339(self.now);
            self.patch(&id, |i| {
                (i.aside, i.continue_at, i.continue_off) = (false, None, false);
                i.modified = now.clone();
            });
        }
        let delta = matches!(event.payload, P::Delta(_));
        if self.loaded(&id) || delta && self.chats.contains_key(&id) {
            self.open(&id).event(event);
        } else if delta {
            // One not opened yet is still followed, so opening it mid-block draws
            // the block whole.
            let chat = self.unopened.entry(id.clone()).or_default();
            chat.event(event);
            if chat.streaming.is_none() {
                self.unopened.remove(&id);
            }
        } else if !matches!(event.payload, P::UsageUpdate(_)) {
            let held = self.chats.get_mut(&id).or(self.unopened.get_mut(&id));
            if let Some(chat) = held {
                chat.supersede(&event);
            }
            self.keep_event(&event);
            if self.awaits(&id) {
                self.early.hold(event);
            }
        }
        self.sync_wait(&id);
        self.keep_cloud(&id);
    }

    /// Whether the turn has nothing to show, and how much thinking it holds.
    fn wait_on(&mut self, event: &AgentEvent) {
        let id = event.session_id.clone();
        match &event.payload {
            // Announced within 30ms of every tool result and at each turn's top.
            // A prompt going out is the other start, and fx's only one.
            P::ModelRequestStarted | P::UserMessage { .. } => {
                self.working.insert(id, 0);
            }
            // fx streams no tool call as a block, so a wait cleared by its first
            // text would leave the first call bare: there the turn is the wait.
            P::Delta(DeltaEvent::BlockStart { block_type, .. }) if event.harness != Harness::Fx => match block_type {
                BlockType::Thinking => drop(self.working.insert(id, 0)),
                _ => drop(self.working.remove(&id)),
            },
            P::UsageUpdate(usage) => {
                if let (Some(tokens), Some(held)) = (usage.reasoning_tokens, self.working.get_mut(&id)) {
                    *held = tokens;
                }
            }
            P::TurnCompleted { .. } => drop(self.working.remove(&id)),
            _ => {}
        }
    }

    /// Brings the open transcript's working row in line. Only during a turn.
    pub(crate) fn sync_wait(&mut self, id: &str) {
        let tokens = self.working.get(id).copied().filter(|_| self.busy(id));
        if let Some(chat) = self.chats.get_mut(id) {
            chat.wait(tokens);
        }
    }

    /// [`Store::sync_wait`] for every transcript, where a list or a reconnect may
    /// have ended turns no event told of.
    pub(crate) fn sync_waits(&mut self) {
        for id in self.chats.keys().cloned().collect::<Vec<_>>() {
            self.sync_wait(&id);
        }
    }

    /// The agent stopped to ask, and holds its turn until it is answered.
    fn raised(&mut self, event: AgentEvent) {
        let id = event.session_id.clone();
        let same = |a: &AgentEvent| a.session_id == id && request_of(a) == request_of(&event);
        if !self.asks.iter().any(same) {
            self.asks.push(event);
        }
        self.asks_moved(&id);
    }

    /// Secret and vault cards, which are in the log and drawn from it.
    fn follow_cards(&mut self, event: &AgentEvent) {
        let id = &event.session_id;
        let request = match &event.payload {
            P::SecretRequested {
                request_id, bot: false, ..
            } => request_id,
            P::VaultUnlockRequested { request_id, .. } => request_id,
            // Closes either kind.
            P::SecretAnswered { request_id, .. } => {
                if let Some(open) = self.secret_asks.get_mut(id) {
                    open.remove(request_id);
                    if open.is_empty() {
                        self.secret_asks.remove(id);
                    }
                }
                self.list_version += 1;
                return;
            }
            _ => return,
        };
        let open = self.secret_asks.entry(id.clone()).or_default();
        open.insert(request.clone());
        self.list_version += 1;
    }

    /// The last background task went, and with no turn running nothing is left
    /// that could answer a card. Where the server has not said since a
    /// reconnect whether one runs, it is asked.
    fn drop_stranded(&mut self, id: &str) {
        if self.busy(id) {
            return;
        }
        match self.server_statuses.get(id) {
            Some(SessionStatus::InProgress) => {}
            Some(_) => self.drop_asks(id),
            None => {
                let session = id.to_string();
                self.call(
                    id,
                    "session_index_item",
                    json!({ "sessionId": id }),
                    move |store, reply| {
                        let Ok(row) = parse::<Option<SessionIndexItem>>(reply) else {
                            return;
                        };
                        let heard = store.server_statuses.get(&session).copied();
                        if heard.or(row.map(|r| r.status)) != Some(SessionStatus::InProgress) {
                            store.drop_asks(&session);
                        }
                    },
                );
            }
        }
    }

    pub(crate) fn drop_asks(&mut self, id: &str) {
        self.asks.retain(|a| a.session_id != id);
        self.asks_moved(id);
    }

    fn asks_moved(&mut self, id: &str) {
        self.list_version += 1;
        if let Some(chat) = self.chats.get_mut(id) {
            chat.moved_on = true;
            chat.version += 1;
        }
    }

    fn titled(&mut self, id: &str, title: String, locked: bool) {
        // A generated title can land after the reader's own rename.
        self.patch(id, |i| {
            if locked || !i.title_locked {
                (i.title, i.title_locked) = (title.clone(), locked);
            }
        });
        self.clock += 1;
        let heard = Title {
            at: self.clock,
            title,
            locked,
        };
        self.titles.insert(id.into(), heard);
    }

    /// A session deleted here or anywhere.
    pub fn forget(&mut self, id: &str) {
        // Its child dying is the last thing it says.
        self.deleted.insert(id.into());
        self.note_write(id);
        self.sessions.retain(|i| i.session_id != id);
        self.settled.iter_mut().for_each(|s| s.retain(|i| i.session_id != id));
        self.asks.retain(|a| a.session_id != id);
        self.chats.remove(id);
        self.unopened.remove(id);
        self.statuses.remove(id);
        self.working.remove(id);
        self.tasks.remove(id);
        self.serving.remove(id);
        self.queued.remove(id);
        self.secret_asks.remove(id);
        self.unread_working.remove(id);
        self.picked.remove(id);
        self.picks.unsent.remove(id);
        self.questions.forget(id);
        self.kept.forget(id);
        self.cloud.forget(id);
        self.warm.forget(id);
        self.list_version += 1;
        if self.selected.as_deref() == Some(id) {
            self.new_task();
            self.ask(crate::Effect::Select(None));
        }
    }

    /// A server's unlogged state, sent on every connect. It replaces ours for
    /// its own sessions, and none of it is news: a card answered while the link
    /// was down must go, and one raised meanwhile must be drawn.
    fn live_state(&mut self, server: &str, state: &Value) {
        // It answers again, so a failure to reach it is over.
        self.error.take_if(|e| self.servers.unreached(e, server));
        let list = |key: &str| state[key].as_array().cloned().unwrap_or_default();
        let events = |key: &str| -> Vec<AgentEvent> { list(key).into_iter().filter_map(|e| read(key, e)).collect() };
        let (asks, tasks, secrets) = (events("asks"), events("tasks"), events("secrets"));
        for event in asks.iter().chain(&tasks).chain(&secrets) {
            self.servers.note(&event.session_id, server);
        }
        let servers = &self.servers;
        let ours = |id: &str| servers.of(id) == server;
        self.early.stale(ours);
        self.copies_dropped(server);
        let servers = &self.servers;
        let ours = |id: &str| servers.of(id) == server;
        self.kept.hears(ours);

        self.asks.retain(|a| !ours(&a.session_id));
        self.asks.extend(asks);
        self.secret_asks.retain(|id, _| !ours(id));
        for card in &secrets {
            if let P::SecretRequested { request_id, .. } | P::VaultUnlockRequested { request_id, .. } = &card.payload {
                let open = self.secret_asks.entry(card.session_id.clone()).or_default();
                open.insert(request_id.clone());
            }
        }
        self.tasks.retain(|id, _| !ours(id));
        for event in tasks {
            if let P::BackgroundTasksChanged { tasks } = event.payload
                && !tasks.is_empty()
            {
                self.tasks.insert(event.session_id, tasks);
            }
        }
        self.questions
            .connected(&state["questions"], &state["questionsInView"], ours);
        self.serving.retain(|id, _| !ours(id));
        for of in list("serving") {
            if let (Some(id), Some(ports)) = (of["sessionId"].as_str(), read("ports", of["ports"].clone())) {
                self.serving.insert(id.into(), ports);
            }
        }
        // The index is written on every change, so the list read after this is
        // the answer, and a live word from before the drop would outrank it.
        self.statuses.retain(|id, _| !ours(id));
        self.unopened.retain(|id, _| !ours(id));
        self.server_statuses.retain(|id, _| !ours(id));
        for chat in self.chats.iter_mut().filter(|(id, _)| ours(id)).map(|(_, chat)| chat) {
            chat.version += 1;
        }
        self.list_version += 1;
        self.sync_waits();
        // The open task's models, where the link was down as they were read.
        // `connected` asks for this machine's.
        if server != LOCAL && self.active_server() == server {
            self.sync_models();
        }

        // Absent from a server older than `queue_changed`, which says nothing.
        let queue_known = state["queued"].is_array();
        if queue_known {
            let mut held: HashMap<String, Vec<QueuedMessage>> = HashMap::new();
            for queue in list("queued") {
                if let Some(id) = queue["sessionId"].as_str() {
                    self.servers.note(id, server);
                    held.insert(id.into(), queue_of(&queue));
                }
            }
            for id in self.queued.keys().filter(|id| self.servers.of(id) == server) {
                held.entry(id.clone()).or_default();
            }
            for (id, queued) in held {
                self.queue_changed(&id, queued);
            }
        }
        self.read_from(server, Read::Sessions);
        if self.settled.is_some() {
            self.read_from(server, Read::Settled);
        }
        self.read_from(server, Read::Projects);
        self.read_from(server, Read::Bots);
        self.read_from(server, Read::Agents);
        self.resync(server, queue_known);
        self.untold(server);
    }
}

fn queue_of(payload: &Value) -> Vec<QueuedMessage> {
    read("a queue", payload["queued"].clone()).unwrap_or_default()
}
