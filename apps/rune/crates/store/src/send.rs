//! Sending: the row drawn at Enter, the line each session's sends stand in, the
//! queue behind a running turn, and what is undone when one fails.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use dray_core::attachments::Attachment;
use dray_core::events::{AgentEvent, AgentEventPayload as P, ApprovalPolicy, ImageRef};
use dray_core::harness::Harness;
use dray_core::models::{Effort, ModelId};
use dray_core::projects::Project;
use dray_core::session::{QueuedMessage, SendOutcome};
use dray_core::store::{SessionIndexItem, SessionSnapshot, SessionStatus};
use serde_json::{Value, json};

use ui_turns::queue::{self, Queued};

use crate::effect::{Effect, Errand, GiveBack, Prompt, Ran};
use crate::lost::{Asking, Landed, Lost, StartFrom, words_of};
use crate::provisional::{next_main_seq, provisional_id};
use crate::servers::{OURS, qualify, server_of};
use crate::{FIRST_TURNS, Store, place, time};

/// Queued ids remembered per session past their row, well over any queue a
/// reader types.
const QUEUE_SEEN: usize = 32;
const TITLE_CHARS: usize = 60;

#[derive(Default)]
pub(crate) struct Sends {
    pub(crate) lost: Lost,
    /// Counts sends and their failures, which tells what one could know of the others.
    clock: u64,
    /// Per session with a send out, those waiting on it. Sent beside one
    /// carrying a screenshot a prompt would arrive first, and beside the one
    /// starting the task it would reach a server that has no such task.
    lines: HashMap<String, VecDeque<Sending>>,
    /// Ids a `queue_changed` has named, newest last.
    queue_seen: HashMap<String, Vec<String>>,
    /// A later queue makes an earlier one's file read old news.
    queue_reads: HashMap<String, u64>,
    /// What waits on each errand that is out.
    errands: HashMap<u64, Errands>,
    errand: u64,
}

type Errands = Box<dyn FnOnce(&mut Store, Result<Ran, Option<String>>) + Send>;

/// Hears whether any of a send had landed before, or why nobody could say.
type Dropped = Box<dyn FnOnce(&mut Store, Result<(Sending, bool), (Sending, String)>) + Send>;

/// What a read of a session's log answers, as far as a send asks.
#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Log {
    events: Vec<AgentEvent>,
    older_before: Option<u64>,
}

/// One send on its way, on the picks it was made with.
#[derive(Clone)]
struct Sending {
    prompt: Prompt,
    /// Empty until a new task has its id.
    session: String,
    starts: bool,
    /// A task moving to another agent, which goes ahead of its prompt.
    moves: bool,
    cwd: String,
    project: String,
    /// A bot's chat moving to another agent, which is a new one in its folder.
    switches: bool,
    /// Off a checkout of the reader's own, so neither branch nor worktree applies.
    placed: bool,
    harness: Harness,
    model: ModelId,
    effort: Option<Effort>,
    stance: ApprovalPolicy,
    fast: bool,
    worktree: bool,
    start: String,
    /// When it was sent, among the sends that failed.
    at: u64,
    /// Where the reader was, so a failure is only said to one still there.
    here: u64,
    /// The row drawn for it.
    row: String,
    /// Where its files are on the machine it goes to, once they are there.
    uploaded: Option<Vec<String>>,
    edit: Option<u64>,
    model_moves: u64,
}

impl Store {
    /// Sends what the composer holds, on its controls. The composer clears at
    /// once: a send that fails hands its words back in [`Effect::GiveBack`].
    pub fn send(&mut self, prompt: Prompt) {
        let open = prompt.session.clone();
        let item = open.as_deref().and_then(|id| self.session(id)).cloned();
        let recorded = open
            .as_deref()
            .and_then(|id| self.listed_item(id))
            .or(item.as_ref())
            .map(|i| i.harness);
        let harness = self.controls.harness;
        let loaded = open.as_deref().filter(|id| self.loaded(id));
        let moving = loaded.is_some() && recorded != Some(harness);
        if moving && self.status_of(loaded.unwrap_or_default()) == SessionStatus::InProgress {
            let label = harness.label();
            self.error = Some(format!("Wait for this turn to finish before switching to {label}."));
            return self.give_back(prompt);
        }
        // Each agent resumes only its own chats, so a bot's moves by starting
        // another in its folder. A task moves in place.
        let switches = moving && item.as_ref().is_some_and(|i| self.bot_at(&i.cwd).is_some());
        let starts = open.is_none() || switches;
        let folder = match (&item, starts && !switches) {
            (Some(item), false) => Some(item.cwd.clone()),
            _ => self.project.clone(),
        };
        let Some(cwd) = folder else {
            self.error = Some("Attach a project first.".into());
            return self.give_back(prompt);
        };
        let session = open.filter(|_| !starts).unwrap_or_default();
        if starts {
            // The composer is about to belong to the new task, so nothing still
            // out from this page may report into it.
            self.moves += 1;
        }
        self.sends.clock += 1;
        let sending = Sending {
            at: self.sends.clock,
            starts,
            moves: moving && !switches,
            switches,
            project: item
                .filter(|_| switches)
                .map_or_else(|| cwd.clone(), |i| i.project_path),
            placed: false,
            harness,
            model: self.controls.model.clone(),
            effort: self.effort(),
            stance: self.stance_for(harness, self.controls.permission_mode, starts, server_of(&cwd)),
            fast: self.fast(),
            worktree: starts && prompt.use_worktree && self.bot_at(&cwd).is_none(),
            here: self.moves,
            row: provisional_id(),
            uploaded: None,
            edit: self.unsent_edit(&session),
            model_moves: self.picks.moves.get(&session).copied().unwrap_or(0),
            start: String::new(),
            cwd,
            session,
            prompt,
        };
        let from = sending.prompt.session.clone().filter(|_| switches);
        let Some(from) = from else {
            return self.start(sending);
        };
        // Words that came back with no answer may have landed in the chat it
        // moves from, and the next agent is handed that conversation.
        self.drop_landed(sending, from.clone(), move |store, sending| match sending {
            Ok((sending, _)) => {
                store.picked.remove(&from);
                store.picks.unsent.remove(&from);
                store.start(sending);
            }
            Err((sending, e)) => store.refused(sending, Some(e)),
        });
    }

    fn start(&mut self, mut sending: Sending) {
        sending.start = self.named(&sending);
        match self
            .unsure_start(StartFrom::Task, &sending.start)
            .filter(|_| sending.starts)
        {
            None => self.place_task(sending),
            Some(unsure) => {
                self.error = None;
                self.landed_start(unsure, move |store, landed| store.asked_after(sending, landed));
            }
        }
    }

    /// What tells this start from another.
    fn named(&self, sending: &Sending) -> String {
        let prompt = &sending.prompt;
        let paths: Vec<String> = prompt.attachments.iter().map(|a| a.path.clone()).collect();
        let (words, agent) = (words_of(&prompt.text, &paths), sending.harness.wire_name());
        if let Some(from) = prompt.session.as_ref().filter(|_| sending.switches) {
            return format!("{from}|{agent}|{words}");
        }
        // By repository where there is one: a clone the first try made moves the pick.
        let cwd = &sending.cwd;
        let project = self.projects.iter().find(|p| p.path == *cwd);
        let remote = project.and_then(|p| p.remote.as_deref());
        let repo = place::attach_slug(cwd)
            .or(remote.and_then(place::github_slug))
            .unwrap_or(cwd);
        format!("{}|{}|{agent}|{words}", server_of(cwd), repo.to_lowercase())
    }

    /// The same words went out before and were never answered for.
    fn asked_after(&mut self, mut sending: Sending, landed: Result<Landed, String>) {
        match landed {
            Err(e) => self.refused(sending, Some(e)),
            Ok(Landed::Fresh) => self.place_task(sending),
            Ok(Landed::Again(id)) => {
                sending.session = id;
                self.place_task(sending);
            }
            Ok(Landed::Made(made)) => {
                let id = made.index_item.session_id.clone();
                let status = self.server_statuses.get(&id).copied().unwrap_or(made.index_item.status);
                self.sends.lost.answered(&id, None);
                self.started(*made);
                self.set_status(&id, status);
                if sending.here == self.moves {
                    self.go(Some(id));
                }
                self.ask(Effect::Sent(sending.prompt));
            }
        }
    }

    /// Finds a new task its folder, where the pick names none yet: the clone its
    /// machine makes of the project, or a scratch folder for no project.
    fn place_task(&mut self, mut sending: Sending) {
        let server = server_of(&sending.cwd).to_string();
        if !sending.starts {
            return self.begin(sending);
        }
        if sending.prompt.own_machine {
            let place = Errand::Place {
                project: sending.cwd.clone(),
                harness: sending.harness,
                prompt: sending.prompt.clone(),
            };
            return self.errand(place, move |store, ran| match ran {
                Ok(Ran::Placed { path, projects }) => {
                    store.set_projects_of(server_of(&path), projects);
                    (sending.cwd, sending.project) = (path.clone(), path);
                    (sending.placed, sending.worktree) = (true, true);
                    // The checkout's own branch, which this machine never saw. A
                    // draft's base was picked by hand.
                    if sending.prompt.draft.is_none() {
                        sending.prompt.base_ref = None;
                    }
                    store.begin(sending);
                }
                Ok(_) => store.refused(sending, None),
                Err(why) => store.refused(sending, why),
            });
        }
        if place::is_no_project(&sending.cwd) {
            let args = json!({ "hint": sending.prompt.text });
            return self.call_server(server.clone(), "new_scratch_dir", args, move |store, made| match made {
                Ok(path) => {
                    sending.cwd = qualify(path.as_str().unwrap_or_default(), &server);
                    (sending.project, sending.placed, sending.worktree) = (sending.cwd.clone(), true, false);
                    store.begin(sending);
                }
                Err(e) => {
                    let why = match e.contains("unknown command") {
                        true => "Update this server to start a task with no project.".into(),
                        false => e,
                    };
                    // Said wherever the reader is: no task stands to show it.
                    store.refused(sending, Some(why.clone()));
                    store.say(why);
                }
            });
        }
        if place::attach_remote(&sending.cwd).is_none() {
            return self.begin(sending);
        }
        let Some(slug) = place::attach_slug(&sending.cwd).map(str::to_string) else {
            let why = "Only a GitHub project can be added to another machine.";
            return self.refused(sending, Some(why.into()));
        };
        self.cloning = Some(sending.cwd.clone());
        let (pick, prompt) = (sending.cwd.clone(), sending.prompt.clone());
        self.errand(Errand::Reach { pick, prompt }, move |store, ran| match ran {
            Ok(_) => store.clone_for(sending, server, slug),
            Err(why) => {
                store.cloning = None;
                store.refused(sending, why);
            }
        });
    }

    fn clone_for(&mut self, mut sending: Sending, server: String, slug: String) {
        let args = json!({ "slug": slug });
        self.call_server(server.clone(), "clone_github_repo", args, move |store, reply| {
            store.cloning = None;
            let list = reply.and_then(|r| serde_json::from_value::<Vec<Project>>(r).map_err(|e| e.to_string()));
            let made = list.and_then(|list| {
                store.set_projects_of(&server, list);
                let is = |p: &&Project| {
                    p.remote
                        .as_deref()
                        .and_then(place::github_slug)
                        .is_some_and(|s| s.eq_ignore_ascii_case(&slug))
                };
                let made = store.projects.iter().find(|p| server_of(&p.path) == server && is(p));
                let name = store.server_name(&server);
                made.map(|p| p.path.clone())
                    .ok_or(format!("{slug} was cloned on {name} but is not listed there."))
            });
            match made {
                Ok(path) => {
                    if store.project.as_deref() == Some(&sending.cwd) {
                        store.pick_clone(&path);
                    }
                    // The worktree pick stands: only a scratch folder has no use for one.
                    (sending.cwd, sending.project, sending.placed) = (path.clone(), path, true);
                    store.begin(sending);
                }
                Err(e) => {
                    store.ask(Effect::NotPlaced(e));
                    store.refused(sending, None);
                }
            }
        });
    }

    fn errand(&mut self, errand: Errand, then: impl FnOnce(&mut Store, Result<Ran, Option<String>>) + Send + 'static) {
        self.sends.errand += 1;
        let id = self.sends.errand;
        self.sends.errands.insert(id, Box::new(then));
        self.ask(Effect::Errand(id, errand));
    }

    /// An [`Effect::Errand`] is over. A failure with no words was said already.
    pub fn ran(&mut self, errand: u64, how: Result<Ran, Option<String>>) {
        if let Some(then) = self.sends.errands.remove(&errand) {
            then(self, how);
        }
    }

    /// The pick moves onto the clone its machine just made, as the newest one.
    fn pick_clone(&mut self, path: &str) {
        self.select_project(Some(path));
    }

    /// Refused before there was a task.
    fn refused(&mut self, sending: Sending, why: Option<String>) {
        if let Some(why) = why {
            self.fail(sending.here, why);
        }
        self.give_back(sending.prompt);
    }

    /// Back in the composer it was typed in, wherever the reader is by now.
    fn give_back(&mut self, prompt: Prompt) {
        let to = prompt.session.clone();
        let taken = false;
        self.ask(Effect::GiveBack(GiveBack { prompt, to, taken }));
    }

    /// Draws the send and takes its place in line.
    fn begin(&mut self, mut sending: Sending) {
        if sending.starts && sending.session.is_empty() {
            let id = sending.prompt.id.clone();
            sending.session = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        }
        let id = sending.session.clone();
        if sending.starts {
            self.servers.note(&id, server_of(&sending.cwd));
            // A reader who moved on keeps their place, and the task starts in
            // the sidebar.
            if sending.here == self.moves {
                self.go(Some(id.clone()));
            }
        }
        // A new task's own failure still reports to a reader still on it.
        self.error = None;
        // The composer must read busy the moment Enter lands: the server says
        // the same once the prompt reaches the agent, a cold start away.
        self.working.insert(id.clone(), 0);
        self.set_status(&id, SessionStatus::InProgress);
        if sending.starts {
            // With no row there is no transcript, so a card raised before the
            // server answers this very send would never be drawn.
            self.upsert(sending.shell(self.now));
        } else {
            self.draw(&sending);
        }
        match self.sends.lines.get_mut(&id) {
            Some(line) => line.push_back(sending),
            None => {
                self.sends.lines.insert(id, VecDeque::new());
                self.wake(sending);
            }
        }
    }

    /// Another machine may be asleep, and has none of the prompt's files.
    fn wake(&mut self, mut sending: Sending) {
        let server = server_of(&sending.cwd);
        if server == crate::LOCAL {
            return self.dispatch(sending);
        }
        let errand = Errand::Wake {
            session: sending.session.clone(),
            server: server.into(),
            row: sending.row.clone(),
            prompt: sending.prompt.clone(),
        };
        self.errand(errand, move |store, ran| match ran {
            Ok(ran) => {
                if let Ran::Uploaded(paths) = ran {
                    sending.uploaded = Some(paths);
                }
                store.dispatch(sending);
            }
            Err(why) => store.failed(sending, why, false),
        });
    }

    /// The send ahead has its answer. `has_task` is false where it was the one
    /// starting the task and that failed, so there is nothing to send to.
    fn leave(&mut self, id: &str, has_task: bool) {
        let Some(next) = self.sends.lines.get_mut(id).map(VecDeque::pop_front) else {
            return;
        };
        match next {
            None => drop(self.sends.lines.remove(id)),
            Some(next) if has_task => self.wake(next),
            // Behind the prompt that failed, which went to the same composer.
            Some(mut next) => {
                next.prompt.session = None;
                self.give_back(next.prompt);
                self.leave(id, false);
            }
        }
    }

    fn dispatch(&mut self, sending: Sending) {
        if sending.starts {
            return self.switch_first(sending);
        }
        let id = sending.session.clone();
        self.drop_landed(sending, id.clone(), move |store, sending| match sending {
            Ok((sending, false)) => store.switch_first(sending),
            Ok((sending, true)) => {
                store.undraw(&sending);
                store.draw(&sending);
                store.switch_first(sending);
            }
            Err((sending, e)) => store.failed(sending, Some(e), false),
        });
    }

    /// Takes out what `from` holds already of words that came back with no
    /// answer. `then` hears whether any of it was there, and nothing where it
    /// was all of it: there is nothing left to send.
    fn drop_landed(
        &mut self,
        sending: Sending,
        from: String,
        then: impl FnOnce(&mut Store, Result<(Sending, bool), (Sending, String)>) + Send + 'static,
    ) {
        if !self.sends.lost.unsure(&from, &sending.prompt, sending.at) {
            return then(self, Ok((sending, false)));
        }
        let asking = Asking::new(sending.prompt.clone(), sending.at);
        self.ask_after(sending, from, asking, Box::new(then));
    }

    fn ask_after(&mut self, sending: Sending, from: String, mut asking: Asking, then: Dropped) {
        let id = from.clone();
        let held = self.sends.lost.unsure_held(&from, &asking).cloned().collect();
        self.logged_since(sending, from, held, move |store, sending, logged| {
            let logged = match logged {
                Ok(logged) => logged,
                Err(e) => return then(store, Err((sending, e))),
            };
            let (waiting, now) = (store.waiting(&id), store.now);
            if let Some(wait) = store.sends.lost.take_landed(&id, &mut asking, now, &waiting, &logged) {
                return store.later(wait, move |store| store.ask_after(sending, id, asking, then));
            }
            if !asking.found() {
                return then(store, Ok((sending, false)));
            }
            store.refresh_held(&id);
            let sending = sending.with(asking.prompt);
            if !sending.prompt.text.is_empty() || !sending.prompt.attachments.is_empty() {
                return then(store, Ok((sending, true)));
            }
            if sending.starts {
                return store.ask(Effect::Sent(sending.prompt));
            }
            store.undraw(&sending);
            store.release(&id);
            store.took(sending);
        });
    }

    /// The log of `from`, back to something of each `held`.
    fn logged_since(
        &mut self,
        sending: Sending,
        from: String,
        held: Vec<HashSet<String>>,
        then: impl FnOnce(&mut Store, Sending, Result<Vec<AgentEvent>, String>) + Send + 'static,
    ) {
        let id = from.clone();
        self.read_log(sending, from, Some(FIRST_TURNS), move |store, sending, page| {
            let page = match page {
                Ok(page) => page,
                Err(e) => return then(store, sending, Err(e)),
            };
            let ids: HashSet<&str> = page.events.iter().map(|e| e.id.as_str()).collect();
            let reaches = |held: &HashSet<String>| held.is_empty() || held.iter().any(|id| ids.contains(id.as_str()));
            if page.older_before.is_none() || held.iter().all(reaches) {
                return then(store, sending, Ok(page.events));
            }
            store.read_log(sending, id, None, |store, sending, log| {
                then(store, sending, log.map(|log| log.events));
            });
        });
    }

    /// A task moving agent moves ahead of its prompt, so a server that can't
    /// refuses it rather than the old agent answering under the new one's name.
    fn switch_first(&mut self, sending: Sending) {
        if !sending.moves {
            return self.note_and_send(sending);
        }
        let id = sending.session.clone();
        let mut args = sending.picks();
        args["sessionId"] = id.clone().into();
        self.call(&id, "switch_agent", args, move |store, reply| match reply {
            Ok(_) => store.note_and_send(sending),
            Err(e) if e.contains("unknown command") => {
                let name = store.server_name(store.servers.of(&sending.session));
                store.failed(sending, Some(format!("{name} needs an update")), false);
            }
            Err(e) => store.failed(sending, Some(e), false),
        });
    }

    /// Remembers the send as it goes, so one with no answer can be asked after.
    fn note_and_send(&mut self, sending: Sending) {
        let id = sending.session.clone();
        if sending.starts {
            let server = server_of(&sending.cwd);
            self.sends
                .lost
                .starting(StartFrom::Task, &sending.start, server, &id, self.now);
            return self.deliver(sending);
        }
        if let Some(chat) = self.chat(&id) {
            let held = chat.events.iter().map(|e| e.id.clone()).collect();
            return self.note_message(sending, held);
        }
        // Not loaded here, its last turn tells this send from an older one.
        self.read_log(sending, id, Some(1), move |store, sending, log| match log {
            Ok(log) => store.note_message(sending, log.events.into_iter().map(|e| e.id).collect()),
            Err(e) => store.failed(sending, Some(e), false),
        });
    }

    fn note_message(&mut self, sending: Sending, held: HashSet<String>) {
        let waiting = self.waiting(&sending.session);
        let own = (&*sending.session, &*sending.row);
        self.sends
            .lost
            .sending(own, &sending.prompt, (sending.at, self.now), held, &waiting);
        self.deliver(sending);
    }

    fn deliver(&mut self, sending: Sending) {
        let args = sending.args();
        let server = server_of(&sending.cwd).to_string();
        self.call_server(server, "send_msg", args, move |store, reply| {
            let out = reply.and_then(|r| serde_json::from_value::<SendOutcome>(r).map_err(|e| e.to_string()));
            match out {
                Ok(outcome) => store.answered(sending, outcome),
                Err(e) => store.failed(sending, Some(e), true),
            }
        });
    }

    fn answered(&mut self, sending: Sending, outcome: SendOutcome) {
        let id = sending.session.clone();
        self.over(&sending, None);
        if !sending.starts {
            self.sent_pick(&id, sending.edit);
            // Another client moved the model while this was out, and that stands.
            let moved = self.picks.moves.get(&id).copied().unwrap_or(0) != sending.model_moves;
            let now = time::rfc3339(self.now);
            self.patch(&id, |i| {
                // The agent itself moves on the server's word alone.
                if i.harness != sending.harness {
                    return;
                }
                if !moved {
                    (i.model, i.effort) = (sending.model.clone(), sending.effort);
                }
                (i.permission_mode, i.fast) = (sending.stance, sending.fast);
                (i.aside, i.modified) = (false, now.clone());
            });
        }
        if let Some(queued) = outcome.queued {
            // The queue draws its own row, so this one would say it twice.
            self.undraw(&sending);
            self.queue_sent(&id, queued, sending.prompt.attachments.clone());
        }
        match outcome.snapshot {
            Some(snapshot) => self.started(snapshot),
            None => self.set_issues(&id, outcome.issues),
        }
        self.took(sending);
    }

    /// A send that went out is done, `error` being what came of it.
    fn over(&mut self, sending: &Sending, error: Option<&str>) {
        self.sends.clock += 1;
        let (lost, now) = (&mut self.sends.lost, self.sends.clock);
        match sending.starts {
            true => lost.answered(&sending.session, error),
            false => lost.over(&sending.session, &sending.row, error, now),
        }
    }

    fn took(&mut self, sending: Sending) {
        self.ask(Effect::Sent(sending.prompt));
        self.leave(&sending.session, true);
    }

    /// `out` says the prompt itself went, so its server may still hold it.
    fn failed(&mut self, sending: Sending, why: Option<String>, out: bool) {
        let id = sending.session.clone();
        if out {
            self.over(&sending, why.as_deref());
        }
        self.release(&id);
        self.undraw(&sending);
        if sending.starts {
            // The task it drew was never made. Back to the composer it was typed in.
            self.chats.remove(&id);
            self.early.forget(&id);
            if self.selected.as_ref() == Some(&id) {
                self.go(None);
            }
            self.drop_unmade(&id);
        }
        if let Some(why) = why {
            self.fail(sending.here, why);
        }
        let starts = sending.starts;
        self.give_back(sending.prompt);
        self.leave(&id, !starts);
    }

    /// A list read while a start was out may have listed a task never made.
    fn drop_unmade(&mut self, id: &str) {
        let session = id.to_string();
        self.call(
            id,
            "session_index_item",
            json!({ "sessionId": id }),
            move |store, reply| {
                if reply == Ok(Value::Null) {
                    store.sessions.retain(|i| i.session_id != session);
                    store.list_version += 1;
                }
            },
        );
    }

    /// Lets go of the busy state drawn at Enter, unless the server says a turn
    /// is running: this prompt did not start that one.
    fn release(&mut self, id: &str) {
        let said = self.server_statuses.get(id).copied();
        let said = said.or_else(|| self.listed_item(id).map(|i| i.status));
        if said != Some(SessionStatus::InProgress) {
            self.working.remove(id);
            self.set_status(id, SessionStatus::Idle);
        }
    }

    fn draw(&mut self, sending: &Sending) {
        let now = self.now;
        if let Some(chat) = self.chat(&sending.session) {
            chat.event(sending.drawn(next_main_seq(&chat.events), now));
        }
    }

    /// Takes back this send's own row: another typed since still waits.
    fn undraw(&mut self, sending: &Sending) {
        if let Some(chat) = self.chats.get_mut(&sending.session) {
            chat.remove(&sending.row);
        }
    }

    /// The last `turns` of a session's log, or all of it. Empty where there is
    /// no such session.
    fn read_log(
        &mut self,
        sending: Sending,
        id: String,
        turns: Option<u32>,
        then: impl FnOnce(&mut Store, Sending, Result<Log, String>) + Send + 'static,
    ) {
        let mut args = json!({ "sessionId": id });
        if let Some(turns) = turns {
            args["turns"] = turns.into();
            self.read_as(server_of(&sending.cwd), Some(&sending.cwd), &mut args);
        }
        let server = server_of(&sending.cwd).to_string();
        self.call_server(server, "get_session_by_id", args, move |store, reply| {
            let log = reply.and_then(|r| serde_json::from_value::<Option<Log>>(r).map_err(|e| e.to_string()));
            then(store, sending, log.map(Option::unwrap_or_default));
        });
    }

    fn waiting(&self, id: &str) -> Vec<QueuedMessage> {
        self.queued
            .get(id)
            .into_iter()
            .flatten()
            .map(|q| q.message.clone())
            .collect()
    }

    /// Puts a session just made in the list and its transcript in place.
    pub(crate) fn started(&mut self, snapshot: SessionSnapshot) {
        let item = snapshot.index_item.clone();
        self.upsert(snapshot);
        match self.sessions.iter_mut().find(|i| i.session_id == item.session_id) {
            Some(held) => *held = item,
            None => self.sessions.push(item),
        }
        self.list_version += 1;
    }

    /// A fork came back: it opens at once.
    pub(crate) fn forked(&mut self, made: Value) {
        match serde_json::from_value::<SessionSnapshot>(made) {
            Ok(snapshot) => {
                let item = snapshot.index_item.clone();
                self.started(snapshot);
                self.go(Some(item.session_id.clone()));
                self.moves += 1;
                self.restore_controls(&item);
            }
            Err(e) => self.say(e.to_string()),
        }
    }

    /// The prompt a turn took was queued by this send. Once `queue_changed` has
    /// named it, it keeps its place there, or its absence.
    fn queue_sent(&mut self, id: &str, message: QueuedMessage, attachments: Vec<Attachment>) {
        let seen = self
            .sends
            .queue_seen
            .get(id)
            .is_some_and(|seen| seen.contains(&message.id));
        let rows = self.queued.entry(id.into()).or_default();
        let row = Queued { message, attachments };
        match rows.iter_mut().find(|q| q.message.id == row.message.id) {
            Some(held) => *held = row,
            None if !seen => rows.push(row),
            None => {}
        }
        self.queue_moved(id);
    }

    /// A session's whole queue, as its server holds it. A row already drawn
    /// keeps its attachments, and one typed elsewhere has its own read here.
    pub(crate) fn queue_changed(&mut self, id: &str, queued: Vec<QueuedMessage>) {
        let read = self.sends.queue_reads.entry(id.into()).or_default();
        *read += 1;
        let read = *read;
        let seen = self.sends.queue_seen.entry(id.into()).or_default();
        seen.retain(|id| !queued.iter().any(|q| q.id == *id));
        seen.extend(queued.iter().map(|q| q.id.clone()));
        seen.drain(..seen.len().saturating_sub(QUEUE_SEEN));

        let held = self.queued.get(id).map_or(&[][..], Vec::as_slice);
        let new = queued.iter().filter(|m| !held.iter().any(|q| q.message.id == m.id));
        let paths: Vec<String> = new.flat_map(|m| m.attachment_paths.clone()).collect();
        if paths.is_empty() {
            return self.lay_queue(id, queued, &[]);
        }
        let session = id.to_string();
        self.call(
            id,
            "read_attachments",
            json!({ "paths": paths }),
            move |store, reply| {
                if store.sends.queue_reads.get(&session) == Some(&read) {
                    let files: Vec<Attachment> = reply
                        .ok()
                        .and_then(|r| serde_json::from_value(r).ok())
                        .unwrap_or_default();
                    store.lay_queue(&session, queued, &files);
                }
            },
        );
    }

    fn lay_queue(&mut self, id: &str, queued: Vec<QueuedMessage>, files: &[Attachment]) {
        let server = self.servers.of(id).to_string();
        let drawn = self.queued.remove(id).unwrap_or_default();
        let rows = queue::rows(&drawn, queued, files, |path| qualify(path, &server));
        self.queued.insert(id.into(), rows);
        self.queue_moved(id);
    }

    fn queue_moved(&mut self, id: &str) {
        if self.queued.get(id).is_some_and(Vec::is_empty) {
            self.queued.remove(id);
        }
        if let Some(chat) = self.chats.get_mut(id) {
            chat.version += 1;
        }
        self.list_version += 1;
    }

    /// A queued prompt reached the agent, so its row gives way to the real one.
    /// By place, since the event carries its own id: the oldest row the server
    /// has named, as a send's reply can draw a newer one before its word.
    pub(crate) fn delivered(&mut self, event: &AgentEvent) {
        let id = &event.session_id;
        let Some(rows) = self.queued.get_mut(id) else { return };
        let seen = self.sends.queue_seen.get(id).filter(|seen| !seen.is_empty());
        let at = match seen {
            Some(seen) => rows.iter().position(|q| seen.contains(&q.message.id)),
            None => Some(0),
        };
        if let Some(at) = at.filter(|at| *at < rows.len()) {
            let row = rows.remove(at);
            if let Some(chat) = self.chats.get_mut(id) {
                chat.carry(&images_of(&row.attachments), event);
            }
        }
        self.queue_moved(&event.session_id);
    }

    /// Queued prompts delivered while the link was down take their rows, oldest first.
    pub(crate) fn flushed(&mut self, id: &str, fresh: &[Arc<AgentEvent>]) {
        let gone = fresh
            .iter()
            .filter(|e| matches!(e.payload, P::UserMessage { queued: true, .. }))
            .count();
        if let Some(rows) = self.queued.get_mut(id).filter(|_| gone > 0) {
            rows.drain(..gone.min(rows.len()));
            self.queue_moved(id);
        }
    }

    /// Takes back the newest prompt still waiting, and hands it to the composer.
    /// `None` from the server means the agent has it, and it lands as any other.
    pub fn cancel_queued(&mut self, id: &str) {
        // Read now: the cancel's own `queue_changed` drops the row, and its
        // attachments with it, before the answer.
        let before = self.queued.get(id).cloned().unwrap_or_default();
        let session = id.to_string();
        self.act(id, "cancel_queued", json!({ "sessionId": id }), move |store, reply| {
            let taken = serde_json::from_value::<Option<QueuedMessage>>(reply).ok().flatten();
            let rows = store.queued.entry(session.clone()).or_default();
            match &taken {
                Some(taken) => rows.retain(|q| q.message.id != taken.id),
                // Rows the server no longer holds: Esc would do nothing on them.
                None => rows.retain(|q| !before.iter().any(|b| b.message.id == q.message.id)),
            }
            store.queue_moved(&session);
            let Some(taken) = taken else { return };
            let row = before.into_iter().find(|q| q.message.id == taken.id);
            let prompt = Prompt {
                session: Some(session.clone()),
                text: taken.text,
                attachments: row.map(|q| q.attachments).unwrap_or_default(),
                ..Prompt::default()
            };
            store.ask(Effect::GiveBack(GiveBack {
                prompt,
                to: Some(session),
                taken: true,
            }));
        });
    }

    pub(crate) fn server_name(&self, server: &str) -> String {
        let remote = self.servers.remotes.get(server);
        remote.map_or_else(|| OURS.into(), |r| r.name.clone())
    }

    pub(crate) fn issues_changed(&mut self, id: &str, issues: Value) {
        if let Some(issues) = crate::read("a session's issues", issues) {
            self.set_issues(id, issues);
        }
    }

    fn set_issues(&mut self, id: &str, issues: Vec<dray_core::issues::IssueRef>) {
        self.patch(id, |i: &mut SessionIndexItem| i.issues = issues.clone());
        self.list_version += 1;
    }
}

impl Sending {
    fn branch(&self) -> Option<&String> {
        self.prompt
            .branch
            .as_ref()
            .filter(|_| self.starts && !self.worktree && !self.placed)
    }

    /// With what is `left` of it to send, the uploaded files of the rest let go.
    fn with(mut self, left: Prompt) -> Sending {
        if let Some(uploaded) = &mut self.uploaded {
            let mut sent = self.prompt.attachments.iter();
            let kept = |path: &str| left.attachments.iter().any(|a| a.path == path);
            uploaded.retain(|_| sent.next().is_some_and(|a| kept(&a.path)));
        }
        self.prompt = left;
        self
    }

    fn picks(&self) -> Value {
        json!({
            "harness": self.harness.wire_name(), "model": self.model, "effort": self.effort,
            "permissionMode": self.stance, "fast": self.fast,
        })
    }

    fn args(&self) -> Value {
        let mut args = self.picks();
        let picked = || self.prompt.attachments.iter().map(|a| a.path.clone()).collect();
        let paths: Vec<String> = self.uploaded.clone().unwrap_or_else(picked);
        let origin = origin();
        let more = json!({
            "sessionId": self.session,
            "prompt": self.prompt.text,
            "attachmentPaths": paths,
            "cwd": crate::servers::split_path(&self.cwd).1,
            "branch": self.branch(),
            "useWorktree": self.starts && self.worktree,
            "worktreeName": null,
            "baseRef": self.prompt.base_ref.as_ref().filter(|_| self.starts && self.worktree),
            "isNewSession": self.starts,
            "device": origin.device,
            "sentAt": origin.sent_at,
            // The composer drew a bot's first pick, so these are the reader's own.
            "firstPickShown": true,
        });
        if let (Value::Object(args), Value::Object(more)) = (&mut args, more) {
            args.extend(more);
        }
        if let Some(reply) = &self.prompt.reply_to {
            args["replyTo"] = json!(reply);
        }
        if self.starts && self.prompt.draft.is_some() {
            args["fromDraft"] = true.into();
        }
        args
    }

    /// The prompt as drawn until the server answers.
    fn drawn(&self, seq: u64, now: i64) -> AgentEvent {
        AgentEvent {
            id: self.row.clone(),
            session_id: self.session.clone(),
            harness: self.harness,
            seq,
            ts: time::rfc3339(now),
            turn_id: None,
            subagent: None,
            payload: P::UserMessage {
                text: self.prompt.text.clone(),
                images: images_of(&self.prompt.attachments),
                issues: Vec::new(),
                baseline: None,
                queued: false,
                from: None,
                cwd: None,
                kickoff: false,
                reply_to: self.prompt.reply_to.clone(),
            },
        }
    }

    /// The task before its server has said a word about it. Its real title,
    /// worktree and branch come with the answer.
    fn shell(&self, at: i64) -> SessionSnapshot {
        let now = time::rfc3339(at);
        let title: String = self
            .prompt
            .text
            .trim()
            .replace('\n', " ")
            .chars()
            .take(TITLE_CHARS)
            .collect();
        let mut item = self.picks();
        let more = json!({
            "sessionId": self.session, "cwd": self.cwd, "projectPath": self.project, "branch": self.branch(),
            "worktreeName": null, "title": title, "status": "in_progress",
            "created": now, "modified": now, "archived": false, "pinned": false,
        });
        if let (Value::Object(item), Value::Object(more)) = (&mut item, more) {
            item.extend(more);
        }
        SessionSnapshot {
            index_item: serde_json::from_value(item).expect("every field an entry must have"),
            events: vec![self.drawn(0, at)],
            older_before: None,
            lite: false,
        }
    }
}

/// The pictures of a prompt whose copies are not made yet: by their preview,
/// never the path they were picked from.
pub fn images_of(attachments: &[Attachment]) -> Vec<ImageRef> {
    let shown = attachments.iter().filter(|a| a.is_image && a.preview.is_some());
    shown
        .map(|a| ImageRef {
            path: None,
            url: a.preview.clone(),
            mime_type: a.mime_type.clone(),
        })
        .collect()
}

/// Where and when the reader's own words are sent, which the agent is told.
pub struct Origin {
    pub device: &'static str,
    pub sent_at: String,
}

/// This machine, now.
pub fn origin() -> Origin {
    Origin {
        device: device(),
        sent_at: time::wall_clock(chrono::Local::now()),
    }
}

fn device() -> &'static str {
    match std::env::consts::OS {
        "macos" => "mac",
        os => os,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, event_json, holding, ids, said, session_json, tail};
    use crate::seen::Looking;

    const AT: &str = "2026-01-01T00:00:00Z";
    const LOST: &str = "lost the connection to This Mac";

    fn look(store: &mut Store, session: Option<&str>) {
        let session = session.map(str::to_string);
        let at = Looking {
            session,
            ..Looking::default()
        };
        store.look(at, 1);
    }

    /// A store on the open task `s`, up and quiet.
    fn open() -> Store {
        let mut store = Store::default();
        store.connected();
        store.land_projects(json!([{ "path": "/repo", "name": "repo", "space": null, "lastSelected": AT }]));
        store.land_sessions(json!([session_json("s", "s", AT, Value::Null)]));
        holding_quietly(&mut store);
        look(&mut store, Some("s"));
        store.take_effects();
        store
    }

    fn holding_quietly(store: &mut Store) {
        store.take_effects();
        holding(store, "s", vec![said("s", "a", 4)], None);
    }

    fn says(session: Option<&str>, text: &str) -> Prompt {
        Prompt {
            session: session.map(str::to_string),
            text: text.into(),
            ..Prompt::default()
        }
    }

    fn sent(store: &mut Store, cmd: &str) -> Vec<Asked> {
        Asked::all(store).into_iter().filter(|a| a.cmd == cmd).collect()
    }

    fn the(store: &mut Store, cmd: &str) -> Asked {
        let mut all = sent(store, cmd);
        assert_eq!(all.len(), 1, "one {cmd}");
        all.remove(0)
    }

    fn outcome(queued: Value) -> Value {
        json!({ "snapshot": null, "queued": queued, "issues": [] })
    }

    fn queued(id: &str, text: &str) -> Value {
        json!({ "id": id, "sessionId": "s", "text": text, "attachmentPaths": [] })
    }

    fn waiting(store: &Store) -> Vec<&str> {
        store
            .queued
            .get("s")
            .into_iter()
            .flatten()
            .map(|q| q.message.text.as_str())
            .collect()
    }

    fn given_back(store: &mut Store) -> Vec<(Option<String>, String)> {
        let effects = store.take_effects().into_iter();
        let back = effects.filter_map(|e| match e {
            Effect::GiveBack(b) => Some((b.to, b.prompt.text)),
            _ => None,
        });
        back.collect()
    }

    /// The errand just asked for.
    fn errand(store: &mut Store) -> Errand {
        let mut asked = store.take_effects().into_iter().filter_map(|e| match e {
            Effect::Errand(_, errand) => Some(errand),
            _ => None,
        });
        asked.next_back().expect("an errand")
    }

    fn ran(store: &mut Store, how: Result<Ran, Option<String>>) {
        store.ran(store.sends.errand, how);
    }

    fn prompt_event(id: &str, seq: u64, text: &str, queued: bool) -> Value {
        event_json(
            "s",
            id,
            seq,
            json!({ "type": "user_message", "text": text, "queued": queued }),
        )
    }

    #[test]
    fn a_prompt_is_drawn_at_enter_and_its_real_one_takes_the_row() {
        let mut store = open();
        store.send(says(Some("s"), "go"));
        assert!(store.busy("s") && store.chats["s"].waiting);
        let row = store.chats["s"].events[1].clone();
        assert!(crate::is_provisional(&row));
        assert_eq!(row.seq, 5);
        let send = the(&mut store, "send_msg");
        assert_eq!(send.args["sessionId"], "s");
        assert_eq!(send.args["isNewSession"], false);
        assert_eq!(send.args["cwd"], "/repo");
        store.event("agent_event", &prompt_event("real", 5, "go", false));
        assert_eq!(ids(&store, "s"), "a real");
        let chat = &store.chats["s"];
        assert_eq!(chat.row_id(&chat.events[1]), row.id, "the row does not remount");
        send.answers(&mut store, outcome(Value::Null));
        assert_eq!(ids(&store, "s"), "a real");
    }

    #[test]
    fn sends_to_one_session_go_one_at_a_time_in_the_order_they_were_typed() {
        let mut store = open();
        store.land_sessions(json!([
            session_json("s", "s", AT, Value::Null),
            session_json("b", "b", AT, Value::Null)
        ]));
        for (id, text) in [("s", "first"), ("s", "second"), ("s", "third"), ("b", "other")] {
            store.send(says(Some(id), text));
        }
        // `b` is not held here, so its last turn is read to tell this send from an older one.
        let mut out = Asked::all(&mut store);
        let read = out.pop().unwrap();
        assert_eq!((read.cmd, out.len()), ("get_session_by_id", 1));
        read.answers(&mut store, tail("b", vec![], None));
        assert_eq!(the(&mut store, "send_msg").args["prompt"], "other");
        let mut send = out.remove(0);
        for text in ["first", "second", "third"] {
            assert_eq!(send.args["prompt"], text);
            send.answers(&mut store, outcome(Value::Null));
            send = match text {
                "third" => break,
                _ => the(&mut store, "send_msg"),
            };
        }
        assert!(sent(&mut store, "send_msg").is_empty());
    }

    #[test]
    fn a_failed_send_gives_its_words_back_and_leaves_no_row() {
        let mut store = open();
        store.send(says(Some("s"), "go"));
        the(&mut store, "send_msg").fails(&mut store, "This task is settled.");
        assert_eq!(ids(&store, "s"), "a");
        assert!(!store.busy("s"));
        assert_eq!(store.error.as_deref(), Some("This task is settled."));
        assert_eq!(given_back(&mut store), [(Some("s".into()), "go".into())]);

        store.send(says(Some("s"), "again"));
        let send = the(&mut store, "send_msg");
        store.event(
            "session_status",
            &json!({ "sessionId": "s", "status": "in_progress", "modified": null }),
        );
        look(&mut store, None);
        send.fails(&mut store, "no");
        assert!(store.busy("s"), "a turn it did not start is still running");
        assert_eq!(store.error, None, "said only to a reader still there");
        let own = (Some("s".into()), "again".into());
        assert_eq!(given_back(&mut store), [own], "and waits in the chat it was typed in");
    }

    #[test]
    fn a_start_is_a_task_at_once_and_a_failed_one_is_none() {
        let mut store = open();
        look(&mut store, None);
        store.take_effects();
        store.send(Prompt {
            branch: Some("main".into()),
            ..says(None, "make it\nblue")
        });
        let id = store.selected().unwrap().to_string();
        let item = store.session(&id).unwrap();
        assert_eq!((item.title.as_str(), item.cwd.as_str()), ("make it blue", "/repo"));
        assert!(store.busy(&id) && store.loaded(&id));
        store.send(says(Some(&id), "and round"));
        let send = the(&mut store, "send_msg");
        assert_eq!(
            (&send.args["isNewSession"], &send.args["branch"]),
            (&json!(true), &json!("main"))
        );
        send.fails(&mut store, "no such branch");
        assert_eq!(store.selected(), None);
        assert!(!store.chats.contains_key(&id));
        let back = given_back(&mut store);
        assert_eq!(back[0], (None, "make it\nblue".into()));
        assert_eq!(back[1], (None, "and round".into()), "what waited on it goes behind");
        assert!(!store.sends.lines.contains_key(&id), "a retry is not told");
    }

    #[test]
    fn a_start_answers_with_its_real_entry() {
        let mut store = open();
        look(&mut store, None);
        store.take_effects();
        store.send(says(None, "go"));
        let id = store.selected().unwrap().to_string();
        let send = the(&mut store, "send_msg");
        let mut prompt = event_json(&id, "real", 0, json!({ "type": "user_message", "text": "go" }));
        store.event("agent_event", &prompt);
        let mut made = tail(&id, vec![prompt.take()], None);
        made["worktreeName"] = "calm-fox".into();
        send.answers(&mut store, json!({ "snapshot": made, "queued": null, "issues": [] }));
        assert_eq!(ids(&store, &id), "real");
        assert_eq!(
            store.listed_item(&id).unwrap().worktree_name.as_deref(),
            Some("calm-fox")
        );
        assert!(store.take_effects().iter().any(|e| matches!(e, Effect::Sent(_))));
    }

    #[test]
    fn with_nowhere_to_go_a_prompt_is_not_sent() {
        let mut store = Store::default();
        store.send(says(None, "go"));
        assert_eq!(store.error.as_deref(), Some("Attach a project first."));
        assert_eq!(given_back(&mut store), [(None, "go".into())]);
    }

    #[test]
    fn no_project_gets_a_folder_of_its_own_and_an_unheld_one_a_clone() {
        let mut store = open();
        look(&mut store, None);
        store.project = Some("/:no-project".into());
        store.take_effects();
        store.send(says(None, "go"));
        the(&mut store, "new_scratch_dir").answers(&mut store, "/h/scratch/2026-01-01-go-0a1b2c".into());
        let send = the(&mut store, "send_msg");
        assert_eq!(send.args["cwd"], "/h/scratch/2026-01-01-go-0a1b2c");

        look(&mut store, None);
        store.project = Some("/:attach/github.com/a/b".into());
        store.set_use_worktree(true);
        store.take_effects();
        store.send(Prompt {
            use_worktree: true,
            ..says(None, "go")
        });
        assert!(store.cloning.is_some());
        assert!(matches!(errand(&mut store), Errand::Reach { pick, .. } if pick == "/:attach/github.com/a/b"));
        ran(&mut store, Ok(Ran::Done));
        let made =
            json!([{ "path": "/src/b", "name": "b", "space": null, "remote": "github.com/A/b", "lastSelected": "" }]);
        the(&mut store, "clone_github_repo").answers(&mut store, made);
        assert_eq!(
            (store.cloning.as_ref(), store.project.as_deref()),
            (None, Some("/src/b"))
        );
        let mut calls = Asked::all(&mut store);
        let pick = calls.remove(0);
        assert_eq!(
            (pick.cmd, &pick.args["path"]),
            ("set_last_selected_project", &json!("/src/b"))
        );
        let send = calls.remove(0);
        assert_eq!(
            (&send.args["cwd"], &send.args["useWorktree"]),
            (&json!("/src/b"), &json!(true))
        );

        look(&mut store, None);
        store.project = Some("/:attach/github.com/a/b".into());
        store.take_effects();
        store.send(says(None, "more"));
        ran(&mut store, Ok(Ran::Done));
        the(&mut store, "clone_github_repo").fails(&mut store, "no disk");
        let said = store.take_effects();
        assert!(
            said.iter()
                .any(|e| matches!(e, Effect::NotPlaced(why) if why == "no disk"))
        );
        assert_eq!((store.cloning.as_ref(), store.error.as_ref()), (None, None));
    }

    #[test]
    fn a_task_on_a_machine_of_its_own_waits_for_it() {
        let own = |id: &str| Prompt {
            id: Some(id.into()),
            own_machine: true,
            base_ref: Some("next".into()),
            ..says(None, "go")
        };
        let mut store = open();
        look(&mut store, None);
        store.project = Some("/repo".into());
        store.send(own("new"));
        assert!(matches!(errand(&mut store), Errand::Place { project, .. } if project == "/repo"));
        assert_eq!(store.selected(), None, "no task to show yet");
        ran(
            &mut store,
            Ok(Ran::Placed {
                path: "dray://box/src/repo".into(),
                projects: Vec::new(),
            }),
        );
        assert_eq!(store.selected(), Some("new"));
        ran(&mut store, Ok(Ran::Uploaded(Vec::new())));
        let send = the(&mut store, "send_msg");
        assert_eq!(
            (&send.args["sessionId"], &send.args["cwd"]),
            (&json!("new"), &json!("/src/repo"))
        );
        assert_eq!(
            (&send.args["useWorktree"], &send.args["baseRef"]),
            (&json!(true), &Value::Null)
        );

        // Refused with a notice of its own, so no line says it too.
        look(&mut store, None);
        store.send(own("other"));
        store.take_effects();
        ran(&mut store, Err(None));
        assert_eq!(store.error, None);
        assert_eq!(given_back(&mut store), [(None, "go".into())]);
    }

    #[test]
    fn another_machine_wakes_and_takes_the_files_ahead_of_each_prompt() {
        let mut store = open();
        look(&mut store, None);
        store.sessions[0].cwd = "dray://box/repo".into();
        look(&mut store, Some("s"));
        store.take_effects();
        store.send(says(Some("s"), "one"));
        store.send(says(Some("s"), "two"));
        assert!(matches!(errand(&mut store), Errand::Wake { prompt, .. } if prompt.text == "one"));
        ran(&mut store, Ok(Ran::Uploaded(vec!["/there/a.png".into()])));
        let send = the(&mut store, "send_msg");
        assert_eq!(send.args["attachmentPaths"], json!(["/there/a.png"]));
        send.answers(&mut store, outcome(Value::Null));
        assert!(matches!(errand(&mut store), Errand::Wake { prompt, .. } if prompt.text == "two"));
        ran(&mut store, Err(Some("It would not wake.".into())));
        assert_eq!(store.error.as_deref(), Some("It would not wake."));
        assert_eq!(given_back(&mut store), [(Some("s".into()), "two".into())]);
    }

    /// Its draft goes back on the list whoever is looking.
    #[test]
    fn a_start_with_a_page_behind_it_reports_to_a_reader_who_left() {
        let mut store = open();
        look(&mut store, None);
        store.project = Some("/repo".into());
        store.send(Prompt {
            id: Some("new".into()),
            ..says(None, "go")
        });
        let send = the(&mut store, "send_msg");
        look(&mut store, Some("s"));
        store.take_effects();
        send.fails(&mut store, "no");
        assert_eq!((store.error.as_deref(), store.selected()), (None, Some("s")));
        assert_eq!(given_back(&mut store), [(None, "go".into())]);
    }

    #[test]
    fn a_task_moving_agent_moves_ahead_of_its_prompt_and_only_between_turns() {
        let mut store = open();
        store.set_harness(Harness::Codex);
        store.set_status("s", SessionStatus::InProgress);
        store.take_effects();
        store.send(says(Some("s"), "go"));
        assert!(
            store
                .error
                .as_ref()
                .unwrap()
                .starts_with("Wait for this turn to finish")
        );
        assert_eq!(given_back(&mut store).len(), 1);
        store.set_status("s", SessionStatus::Idle);
        store.send(says(Some("s"), "go"));
        let moves = the(&mut store, "switch_agent");
        assert_eq!(moves.args["harness"], "codex");
        moves.answers(&mut store, Value::Null);
        assert_eq!(the(&mut store, "send_msg").args["isNewSession"], false);
    }

    #[test]
    fn a_bot_changes_agent_by_starting_another_chat_in_its_folder() {
        let mut store = open();
        store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/repo", "created": AT }]));
        store.set_harness(Harness::Codex);
        store.take_effects();
        store.send(says(Some("s"), "go"));
        let send = the(&mut store, "send_msg");
        assert_eq!(
            (&send.args["isNewSession"], &send.args["cwd"]),
            (&json!(true), &json!("/repo"))
        );
        assert_ne!(store.selected(), Some("s"));
    }

    #[test]
    fn a_prompt_mid_turn_waits_in_the_queue_and_leaves_as_the_real_one_lands() {
        let mut store = open();
        store.set_status("s", SessionStatus::InProgress);
        store.send(says(Some("s"), "one"));
        the(&mut store, "send_msg").answers(&mut store, outcome(queued("q1", "one")));
        assert_eq!(
            (waiting(&store), ids(&store, "s")),
            (vec!["one"], "a".into()),
            "the queue draws it"
        );
        store.event(
            "queue_changed",
            &json!({ "sessionId": "s", "queued": [queued("q1", "one")] }),
        );
        // Drawn by its send's reply before the server has named it.
        store.queue_sent("s", serde_json::from_value(queued("q2", "two")).unwrap(), Vec::new());
        store.event("agent_event", &prompt_event("real", 5, "one", true));
        assert_eq!((waiting(&store), ids(&store, "s")), (vec!["two"], "a real".into()));
        store.event("agent_event", &prompt_event("early", 6, "one", true));
        assert_eq!(waiting(&store), ["two"], "a row not named yet still waits");
        store.queue_sent("s", serde_json::from_value(queued("q1", "one")).unwrap(), Vec::new());
        assert_eq!(waiting(&store), ["two"], "nor does a late reply bring one back");
        let relayed =
            json!({ "type": "user_message", "text": "x", "queued": true, "from": { "sessionId": "p", "title": "P" } });
        store.event(
            "queue_changed",
            &json!({ "sessionId": "s", "queued": [queued("q2", "two")] }),
        );
        store.event("agent_event", &event_json("s", "relay", 7, relayed));
        assert_eq!(waiting(&store), ["two"], "a relayed prompt had no row");
    }

    #[test]
    fn a_queue_typed_elsewhere_reads_its_own_files_and_a_drawn_row_keeps_its_own() {
        let mut store = open();
        let mut drawn = queued("q1", "mine");
        drawn["attachmentPaths"] = json!(["/srv/a.txt"]);
        let file = |path: &str| json!({ "path": path, "name": "a.txt", "mimeType": null, "size": 6, "isImage": false, "preview": null });
        let mine: Attachment = serde_json::from_value(file("/a.txt")).unwrap();
        store.queue_sent("s", serde_json::from_value(drawn.clone()).unwrap(), vec![mine]);
        store.take_effects();
        let mut theirs = queued("q2", "theirs");
        theirs["attachmentPaths"] = json!(["/srv/b.txt"]);
        store.event("queue_changed", &json!({ "sessionId": "s", "queued": [drawn, theirs] }));
        let read = the(&mut store, "read_attachments");
        assert_eq!(read.args["paths"], json!(["/srv/b.txt"]));
        read.answers(&mut store, json!([file("/srv/b.txt")]));
        let paths: Vec<_> = store.queued["s"]
            .iter()
            .map(|q| q.attachments[0].path.as_str())
            .collect();
        assert_eq!(paths, ["/a.txt", "/srv/b.txt"]);
    }

    #[test]
    fn a_later_queue_makes_an_earlier_ones_read_old_news() {
        let mut store = open();
        let mut with_file = queued("q1", "one");
        with_file["attachmentPaths"] = json!(["/b.txt"]);
        store.event("queue_changed", &json!({ "sessionId": "s", "queued": [with_file] }));
        let read = the(&mut store, "read_attachments");
        store.event("queue_changed", &json!({ "sessionId": "s", "queued": [] }));
        read.answers(&mut store, json!([]));
        assert!(waiting(&store).is_empty());
    }

    #[test]
    fn a_prompt_taken_back_comes_with_what_it_was_sent_with() {
        let mut store = open();
        store.event(
            "queue_changed",
            &json!({ "sessionId": "s", "queued": [queued("q1", "one"), queued("q2", "two")] }),
        );
        store.cancel_queued("s");
        let cancel = the(&mut store, "cancel_queued");
        store.event(
            "queue_changed",
            &json!({ "sessionId": "s", "queued": [queued("q1", "one")] }),
        );
        cancel.answers(&mut store, queued("q2", "two"));
        assert_eq!(waiting(&store), ["one"]);
        assert_eq!(given_back(&mut store), [(Some("s".into()), "two".into())]);
        store.cancel_queued("s");
        the(&mut store, "cancel_queued").answers(&mut store, Value::Null);
        assert!(
            waiting(&store).is_empty(),
            "the server holds none, so Esc would do nothing on it"
        );
    }

    #[test]
    fn the_same_words_after_a_lost_answer_ask_whether_they_landed() {
        let mut store = open();
        store.send(says(Some("s"), "go"));
        the(&mut store, "send_msg").fails(&mut store, LOST);
        store.take_effects();
        store.send(says(Some("s"), "go"));
        let read = the(&mut store, "get_session_by_id");
        read.answers(
            &mut store,
            tail("s", vec![said("s", "a", 4), prompt_event("p", 5, "go", false)], None),
        );
        assert!(sent(&mut store, "send_msg").is_empty(), "it landed the first time");
        assert_eq!(ids(&store, "s"), "a");

        store.send(says(Some("s"), "go"));
        the(&mut store, "send_msg").fails(&mut store, LOST);
        store.take_effects();
        store.send(says(Some("s"), "go"));
        let empty = || tail("s", vec![said("s", "a", 4)], None);
        the(&mut store, "get_session_by_id").answers(&mut store, empty());
        assert!(!store.effects.is_empty(), "it may still be landing");
        store.now += 10_000;
        Asked::tick(&mut store);
        the(&mut store, "get_session_by_id").answers(&mut store, empty());
        the(&mut store, "send_msg");
    }

    #[test]
    fn a_lost_send_behind_many_turns_is_looked_for_in_the_whole_log() {
        let mut store = open();
        store.send(says(Some("s"), "go"));
        the(&mut store, "send_msg").fails(&mut store, LOST);
        store.take_effects();
        store.send(says(Some("s"), "go"));
        let page = tail("s", vec![said("s", "z", 90)], Some(80));
        the(&mut store, "get_session_by_id").answers(&mut store, page);
        let whole = the(&mut store, "get_session_by_id");
        assert_eq!(whole.args, json!({ "sessionId": "s" }));
        let landed = prompt_event("p", 5, "go", false);
        whole.answers(
            &mut store,
            tail("s", vec![said("s", "a", 4), landed, said("s", "z", 90)], None),
        );
        assert!(sent(&mut store, "send_msg").is_empty());
    }

    #[test]
    fn a_follow_up_that_landed_goes_out_no_second_time_under_newer_words() {
        let mut store = open();
        store.send(says(Some("s"), "go on"));
        the(&mut store, "send_msg").fails(&mut store, LOST);
        store.take_effects();
        // The box put it under what was typed since, and the reader sends that.
        store.send(says(Some("s"), "typed since\ngo on"));
        let log = || {
            let landed = prompt_event("p", 5, "go on", false);
            tail("s", vec![said("s", "a", 4), landed], None)
        };
        the(&mut store, "get_session_by_id").answers(&mut store, log());
        let send = the(&mut store, "send_msg");
        assert_eq!(send.args["prompt"], "typed since");
        assert!(matches!(
            &store.chats["s"].events.last().unwrap().payload,
            P::UserMessage { text, .. } if text == "typed since"
        ));

        // Lost as well: only its own words are asked after, and come back.
        send.fails(&mut store, LOST);
        assert_eq!(given_back(&mut store), [(Some("s".into()), "typed since".into())]);
        store.send(says(Some("s"), "typed since"));
        store.now += 10_000;
        the(&mut store, "get_session_by_id").answers(&mut store, log());
        assert_eq!(the(&mut store, "send_msg").args["prompt"], "typed since");
    }

    #[test]
    fn one_that_landed_is_not_sent_to_another_agent_either() {
        let mut store = open();
        store.send(says(Some("s"), "go on"));
        the(&mut store, "send_msg").fails(&mut store, LOST);
        store.set_harness(Harness::Codex);
        store.take_effects();
        store.send(says(Some("s"), "go on"));
        let landed = prompt_event("p", 5, "go on", false);
        the(&mut store, "get_session_by_id").answers(&mut store, tail("s", vec![said("s", "a", 4), landed], None));
        assert!(
            Asked::all(&mut store)
                .iter()
                .all(|a| a.cmd != "send_msg" && a.cmd != "switch_agent")
        );
    }

    /// A bot's chat `s`, whose words were lost before the reader picked another agent.
    fn bot_moving() -> Store {
        let mut store = open();
        store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/repo", "created": AT }]));
        store.send(says(Some("s"), "go on"));
        the(&mut store, "send_msg").fails(&mut store, LOST);
        store.set_harness(Harness::Codex);
        store.take_effects();
        store.send(says(Some("s"), "go on"));
        store
    }

    #[test]
    fn a_bots_words_that_landed_start_no_chat_on_another_agent() {
        let mut store = bot_moving();
        let read = the(&mut store, "get_session_by_id");
        assert_eq!(read.args["sessionId"], "s", "the chat it moves from");
        let landed = prompt_event("p", 5, "go on", false);
        read.answers(&mut store, tail("s", vec![said("s", "a", 4), landed], None));
        let effects = store.take_effects();
        assert!(effects.iter().any(|e| matches!(e, Effect::Sent(_))), "the box lets go");
        assert_eq!(store.selected(), Some("s"));
    }

    #[test]
    fn a_bots_words_that_cannot_be_asked_after_go_back_to_its_own_chat() {
        let mut store = bot_moving();
        let read = the(&mut store, "get_session_by_id");
        look(&mut store, None);
        store.take_effects();
        read.fails(&mut store, "no such file");
        assert_eq!(given_back(&mut store), [(Some("s".into()), "go on".into())]);
        store.send(says(Some("s"), "go on"));
        assert_eq!(
            the(&mut store, "get_session_by_id").args["sessionId"],
            "s",
            "still unsure"
        );
    }

    #[test]
    fn a_buttons_prompt_that_fails_says_it_was_not_typed() {
        let mut store = open();
        store.send(Prompt {
            pressed: true,
            ..says(Some("s"), "Commit your changes")
        });
        the(&mut store, "send_msg").fails(&mut store, "no");
        assert_eq!(store.error.as_deref(), Some("no"));
        let back = |e: &Effect| matches!(e, Effect::GiveBack(b) if b.prompt.pressed);
        assert!(store.take_effects().iter().any(back));
    }

    #[test]
    fn a_lost_start_opens_the_task_it_made() {
        let mut store = open();
        look(&mut store, None);
        store.take_effects();
        store.send(says(None, "go"));
        let send = the(&mut store, "send_msg");
        let id = send.args["sessionId"].as_str().unwrap().to_string();
        send.fails(&mut store, LOST);
        store.take_effects();
        store.send(says(None, "go"));
        let read = the(&mut store, "get_session_by_id");
        assert_eq!(read.args["sessionId"], id);
        let prompt = event_json(&id, "p", 0, json!({ "type": "user_message", "text": "go" }));
        read.answers(&mut store, tail(&id, vec![prompt], None));
        assert_eq!(store.selected(), Some(&*id));
        assert!(sent(&mut store, "send_msg").is_empty());
    }

    #[test]
    fn a_send_carries_its_picks_and_another_clients_model_stands() {
        let mut store = open();
        store.set_model(ModelId::new("opus"), None);
        store.set_permission_mode(ApprovalPolicy::Plan);
        store.take_effects();
        store.send(says(Some("s"), "go"));
        let send = the(&mut store, "send_msg");
        assert_eq!(
            (&send.args["model"], &send.args["permissionMode"]),
            (&json!("opus"), &json!("plan"))
        );
        send.answers(&mut store, outcome(Value::Null));
        assert_eq!(store.session("s").unwrap().model.as_str(), "opus");
        store.send(says(Some("s"), "more"));
        let send = the(&mut store, "send_msg");
        store.event(
            "session_model_changed",
            &session_json("s", "s", AT, json!({ "model": "haiku" })),
        );
        store.event(
            "session_changed",
            &session_json("s", "s", AT, json!({ "model": "haiku" })),
        );
        send.answers(&mut store, outcome(Value::Null));
        assert_eq!(store.session("s").unwrap().model.as_str(), "haiku");
    }

    #[test]
    fn a_fork_opens_and_a_delete_goes_back_to_the_new_task() {
        let mut store = open();
        store.fork("s", true);
        let fork = the(&mut store, "fork_session");
        let id = fork.args["forkId"].as_str().unwrap().to_string();
        fork.answers(&mut store, tail(&id, vec![said(&id, "a", 1)], None));
        assert_eq!(store.selected(), Some(&*id));
        store.take_effects();
        store.event("session_deleted", &json!({ "sessionId": id }));
        assert_eq!(store.selected(), None);
        assert!(store.take_effects().iter().any(|e| matches!(e, Effect::Select(None))));
        store.event("agent_event", &said(&id, "b", 2));
        store.event(
            "session_status",
            &json!({ "sessionId": id, "status": "completed", "modified": null }),
        );
        assert!(store.take_effects().iter().all(|e| !matches!(e, Effect::Call { .. })));
    }

    #[test]
    fn a_turn_that_ended_during_a_drop_takes_its_working_row_with_it() {
        let mut store = open();
        store.send(says(Some("s"), "go"));
        assert!(store.chats["s"].waiting);
        store.event("live_state", &json!({}));
        let list = json!([session_json("s", "s", AT, json!({ "status": "completed" }))]);
        the(&mut store, "list_session_index_items").answers(&mut store, list);
        assert!(!store.chats["s"].waiting && !store.busy("s"));
    }

    #[test]
    fn a_failed_send_leaves_a_turn_the_list_says_is_running() {
        for (listed, busy) in [("in_progress", true), ("idle", false)] {
            let mut store = open();
            store.land_sessions(json!([session_json("s", "s", AT, json!({ "status": listed }))]));
            store.take_effects();
            store.send(says(Some("s"), "go"));
            the(&mut store, "send_msg").fails(&mut store, "no");
            assert_eq!(store.busy("s"), busy, "{listed}");
        }
    }

    #[test]
    fn a_folder_that_could_not_be_made_is_said_to_a_reader_who_moved_on() {
        let mut store = open();
        look(&mut store, None);
        store.project = Some("/:no-project".into());
        store.take_effects();
        store.send(says(None, "go"));
        let folder = the(&mut store, "new_scratch_dir");
        look(&mut store, Some("s"));
        folder.fails(&mut store, "unknown command: new_scratch_dir");
        assert_eq!(
            store.error.as_deref(),
            Some("Update this server to start a task with no project.")
        );
        assert_eq!(given_back(&mut store), [(None, "go".into())]);
    }
}
