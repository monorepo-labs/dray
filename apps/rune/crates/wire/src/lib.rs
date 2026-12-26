//! The app's half of the serve wire (SERVE-PLAN.md): calls out, events in.
//!
//! The app is a client and owns no server. It attaches to the one whose
//! `serve-port` and `serve-token` sit in `DRAY_HOME`, and keeps trying while
//! there is none. A snapshot runs on [`Wire::fixture`] instead, which answers
//! from JSON and opens no socket.
//!
//! Everything goes through one door, [`Wire::call_to`], which finds the server
//! a call is for. Only This Mac's is connected here; the others are whoever
//! gives [`Wire::reach`] a way to them.

mod call;
mod files;
mod live;
mod net;
pub use net::unreached;
mod paths;
pub mod resync;
mod route;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use serde_json::Value;

use call::Slot;
use live::{Host, Live};
use route::{Sessions, on_this_mac, qualify_answer, qualify_as, qualify_event, unwrap_args};

pub use call::{CANCELLED, Cancel, cancellable};
pub use dray_core::network;
pub use files::{Address, Ask, Fetched, Span};
pub use paths::{LOCAL, display_path, qualify, server_of_path, split_path};
pub use route::APP_COMMANDS;

/// What the connections tell the UI.
#[derive(Debug)]
pub enum Signal {
    /// This Mac's server is there.
    Up,
    /// It is not. The reason, for a reader.
    Down(String),
    Event(Event),
}

/// Something a server said, with its paths as this app knows them.
#[derive(Clone, Debug)]
pub struct Event {
    /// The server that said it.
    pub server: String,
    pub name: String,
    pub payload: Value,
}

/// `ok`, or `err` as the server gave it: a string, or `{message, code, …}`.
pub type Reply = Result<Value, Value>;

/// Where a reply goes. Called once, on any thread.
pub type Done = Box<dyn FnOnce(Reply) + Send>;

/// Answers one call in a snapshot.
pub type Answer = Arc<dyn Fn(&Value) -> Reply + Send + Sync>;

pub(crate) type OnSignal = Arc<dyn Fn(Signal) + Send + Sync>;

type AppAnswer = Arc<dyn Fn(Value, Done) + Send + Sync>;
type OnFailure = Box<dyn Fn(&str, &Value, &str, &Value) + Send + Sync>;

/// The connections to every other machine's server.
pub trait Remotes: Send + Sync {
    /// Sends one call, whose `ticket` names it for [`Remotes::cancel`]. Its
    /// paths are already as `server` spells them; its answer's stay so.
    fn call(&self, server: &str, ticket: u64, cmd: &str, args: Value, done: Done);
    /// Tells `server` to stop. The caller has been answered.
    fn cancel(&self, server: &str, ticket: u64);
    /// Where `server` answers HTTP, or why it does not.
    fn address(&self, server: &str) -> Result<Address, String>;
}

/// The app's one door to every server. Cheap to clone.
#[derive(Clone)]
pub struct Wire(Arc<Inner>);

struct Inner {
    line: Line,
    sessions: Sessions,
    files: files::Files,
    remotes: OnceLock<Arc<dyn Remotes>>,
    tickets: AtomicU64,
    app: RwLock<HashMap<String, AppAnswer>>,
    on_failure: OnceLock<OnFailure>,
}

enum Line {
    Live(Live, OnSignal),
    Fixture(HashMap<String, Answer>, AtomicBool),
}

impl Wire {
    /// Starts the connection loop on a thread of its own. What This Mac's server
    /// says reaches `on_signal` there, in order, before any reply sent after.
    /// The network's news, an upload's progress and [`Wire::deliver`] come from
    /// threads of their own.
    pub fn attach(on_signal: impl Fn(Signal) + Send + Sync + 'static) -> Wire {
        Wire::attach_to(None, on_signal)
    }

    /// [`Wire::attach`], to the server in `home` rather than in `DRAY_HOME`.
    pub fn attach_to(home: Option<PathBuf>, on_signal: impl Fn(Signal) + Send + Sync + 'static) -> Wire {
        let on_signal: OnSignal = Arc::new(on_signal);
        Wire::over(Line::Live(Live::start(home, on_signal.clone()), on_signal))
    }

    /// A wire with no server behind it. A command it has no answer for fails,
    /// naming itself, so a scene that forgot one says which.
    pub fn fixture(answers: HashMap<String, Answer>) -> Wire {
        Wire::over(Line::Fixture(answers, AtomicBool::new(false)))
    }

    fn over(line: Line) -> Wire {
        Wire(Arc::new(Inner {
            line,
            sessions: Sessions::default(),
            files: files::Files::default(),
            remotes: OnceLock::new(),
            tickets: AtomicU64::new(1),
            app: RwLock::default(),
            on_failure: OnceLock::new(),
        }))
    }

    /// Sends `cmd` with camelCase `args`, as `invoke` does in the React app,
    /// and hands `done` the reply: on some other thread, or before this returns
    /// where nothing had to be asked.
    pub fn call(&self, cmd: &str, args: Value, done: impl FnOnce(Reply) + Send + 'static) {
        self.call_to(None, cmd, args, done);
    }

    /// [`Wire::call`], to `server` where given, else to the server a qualified
    /// argument names, else to the session's, else This Mac's. What it returns
    /// drops the call.
    pub fn call_to(
        &self,
        server: Option<&str>,
        cmd: &str,
        mut args: Value,
        done: impl FnOnce(Reply) + Send + 'static,
    ) -> Cancel {
        let named = match unwrap_args(&mut args) {
            Ok(named) => named,
            Err(e) => {
                done(Err(e.into()));
                return Cancel::new(Slot::new(|_| {}), None);
            }
        };
        let session = args["sessionId"].as_str().filter(|id| !id.is_empty());
        // A new session's first send routes by its cwd; this is where its id
        // learns its server.
        if let (Some(id), Some(named)) = (session, &named) {
            self.0.sessions.note(id, named);
        }
        let target = match (server, named) {
            (Some(server), _) => server.to_string(),
            (None, Some(named)) => named,
            (None, None) if on_this_mac(cmd) => LOCAL.into(),
            (None, None) => session.map_or(LOCAL.into(), |id| self.0.sessions.server_of(id)),
        };

        let slot = {
            let (wire, cmd, target) = (Arc::downgrade(&self.0), cmd.to_string(), target.clone());
            // Kept only for a report that somebody reads.
            let asked = self.0.on_failure.get().map(|_| args.clone());
            Slot::new(move |mut reply| {
                if let Some(wire) = wire.upgrade() {
                    match (&mut reply, wire.on_failure.get(), &asked) {
                        (Ok(answer), ..) => qualify_answer(&cmd, answer, &target, &wire.sessions),
                        (Err(e), Some(report), Some(asked)) => report(&cmd, asked, &target, e),
                        _ => {}
                    }
                }
                done(reply);
            })
        };
        let stop = self.send(&target, cmd, args, &slot);
        Cancel::new(slot, stop)
    }

    /// Puts a routed call on its way, and answers what stops it.
    fn send(&self, target: &str, cmd: &str, args: Value, slot: &Slot) -> Option<Box<dyn FnOnce() + Send>> {
        let answer = |slot: Slot| -> Done { Box::new(move |reply| slot.answer(reply)) };
        if target != LOCAL {
            let Some(remotes) = self.0.remotes.get() else {
                slot.answer(Err(format!("no server named {target}").into()));
                return None;
            };
            let ticket = self.0.tickets.fetch_add(1, Ordering::Relaxed);
            remotes.call(target, ticket, cmd, args, answer(slot.clone()));
            let (remotes, target) = (remotes.clone(), target.to_string());
            return Some(Box::new(move || remotes.cancel(&target, ticket)));
        }
        let app = self.0.app.read().unwrap().get(cmd).cloned();
        if let Some(app) = app {
            app(args, answer(slot.clone()));
            return None;
        }
        match &self.0.line {
            Line::Fixture(answers, _) => {
                slot.answer(match answers.get(cmd) {
                    Some(answer) => answer(&args),
                    None if cmd == "network_offline" => Ok(self.offline().into()),
                    None => Err(format!("no fixture for `{cmd}`").into()),
                });
                None
            }
            Line::Live(..) if self.answered_here(cmd, &args, slot) => None,
            Line::Live(live, _) => {
                let ticket = live.call(cmd, args, slot.clone());
                let wire = Arc::downgrade(&self.0);
                Some(Box::new(move || {
                    if let Some(Line::Live(live, _)) = wire.upgrade().as_deref().map(|w| &w.line) {
                        live.cancel(ticket);
                    }
                }))
            }
        }
    }

    /// The app commands that are the wire's own.
    fn answered_here(&self, cmd: &str, args: &Value, slot: &Slot) -> bool {
        let slot = slot.clone();
        match cmd {
            "network_offline" => slot.answer(Ok(self.offline().into())),
            "network_hint" => {
                let online = net::hinted(args);
                self.spawn(async move {
                    network::network_hint(online).await;
                    slot.answer(Ok(Value::Null));
                });
            }
            "upload_attachment" => {
                let text = |key: &str| args[key].as_str().unwrap_or_default().to_string();
                self.upload(&text("server"), &text("path"), &text("id"), move |landed| {
                    slot.answer(landed.map(Value::from).map_err(Value::from));
                });
            }
            _ => return false,
        }
        true
    }

    /// Runs `work` beside the connection. A snapshot runs it here, to its end.
    fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        match &self.0.line {
            Line::Live(live, _) => drop(live.runtime().spawn(work)),
            Line::Fixture(..) => tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("could not start a runtime")
                .block_on(work),
        }
    }

    /// Answers app command `cmd` here rather than on the server, for the part
    /// that owns it. See [`APP_COMMANDS`].
    pub fn answer(&self, cmd: &str, answer: impl Fn(Value, Done) + Send + Sync + 'static) {
        debug_assert!(APP_COMMANDS.contains(&cmd), "`{cmd}` is the server's to answer");
        self.0.app.write().unwrap().insert(cmd.into(), Arc::new(answer));
    }

    /// Answers what the server asks of the app: a `dray browser` step, a
    /// session to show. The newest app to offer is the one asked, so this
    /// takes over from another Dray open on the same server. `browser` says
    /// browser steps run here. Said before the first connect it goes in that
    /// hello; later, it waits for a moment with no call out to say hello again.
    /// Said again, it changes who answers and not what was offered.
    pub fn host(&self, browser: bool, answer: impl Fn(&str, Value, Done) + Send + Sync + 'static) {
        if let Line::Live(live, _) = &self.0.line {
            let answer = Arc::new(answer);
            live.host(Host { browser, answer });
        }
    }

    /// Gives the wire its way to other machines. Once, before any call to one.
    pub fn reach(&self, remotes: Arc<dyn Remotes>) {
        if self.0.remotes.set(remotes).is_err() {
            log::warn!("the wire already reaches other machines");
        }
    }

    /// Whether [`Wire::reach`] has been told how.
    pub fn reaches_others(&self) -> bool {
        self.0.remotes.get().is_some()
    }

    /// Tells the app of another machine's event, its paths qualified and its
    /// session noted. In the order they came: this runs `on_signal` here.
    pub fn deliver(&self, server: &str, name: &str, mut payload: Value) {
        qualify_event(name, &mut payload, server, &self.0.sessions);
        if let Line::Live(_, on_signal) = &self.0.line {
            on_signal(Signal::Event(Event {
                server: server.into(),
                name: name.into(),
                payload,
            }));
        }
    }

    /// Hears every call that fails: the command, its arguments, the server and
    /// the error, [`CANCELLED`] included. Once, for the failure reports.
    pub fn on_failure(&self, report: impl Fn(&str, &Value, &str, &Value) + Send + Sync + 'static) {
        if self.0.on_failure.set(Box::new(report)).is_err() {
            log::warn!("failed calls are already reported");
        }
    }

    /// Records that `server` holds `session`. Say it only where that server
    /// itself named the session; This Mac saying so clears an older note.
    pub fn note_session(&self, session: &str, server: &str) {
        self.0.sessions.note(session, server);
    }

    /// Which server `session` is on, This Mac's where none has said.
    pub fn server_of_session(&self, session: &str) -> String {
        self.0.sessions.server_of(session)
    }

    /// Moves when a session learns its server, which a new one does at its first send.
    pub fn sessions_version(&self) -> u64 {
        self.0.sessions.version()
    }

    /// Qualifies a server's own answer held outside a call, a saved list say,
    /// and notes the sessions in it.
    pub fn qualify_record(&self, record: &mut Value, server: &str) {
        qualify_as(record, server, Some(&self.0.sessions));
    }

    /// Reads a file, whole or one span of it, from the server its path names.
    /// That server, This Mac's too, gives attachments, recordings and a video
    /// `read_file` opened, and refuses the rest: a picture elsewhere is read
    /// with `read_file`, which caps it. A snapshot has no server, so a plain
    /// path is read off the disk.
    pub fn file(&self, path: &str, ask: Option<Ask>, done: impl FnOnce(Result<Fetched, String>) + Send + 'static) {
        let read = self.read(path, ask);
        self.spawn(async move { done(read.await) });
    }

    /// [`Wire::file`], waited for, and stopped once `wanted` says no. Never on
    /// the UI's thread.
    pub fn file_now(
        &self,
        path: &str,
        ask: Option<Ask>,
        wanted: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Result<Fetched, String> {
        let (send, answer) = std::sync::mpsc::channel();
        let read = self.read(path, ask);
        self.spawn(async move {
            let unwanted = async {
                while wanted() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            };
            let file = tokio::select! {
                file = read => file,
                () = unwanted => Err("given up".into()),
            };
            let _ = send.send(file);
        });
        answer.recv().unwrap_or_else(|_| Err("the read was dropped".into()))
    }

    fn read(&self, path: &str, ask: Option<Ask>) -> impl Future<Output = Result<Fetched, String>> + Send + 'static {
        let (server, path) = split_path(path);
        let here = server == LOCAL && matches!(self.0.line, Line::Fixture(..));
        let (at, wire, key) = (self.address(server), self.clone(), (server.into(), String::from(path)));
        async move {
            match here {
                true => files::read_disk(Path::new(&key.1), ask).await,
                false => wire.0.files.read(&at, key, ask).await,
            }
        }
    }

    /// Where another machine's file is read over the web, and the
    /// `Authorization` it wants, for a player that does its own reading.
    pub fn file_at(&self, path: &str) -> Result<(String, String), String> {
        let (server, path) = split_path(path);
        self.address(server)?.file(path)
    }

    /// Copies a file on this Mac to `server` and answers where it landed
    /// there. `id` names it in the `upload_progress` events on the way.
    pub fn upload(
        &self,
        server: &str,
        path: &str,
        id: &str,
        done: impl FnOnce(Result<String, String>) + Send + 'static,
    ) {
        let on_signal = match &self.0.line {
            Line::Live(_, on_signal) => on_signal.clone(),
            Line::Fixture(..) => Arc::new(|_| {}),
        };
        let (at, path, id) = (self.address(server), path.to_string(), id.to_string());
        self.spawn(async move { done(files::upload(at, path, id, on_signal).await) });
    }

    fn address(&self, server: &str) -> Result<Address, String> {
        match (&self.0.line, self.0.remotes.get()) {
            (Line::Live(live, _), _) if server == LOCAL => live.address(),
            (_, Some(remotes)) if server != LOCAL => remotes.address(server),
            _ => Err("no such server".into()),
        }
    }

    /// Whether this machine is offline, as last probed. `network_changed` says
    /// when it moves.
    pub fn offline(&self) -> bool {
        match &self.0.line {
            Line::Live(..) => network::offline(),
            Line::Fixture(_, offline) => offline.load(Ordering::Relaxed),
        }
    }

    /// Puts a snapshot offline, or back.
    pub fn set_offline(&self, now: bool) {
        if let Line::Fixture(_, offline) = &self.0.line {
            offline.store(now, Ordering::Relaxed);
        }
    }

    /// Whether `message` is a failure being offline explains, which the
    /// offline line already says and an error banner would only repeat.
    pub fn offline_failure(&self, message: &str) -> bool {
        net::explained(self.offline(), message)
    }
}

/// Qualifies a record's paths and notes nothing, for a row drawn under a server
/// that did not send it: a bot's card naming a task on another machine.
pub fn qualify_paths(record: &mut Value, server: &str) {
    qualify_as(record, server, None);
}

/// The sentence in an error reply, whichever of its two shapes it came in.
pub fn error_text(err: &Value) -> String {
    err.as_str()
        .or_else(|| err["message"].as_str())
        .map_or_else(|| err.to_string(), str::to_string)
}

#[cfg(test)]
mod tests;
