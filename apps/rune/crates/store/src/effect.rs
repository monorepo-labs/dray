//! What the store asks of the app. It makes no call and keeps no clock of its
//! own: a handler changes it, then the app carries out what it asked for.

use std::time::Duration;

use dray_core::attachments::Attachment;
use dray_core::events::ReplyRef;
use serde_json::{Value, json};

use crate::Store;
use crate::servers::ServerId;

/// A server's answer, a failure as its sentence.
pub type Reply = Result<Value, String>;

pub(crate) type Land = Box<dyn FnOnce(&mut Store, Reply) + Send>;
type Tick = Box<dyn FnOnce(&mut Store) + Send>;

/// Hears once whether an action landed, after everything it led to has.
pub type Then = Box<dyn FnOnce(&mut Store, bool) + Send>;

/// For an action nobody waits on.
pub fn nobody() -> Then {
    Box::new(|_, _| {})
}

/// One thing for the app to do.
pub enum Effect {
    /// A read is in the store, or failed: the parts may look again.
    Landed(crate::Read),
    /// Ask `server`, and hand the store its answer.
    Call {
        server: ServerId,
        cmd: &'static str,
        args: Value,
        /// Names it to [`Effect::Cancel`].
        ticket: Option<u64>,
        land: Land,
    },
    /// Nobody waits on this call any more, so the rest of it need not come.
    Cancel(u64),
    /// Come back to the store after a while.
    Later(Duration, Tick),
    /// Put this session on screen, or the new-task composer for `None`.
    Select(Option<String>),
    /// Keep a value between launches, under React's `localStorage` key.
    Remember(&'static str, Value),
    /// A send that failed: its words go back where they were typed.
    GiveBack(GiveBack),
    /// A send its server took, for whoever kept a draft of it.
    Sent(Prompt),
    /// Whether the action the app follows under this number landed.
    Done(u64, bool),
    /// A worktree the reader was told is gone is not.
    CleanupFailed {
        session: String,
        title: String,
        why: String,
    },
}

/// What a composer sends.
#[derive(Clone, Debug, Default)]
pub struct Prompt {
    /// `None` starts a task in the store's own `project`.
    pub session: Option<String>,
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub reply_to: Option<ReplyRef>,
    /// The checkout's branch, recorded and not acted on.
    pub branch: Option<String>,
    pub use_worktree: bool,
    /// Where the worktree starts: a draft's own base, or the picker's branch.
    pub base_ref: Option<String>,
    /// The saved draft this starts.
    pub draft: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GiveBack {
    pub prompt: Prompt,
    /// The composer it goes to: a session's, or the new task's.
    pub to: Option<String>,
    /// Under what is there already. Otherwise only an empty composer takes it.
    pub append: bool,
}

/// By what was sent, an attachment being the file it came from.
impl PartialEq for Prompt {
    fn eq(&self, other: &Prompt) -> bool {
        fn parts(p: &Prompt) -> impl PartialEq + '_ {
            let files: Vec<&str> = p.attachments.iter().map(|a| a.path.as_str()).collect();
            let start = (&p.branch, p.use_worktree, &p.base_ref, &p.draft);
            (&p.session, &p.text, files, &p.reply_to, start)
        }
        parts(self) == parts(other)
    }
}

impl Store {
    /// What was asked for since the last time, oldest first.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// Whether anything asked for still waits to be carried out.
    pub fn wants(&self) -> bool {
        !self.effects.is_empty()
    }

    /// What tells the app how the action it follows under `ticket` went.
    pub fn followed(ticket: u64) -> Then {
        Box::new(move |store, went| store.ask(Effect::Done(ticket, went)))
    }

    pub(crate) fn ask(&mut self, effect: Effect) {
        self.effects.push(effect);
    }

    /// Asks the server a session lives on.
    pub(crate) fn call(
        &mut self,
        session: &str,
        cmd: &'static str,
        args: Value,
        land: impl FnOnce(&mut Store, Reply) + Send + 'static,
    ) {
        let server = self.servers.of(session).to_string();
        self.call_server(server, cmd, args, land);
    }

    pub(crate) fn call_server(
        &mut self,
        server: ServerId,
        cmd: &'static str,
        args: Value,
        land: impl FnOnce(&mut Store, Reply) + Send + 'static,
    ) {
        self.ask(Effect::Call {
            server,
            cmd,
            args,
            ticket: None,
            land: Box::new(land),
        });
    }

    /// [`Store::call_server`] for a transcript, which can be dropped by `ticket`.
    pub(crate) fn read_tail(
        &mut self,
        server: ServerId,
        ticket: u64,
        args: Value,
        land: impl FnOnce(&mut Store, Reply) + Send + 'static,
    ) {
        self.ask(Effect::Call {
            server,
            cmd: "get_session_by_id",
            args,
            ticket: Some(ticket),
            land: Box::new(land),
        });
    }

    pub(crate) fn later(&mut self, ms: u64, tick: impl FnOnce(&mut Store) + Send + 'static) {
        self.ask(Effect::Later(Duration::from_millis(ms), Box::new(tick)));
    }

    /// Asks for something the reader is waiting on. A failure is said over the
    /// composer, unless they have moved on.
    pub(crate) fn act(
        &mut self,
        session: &str,
        cmd: &'static str,
        args: Value,
        land: impl FnOnce(&mut Store, Value) + Send + 'static,
    ) {
        let here = self.moves;
        self.call(session, cmd, args, move |store, reply| match reply {
            Ok(value) => land(store, value),
            Err(e) => store.fail(here, e),
        });
    }

    /// Says a failure over the composer, unless the reader has moved since `here`.
    pub(crate) fn fail(&mut self, here: u64, why: impl Into<String>) {
        if here == self.moves {
            self.say(why);
        }
    }

    /// Says a failure over the composer wherever the reader is now. One that
    /// being offline explains is left to the offline line.
    pub fn say(&mut self, why: impl Into<String>) {
        let why = why.into();
        if !self.no_network || !crate::lost::offline_explains(&why) {
            self.error = Some(why);
        }
    }

    /// Whether this machine has a network, as its probe last found.
    pub(crate) fn set_offline(&mut self, offline: bool) {
        self.no_network = offline;
        if offline && self.error.as_deref().is_some_and(crate::lost::offline_explains) {
            self.error = None;
        }
    }

    /// Asks the agent to stop its turn. Its own end says when it has.
    pub fn interrupt(&mut self, session: &str) {
        self.act(session, "interrupt_session", json!({ "sessionId": session }), |_, _| {});
    }

    /// Stops one background task. The harness reports what is left itself.
    pub fn stop_task(&mut self, session: &str, task: &str) {
        let args = json!({ "sessionId": session, "taskId": task });
        self.act(session, "stop_task", args, |_, _| {});
    }

    /// Answers a permission card, which closes on the event that comes back.
    pub fn respond_permission(&mut self, session: &str, request: &str, option: &str) {
        let args = json!({ "sessionId": session, "requestId": request, "optionId": option });
        self.act(session, "respond_permission", args, |_, _| {});
    }

    /// Answers a question card. `answers` is keyed by each question's own text.
    pub fn answer_questions(&mut self, session: &str, request: &str, answers: Value) {
        let args = json!({ "sessionId": session, "requestId": request, "answers": answers });
        self.act(session, "answer_questions", args, |_, _| {});
    }

    /// Takes an issue off a session, by the tracker's own id.
    pub fn unlink_issue(&mut self, session: &str, key: &str) {
        let id = session.to_string();
        let args = json!({ "sessionId": session, "key": key });
        self.act(session, "unlink_issue", args, move |store, issues| {
            store.issues_changed(&id, issues);
        });
    }

    /// Forks a session and opens the fork. The app names it, as it names every
    /// session it makes.
    pub fn fork(&mut self, session: &str, worktree: bool) {
        let fork = uuid::Uuid::new_v4().to_string();
        let args = json!({ "sessionId": session, "forkId": fork, "worktree": worktree });
        self.act(session, "fork_session", args, |store, made| {
            store.error = None;
            store.forked(made);
        });
    }
}
