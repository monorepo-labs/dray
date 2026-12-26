//! Carries out what the store asks for. It does no I/O of its own, so each
//! change to it ends here: calls made, replies handed back, and what the reader
//! should hear passed to the parts.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rune::{Tx, WakeKey};
use serde_json::{Value, json};
use ui_store::servers::LOCAL;
use ui_store::{Effect, Looking, Read, Store, Then, time};
use ui_wire::{Cancel, Reply, error_text};

use crate::{Action, App, Cover, Notice, NoticeKind, Page, heap};

const WAKE: WakeKey = WakeKey::new(0x6368_6174);

type Tick = Box<dyn FnOnce(&mut App)>;

/// What is to happen after a while, on the window's clock.
#[derive(Default)]
pub(crate) struct Timers {
    /// Set since the last frame, which is what knows the time.
    new: Vec<(Duration, Tick)>,
    set: Vec<(f64, Tick)>,
}

/// What the store has to say, for the next handler that can pass it on.
pub(crate) enum News {
    Act(Box<Action>),
    Landed { from: String, read: Read, ok: bool },
    Done(u64, bool),
}

/// Runs once an action has landed or failed.
pub(crate) type Follow = Box<dyn FnOnce(&mut App, bool, &mut Tx)>;

impl App {
    /// Changes the store and carries out what that asks for. Every change goes
    /// through here: left on the store, a call it wants waits for the next one.
    pub fn chats<R>(&mut self, change: impl FnOnce(&mut Store) -> R) -> R {
        self.looked = self.looking();
        let now = if self.handle().is_some() {
            time::now_millis()
        } else {
            self.now
        };
        self.store.look(self.looked.clone(), now);
        if let Some(batch) = &self.batch {
            batch.show(self.store.watched());
        }
        let out = change(&mut self.store);
        self.draw_held();
        self.carry_out();
        out
    }

    /// [`App::chats`] for an action the app follows: `then` hears whether it
    /// landed, once everything it led to has. A settle that failed moved
    /// nothing, so there is nothing to celebrate or go on from.
    pub fn chats_then(
        &mut self,
        change: impl FnOnce(&mut Store, Then),
        then: impl FnOnce(&mut App, bool, &mut Tx) + 'static,
    ) {
        self.followed += 1;
        let ticket = self.followed;
        self.follows.insert(ticket, Box::new(then));
        self.chats(|store| change(store, Store::followed(ticket)));
    }

    /// The open task, which Settings and the other pages lie over without
    /// closing. Reading it takes looking, which another window in front rules
    /// out, and so does a page standing in for the app.
    fn looking(&self) -> Looking {
        Looking {
            session: self.nav.session.clone().filter(|_| !self.nav.page.is_new()),
            hidden: self.out_of_sight(),
            away: !self.window.get().focused || self.cover() == Some(Cover::Instead),
        }
    }

    /// Takes the picks kept from the last launch.
    pub(crate) fn restore_picks(&mut self) {
        self.store.restore_picks(|key| self.prefs.get(key).cloned());
    }

    fn carry_out(&mut self) {
        // A snapshot answers a call before the next effect, and an answer looks
        // at the selection, so that moves first.
        let (moves, rest): (Vec<_>, Vec<_>) = self
            .store
            .take_effects()
            .into_iter()
            .partition(|e| matches!(e, Effect::Select(_)));
        for effect in moves.into_iter().chain(rest) {
            match effect {
                // A snapshot has no frame coming to pass it on.
                Effect::Landed { from, read, ok } if self.handle().is_none() => {
                    self.landed(&from, &read, ok, &mut Tx::default());
                }
                Effect::Landed { from, read, ok } => self.owed.push(News::Landed { from, read, ok }),
                Effect::Select(to) => self.show_session(to),
                Effect::Call {
                    server,
                    cmd,
                    args,
                    ticket,
                    land,
                } => {
                    let land = move |app: &mut App, reply: Reply| {
                        if let Some(ticket) = ticket {
                            app.reads.remove(&ticket);
                        }
                        app.chats(|store| land(store, reply.map_err(|e| error_text(&e))));
                    };
                    let held = args["sessionId"].as_str().filter(|_| cmd == "send_msg");
                    if let Some(held) = held.and_then(|id| self.machines.flags.of(id)).cloned() {
                        self.send_past_hold(&server, args, held, land);
                        continue;
                    }
                    let call = self.ask_server(&server, cmd, args, land);
                    // A snapshot's reply has already landed.
                    if let (Some(ticket), Some(call), true) = (ticket, call, self.handle().is_some()) {
                        self.reads.insert(ticket, call);
                    }
                }
                Effect::Later(wait, tick) => self.later(wait, move |app| app.chats(tick)),
                Effect::Aside(work) => match self.handle() {
                    Some(handle) => {
                        let life = self.life;
                        std::thread::spawn(move || {
                            let job = heap::job();
                            let then = work();
                            handle.update(move |app, _| app.of(life, |app| app.chats(then)));
                            job.done();
                        });
                    }
                    None => {
                        let then = work();
                        self.chats(then);
                    }
                },
                Effect::Remember(key, value) => self.prefs.set(key, value),
                Effect::Cancel(ticket) => {
                    if let Some(call) = self.reads.remove(&ticket) {
                        call.cancel();
                    }
                }
                Effect::GiveBack(back) => self.owed.push(News::Act(Box::new(Action::GiveBack(back)))),
                Effect::Sent(prompt) => self.owed.push(News::Act(Box::new(Action::PromptSent(prompt)))),
                Effect::Done(ticket, went) if self.handle().is_none() => {
                    if let Some(then) = self.follows.remove(&ticket) {
                        then(self, went, &mut Tx::default());
                    }
                }
                Effect::Done(ticket, went) => self.owed.push(News::Done(ticket, went)),
                // It names the task, and can land in a space since switched to.
                Effect::CleanupFailed { session, title, why } if self.may_announce(&session) => {
                    let card = Notice::new(session, NoticeKind::WorktreeFailed, "Worktree cleanup failed");
                    let raise = Action::Raise(card.subject(title).detail(why));
                    self.owed.push(News::Act(Box::new(raise)));
                }
                Effect::CleanupFailed { .. } => {}
                // One that worked retires the card about the one that didn't.
                Effect::CleanedUp(session) => {
                    let retire = Action::Retire(session, Some(NoticeKind::WorktreeFailed));
                    self.owed.push(News::Act(Box::new(retire)));
                }
                Effect::NotPlaced(why) => self.owed.push(News::Act(Box::new(Action::NotPlaced(why)))),
                Effect::Errand(id, errand) => self.owed.push(News::Act(Box::new(Action::Errand(id, errand)))),
            }
        }
    }

    /// A copy of a cloud task is a file of the app's own, which no server is asked for.
    fn ask_server(
        &mut self,
        server: &str,
        cmd: &'static str,
        args: Value,
        land: impl FnOnce(&mut App, Reply) + Send + 'static,
    ) -> Option<Cancel> {
        let ours = matches!(cmd, "cloud_transcript" | "save_cloud_transcript");
        let Some(handle) = self.handle().filter(|_| ours) else {
            return Some(self.call_to(Some(server), cmd, args, |app, reply, _| land(app, reply)));
        };
        let life = self.life;
        std::thread::spawn(move || {
            let reply = cloud_copy(&crate::window::home(), cmd, &args);
            handle.update(move |app, _| app.of(life, |app| land(app, reply)));
        });
        None
    }

    /// Follows a selection the store moved: a task started or forked, or one
    /// that turned out to be gone.
    fn show_session(&mut self, to: Option<String>) {
        // A bot's first message that never went leaves the reader on its page.
        let bot = self.store.project.as_deref().filter(|_| to.is_none());
        let bot = bot.and_then(|path| self.store.bot_at(path));
        self.nav.new_bot = bot
            .filter(|b| self.store.bot_session(b).is_none())
            .map(|b| b.id.clone());
        match &to {
            Some(_) if self.nav.page.is_new() => self.nav.page = Page::Task,
            None if self.nav.page == Page::Task => self.nav.page = Page::NewTask,
            _ => {}
        }
        if self.nav.session != to {
            self.nav.visit += u64::from(to.is_some());
            self.moves += 1;
            self.leave_session();
            self.nav.view = to.as_deref().map(|id| self.view_of(id)).unwrap_or_default();
            self.nav.session = to;
        }
    }

    /// Runs `f` once `wait` has passed, on the window's clock.
    pub(crate) fn later(&mut self, wait: Duration, f: impl FnOnce(&mut App) + 'static) {
        self.timers.new.push((wait, Box::new(f)));
        // A timer set outside a frame has none coming to start it.
        if let Some(handle) = self.handle() {
            handle.wake();
        }
    }

    /// Runs the timers that are due and tells the parts what the store said.
    /// True where either did anything.
    pub(crate) fn tick_chats(&mut self, clock: f64, tx: &mut Tx) -> bool {
        // The page is set in many places, and a cover comes and goes by itself.
        // A part may also have changed the store itself.
        if self.looking() != self.looked || self.store.wants() {
            self.chats(|_| ());
        }
        let new = std::mem::take(&mut self.timers.new);
        let started = new.into_iter().map(|(wait, f)| (clock + wait.as_secs_f64(), f));
        self.timers.set.extend(started);
        let due: Vec<_> = self.timers.set.extract_if(.., |(at, _)| *at <= clock).collect();
        let ran = !due.is_empty();
        due.into_iter().for_each(|(_, f)| f(self));
        if let Some(next) = self.timers.set.iter().map(|(at, _)| *at).min_by(f64::total_cmp) {
            tx.wake_at_key(WAKE, next);
        }
        self.tell(tx) || ran
    }

    /// Passes on what the store had to say to the reader.
    pub(crate) fn tell(&mut self, tx: &mut Tx) -> bool {
        let owed = std::mem::take(&mut self.owed);
        let any = !owed.is_empty();
        for news in owed {
            match news {
                News::Act(action) => self.act(*action, tx),
                News::Landed { from, read, ok } => self.landed(&from, &read, ok, tx),
                News::Done(ticket, went) => {
                    if let Some(then) = self.follows.remove(&ticket) {
                        then(self, went, tx);
                    }
                }
            }
        }
        any
    }

    fn landed(&mut self, from: &str, read: &Read, ok: bool, tx: &mut Tx) {
        if ok {
            self.keep_landed(from, read);
        }
        let parts = self.parts();
        parts.iter().for_each(|p| p.landed(read, self, tx));
    }

    /// Makes one of the store's reads and folds the reply back in.
    pub fn read(&mut self, read: Read) {
        self.chats(|store| store.read(read));
    }

    /// Reads a page further back in `id`, unless one is on its way or there is none.
    pub fn read_older(&mut self, id: &str) {
        self.chats(|store| store.load_older(id, None));
    }
}

/// Where a cloud task's transcript is kept, so it opens while its machine is
/// stopped. `None` for a name that could not be a file's.
fn copy_path(home: &Path, args: &Value) -> Option<PathBuf> {
    let name = |key: &str| {
        let safe = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        args[key].as_str().filter(|n| !n.is_empty() && n.chars().all(safe))
    };
    let server = name("server").filter(|s| *s != LOCAL)?;
    let file = format!("{}.json", name("sessionId")?);
    Some(home.join("cloud-transcripts").join(server).join(file))
}

/// `cloud_transcript` and `save_cloud_transcript`, as the Tauri app answers them.
fn cloud_copy(home: &Path, cmd: &str, args: &Value) -> Reply {
    let path = copy_path(home, args);
    if cmd == "cloud_transcript" {
        let text = path.and_then(|p| std::fs::read(p).ok());
        return Ok(text.and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default());
    }
    let path = path.ok_or("no transcript file for that session")?;
    let write = || {
        std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
        let next = path.with_extension("tmp");
        std::fs::write(&next, args["snapshot"].to_string())?;
        std::fs::rename(&next, &path)
    };
    write().map(|()| Value::Null).map_err(|e| json!(e.to_string()))
}

#[cfg(test)]
mod tests;
