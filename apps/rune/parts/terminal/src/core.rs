//! What a terminal does, with nothing of the screen or the wire in it
//! (`lib/terminal.ts`). Each call changes the state and pushes the [`Out`]s to
//! carry out, so a test drives it by hand.
//!
//! The shell runs on a server. This keeps one [`Live`] per terminal the reader
//! has looked at: how far its emulator has got in the server's byte count, what
//! arrived while an open was out, and the keys still to send.

use std::collections::HashMap;

use serde_json::{Value, json};
use ui_base::store::terminals::{TermTab, Terminals, home_terminal, numbered, own_terminal};

/// Parsed bytes between acks. A quarter of the server's 512KB window, so a
/// flood keeps flowing while the emulator keeps up.
const ACK_EVERY: u64 = 128 * 1024;
/// How long a terminal off screen keeps its emulator. Past it the emulator
/// goes and the server stops sending; showing it again draws the server's copy.
const SLEEP_AFTER: u64 = 20_000;
const RESIZE_AFTER: u64 = 80;
/// A prompt arrives in a few writes; the last lands within this of the first.
const PROMPT_LANDS: u64 = 150;
/// Where a shell prints no prompt at all, its keys wait this long.
const PROMPT_NEVER: u64 = 1500;
/// A tab already on screen mounts nothing, so nothing would take the held keys:
/// past this they go to the row's lit terminal.
const CLAIM_SETTLES: u64 = 400;
const CLAIM_LASTS: u64 = 1500;
/// An emulator's size until its box is measured, as xterm's.
const UNSIZED: (u16, u16) = (24, 80);

/// Something for the part to carry out, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Call {
        server: String,
        cmd: &'static str,
        args: Value,
        then: Then,
    },
    /// Hand the timer back to [`Core::fired`] after this many milliseconds.
    After(u64, Timer),
    /// Make this terminal's emulator.
    Wake(String),
    /// Feed it, and hand `end` to [`Core::parsed`] once it is parsed.
    Write {
        id: Id,
        data: String,
        end: Option<u64>,
        /// Output drawn again. What it asks the terminal was answered long ago,
        /// and answering again would type into the shell.
        again: bool,
    },
    Reset(String),
    Dispose(String),
    /// Give it the keyboard.
    Focus(String),
}

/// What a call's reply is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Nothing,
    Opened(Id, u64),
    Written(Id),
    Closed {
        key: String,
        token: u64,
        row: String,
        tab: TermTab,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Timer {
    Claim(u64),
    Sleep(Id, u64),
    Resize(Id, u64),
    Prompt(Id, u64),
}

/// One terminal's emulator and no later one's: `serial` moves each time it wakes
/// from nothing, so what was meant for a terminal that slept lands nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Id {
    pub key: String,
    serial: u64,
}

/// Which terminal, by who it belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shell {
    pub server: String,
    /// The session it is keyed by on its server, which a task's terminal in its
    /// bot's row has apart from that row.
    pub session: String,
    pub home: bool,
    pub n: u32,
}

impl Shell {
    /// The one `tab` stands for in `row`.
    pub fn of(row: &str, tab: &TermTab) -> Shell {
        Shell {
            server: tab.server.clone(),
            session: tab.shell(row).into(),
            home: tab.home,
            n: tab.n,
        }
    }

    pub fn key(&self) -> String {
        live_key(&self.server, &self.terminal())
    }

    /// The server's name for it, `terminal.rs`'s `key`.
    fn terminal(&self) -> String {
        match self.home {
            true => numbered(&format!("{}:home", self.session), self.n),
            false => numbered(&self.session, self.n),
        }
    }

    fn call(&self, cmd: &'static str, more: Value, then: Then) -> Out {
        let mut args = json!({ "sessionId": self.session, "home": self.home, "n": self.n });
        if let (Some(args), Value::Object(more)) = (args.as_object_mut(), more) {
            args.extend(more);
        }
        Out::Call {
            server: self.server.clone(),
            cmd,
            args,
            then,
        }
    }
}

fn live_key(server: &str, terminal: &str) -> String {
    format!("{server}|{terminal}")
}

struct Chunk {
    start: u64,
    end: u64,
    data: String,
}

/// Where the keys waiting to go out have got to. One write is out at a time, or
/// two could overtake each other on the wire.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sending {
    No,
    /// Sent before the open answers they reach a server with no shell yet, and are lost.
    AfterOpen(u64),
    /// Sent before a fresh shell's first output, the tty echoed them above the
    /// prompt and the shell drew them again after it.
    AfterPrompt(u64),
    Out,
}

/// A terminal with an emulator: on screen, or lately was.
struct Live {
    shell: Shell,
    serial: u64,
    size: (u16, u16),
    /// Bytes drawn so far, in the server's count. Output before it is a repeat.
    end: u64,
    /// Output arriving while an open is out, applied once it answers.
    pending: Option<Vec<Chunk>>,
    exited: bool,
    /// An open went out: a pane shown again joins what it drew.
    attached: bool,
    opening: Option<u64>,
    queue: String,
    sending: Sending,
    /// Bytes the emulator has parsed, and the last count told to the server,
    /// which sends no further than a window past it.
    parsed: u64,
    acked: u64,
    /// A gap was reported while an open was out: fetch again once it lands,
    /// since that open may have read the screen before the hole.
    regap: bool,
    /// The wait on a fresh shell's first output, and whether it is still to come.
    prompt: Option<u64>,
    unprompted: bool,
    /// The newest of each timer, the only one that still counts.
    sleep: u64,
    resize: u64,
}

/// Keys typed between picking a terminal and its pane taking focus, which the
/// chat composer's type-to-focus would otherwise take.
struct Claim {
    row: String,
    /// Held until the terminal is known; then each key goes straight to it.
    typed: String,
    live: Option<Id>,
    until: u64,
    token: u64,
}

/// Every terminal looked at lately, and what is owed to the servers.
#[derive(Default)]
pub struct Core {
    pub out: Vec<Out>,
    /// Now, in milliseconds on any clock that only goes forward.
    pub now: u64,
    lives: HashMap<String, Live>,
    claim: Option<Claim>,
    /// Closes a server refused while it was away, sent again once it is back, or
    /// the shell runs on there with no tab left to reach it.
    unclosed: Vec<(String, String, TermTab)>,
    /// The newest close per shell. An open takes it back, so a close that fails
    /// after the tab came back is not queued to end the shell now wanted.
    closing: HashMap<String, u64>,
    count: u64,
}

impl Core {
    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    fn live(&mut self, id: &Id) -> Option<&mut Live> {
        self.lives.get_mut(&id.key).filter(|l| l.serial == id.serial)
    }

    // Tabs.

    /// Puts the tab in `row` where it is not, and lights it unless `quiet`.
    pub fn open(&mut self, tabs: &mut Terminals, row: &str, tab: TermTab, quiet: bool) {
        let key = Shell::of(row, &tab).key();
        self.closing.remove(&key);
        self.unclosed.retain(|(k, ..)| *k != key);
        let lit = tab.key.clone();
        tabs.add(row, tab);
        if !quiet {
            self.light(tabs, row, &lit);
        }
    }

    pub fn light(&mut self, tabs: &mut Terminals, row: &str, key: &str) {
        tabs.light(row, key);
        let token = self.next();
        self.claim = Some(Claim {
            row: row.into(),
            typed: String::new(),
            live: None,
            until: self.now + CLAIM_LASTS,
            token,
        });
        self.out.push(Out::After(CLAIM_SETTLES, Timer::Claim(token)));
    }

    /// Closes the tab and ends its shell.
    pub fn close(&mut self, tabs: &mut Terminals, row: &str, key: &str) {
        let Some(tab) = tabs.tabs(row).iter().find(|t| t.key == key).cloned() else {
            return;
        };
        tabs.remove(row, key);
        self.end_shell(row, tab);
    }

    /// Ends a session's shells on machines other than its own, which that
    /// server's settle or delete never reaches. A task's terminal in its row is
    /// only dropped, being that task's; the session's own held in a bot's row
    /// goes with it, as its server ends that shell.
    pub fn close_elsewhere(&mut self, tabs: &mut Terminals, row: &str, own: &str) {
        for tab in tabs.tabs(row).to_vec() {
            if tab.session.is_some() {
                tabs.remove(row, &tab.key);
            } else if tab.server != own {
                tabs.remove(row, &tab.key);
                self.end_shell(row, tab);
            }
        }
        for (r, tab) in tabs.held_for(row) {
            tabs.remove(&r, &tab.key);
        }
    }

    fn end_shell(&mut self, row: &str, tab: TermTab) {
        let shell = Shell::of(row, &tab);
        let key = shell.key();
        let token = self.next();
        self.closing.insert(key.clone(), token);
        self.unclosed.retain(|(k, ..)| *k != key);
        self.end_live(&key);
        let row = row.into();
        self.out
            .push(shell.call("terminal_close", json!({}), Then::Closed { key, token, row, tab }));
    }

    pub fn closed(&mut self, key: &str, token: u64, row: String, tab: TermTab, ok: bool) {
        if self.closing.get(key) != Some(&token) {
            return;
        }
        if ok {
            self.closing.remove(key);
        } else {
            self.unclosed.push((key.into(), row, tab));
        }
    }

    // The keyboard.

    /// Keys still to be held for a terminal on its way up.
    pub fn claiming(&self) -> bool {
        self.claim.is_some()
    }

    /// A key while [`Core::claiming`]: `text` is what it types, `None` for one
    /// that is not held. `at_terminal` says a terminal has the keyboard already,
    /// which ends the claim. True where the key is taken.
    pub fn claimed(&mut self, text: Option<&str>, at_terminal: bool) -> bool {
        let Some(claim) = &mut self.claim else { return false };
        if self.now > claim.until || at_terminal {
            self.claim = None;
            return false;
        }
        let Some(text) = text else { return false };
        let Some(id) = claim.live.clone() else {
            claim.typed += text;
            return true;
        };
        self.type_in(&id, text);
        self.out.push(Out::Focus(id.key));
        true
    }

    /// A click anywhere says where the reader's keys go next.
    pub fn clicked(&mut self) {
        self.claim.take_if(|c| c.live.is_some());
    }

    /// Hands the row's held keys to its terminal, on screen now; keys still
    /// arriving before its focus settles follow them there.
    fn release(&mut self, row: &str, key: &str) {
        let Some(serial) = self.lives.get(key).map(|l| l.serial) else {
            return;
        };
        let id = Id {
            key: key.into(),
            serial,
        };
        let Some(claim) = self.claim.as_mut().filter(|c| c.row == row && c.live.is_none()) else {
            return;
        };
        claim.live = Some(id.clone());
        let typed = std::mem::take(&mut claim.typed);
        self.type_in(&id, &typed);
    }

    /// Puts the keyboard in the row's lit terminal, where it is up.
    pub fn focus(&mut self, tabs: &Terminals, row: &str) {
        let Some(key) = tabs.lit(row).map(|t| Shell::of(row, t).key()) else {
            return;
        };
        if self.lives.contains_key(&key) {
            self.out.push(Out::Focus(key));
        }
    }

    fn type_in(&mut self, id: &Id, text: &str) {
        if let Some(live) = self.live(id) {
            live.queue += text;
            self.flush(id);
        }
    }

    /// What the emulator sends its shell: keys, pastes, answers to its questions.
    pub fn sent(&mut self, id: &Id, data: &str) {
        let Some(live) = self.live(id) else { return };
        // A key after the shell exited starts a fresh one, as a terminal app's
        // does. Once: every key while the open is out would send one of its own.
        if live.exited {
            if live.opening.is_none() {
                self.attach(id);
            }
            return;
        }
        self.type_in(id, data);
    }

    fn flush(&mut self, id: &Id) {
        let Some(live) = self.live(id) else { return };
        // Not opened yet, there is no shell to write to: `attach` comes back here.
        if live.sending != Sending::No || live.queue.is_empty() || !live.attached {
            return;
        }
        match live.opening {
            Some(attempt) => live.sending = Sending::AfterOpen(attempt),
            None => self.flush_opened(id),
        }
    }

    fn flush_opened(&mut self, id: &Id) {
        let Some(live) = self.live(id) else { return };
        if let Some(prompt) = live.prompt {
            live.sending = Sending::AfterPrompt(prompt);
            return;
        }
        live.sending = Sending::Out;
        let data = std::mem::take(&mut live.queue);
        let call = live
            .shell
            .call("terminal_write", json!({ "data": data }), Then::Written(id.clone()));
        self.out.push(call);
    }

    /// A write is answered. One that failed is gone with its server, and the
    /// reconnect opens the terminal again.
    pub fn written(&mut self, id: &Id) {
        if let Some(live) = self.live(id) {
            live.sending = Sending::No;
            self.flush(id);
        }
    }

    // On and off screen.

    /// The terminal is on screen for `row`: its emulator is up and has the
    /// keyboard. [`Core::sized`] opens its shell once the box is measured, so a
    /// new shell starts at that size.
    pub fn show(&mut self, row: &str, shell: &Shell) -> Id {
        let key = shell.key();
        let fresh = self.next();
        let live = self.lives.entry(key.clone()).or_insert_with(|| Live {
            shell: shell.clone(),
            serial: fresh,
            size: UNSIZED,
            end: 0,
            pending: Some(Vec::new()),
            exited: false,
            attached: false,
            opening: None,
            queue: String::new(),
            sending: Sending::No,
            parsed: 0,
            acked: 0,
            regap: false,
            prompt: None,
            unprompted: false,
            sleep: 0,
            resize: 0,
        });
        live.sleep = fresh;
        let id = Id {
            key: key.clone(),
            serial: live.serial,
        };
        if id.serial == fresh {
            self.out.push(Out::Wake(key.clone()));
        }
        self.out.push(Out::Focus(key.clone()));
        self.release(row, &key);
        id
    }

    /// The emulator's grid now fits its box.
    pub fn sized(&mut self, id: &Id, rows: u16, cols: u16) {
        let token = self.next();
        let Some(live) = self.live(id) else { return };
        let moved = std::mem::replace(&mut live.size, (rows, cols)) != (rows, cols);
        let attached = live.attached;
        if moved {
            live.resize = token;
            self.out
                .push(Out::After(RESIZE_AFTER, Timer::Resize(id.clone(), token)));
        }
        if !attached {
            self.attach(id);
        }
    }

    /// The terminal went off screen: it sleeps unless it comes back first.
    pub fn rest(&mut self, id: &Id) {
        let token = self.next();
        if let Some(live) = self.live(id) {
            live.sleep = token;
            self.out.push(Out::After(SLEEP_AFTER, Timer::Sleep(id.clone(), token)));
        }
    }

    pub fn fired(&mut self, tabs: &Terminals, timer: Timer) {
        match timer {
            Timer::Claim(token) => {
                // Gone already where a pane took the keys on its way up.
                let waiting = |c: &&Claim| c.token == token && c.live.is_none();
                let Some(row) = self.claim.as_ref().filter(waiting).map(|c| c.row.clone()) else {
                    return;
                };
                let lit = tabs.lit(&row).map(|t| Shell::of(&row, t).key());
                match lit.filter(|key| self.lives.contains_key(key)) {
                    Some(key) => {
                        self.release(&row, &key);
                        self.out.push(Out::Focus(key));
                    }
                    None => self.claim = None,
                }
            }
            Timer::Sleep(id, token) => {
                let Some(live) = self.live(&id).filter(|l| l.sleep == token) else {
                    return;
                };
                if live.opening.is_some() {
                    return self.rest(&id);
                }
                let unwatch = live.shell.call("terminal_unwatch", json!({}), Then::Nothing);
                self.end_live(&id.key);
                self.out.push(unwatch);
            }
            Timer::Resize(id, token) => {
                let Some(live) = self.live(&id).filter(|l| l.resize == token) else {
                    return;
                };
                let (rows, cols) = live.size;
                let args = json!({ "rows": rows, "cols": cols });
                let call = live.shell.call("terminal_resize", args, Then::Nothing);
                self.out.push(call);
            }
            Timer::Prompt(id, prompt) => {
                let Some(live) = self.live(&id) else { return };
                live.prompt.take_if(|p| *p == prompt);
                if live.sending == Sending::AfterPrompt(prompt) {
                    self.flush_opened(&id);
                }
            }
        }
    }

    // Output.

    /// Opens the shell where none runs, or joins the one running, and draws what
    /// it drew so far.
    fn attach(&mut self, id: &Id) {
        let attempt = self.next();
        let Some(live) = self.live(id) else { return };
        live.attached = true;
        live.regap = false;
        live.opening = Some(attempt);
        live.pending = Some(Vec::new());
        let (rows, cols) = live.size;
        let args = json!({ "rows": rows, "cols": cols });
        let call = live
            .shell
            .call("terminal_open", args, Then::Opened(id.clone(), attempt));
        self.out.push(call);
        self.flush(id);
    }

    /// Fetches the screen again, after the open that is out where there is one.
    fn refetch(&mut self, id: &Id) {
        let Some(live) = self.live(id) else { return };
        match live.opening {
            Some(_) => live.regap = true,
            None => self.attach(id),
        }
    }

    /// An open answered, with `{data, end, exited}` or why not.
    pub fn opened(&mut self, id: &Id, attempt: u64, reply: Result<Value, String>) {
        let prompt = self.next();
        let Some(live) = self.live(id) else { return };
        let held = live.pending.take().unwrap_or_default();
        match reply {
            Ok(snap) => {
                let end = snap["end"].as_u64().unwrap_or_default();
                live.end = end;
                (live.parsed, live.acked) = (0, 0);
                live.exited = !snap["exited"].is_null();
                // A shell that has drawn nothing yet is still starting.
                let starting = end == 0 && !live.exited;
                if starting {
                    live.prompt = Some(prompt);
                    live.unprompted = true;
                }
                self.out.push(Out::Reset(id.key.clone()));
                self.out.push(Out::Write {
                    id: id.clone(),
                    data: snap["data"].as_str().unwrap_or_default().into(),
                    end: Some(end),
                    again: true,
                });
                if starting {
                    self.out
                        .push(Out::After(PROMPT_NEVER, Timer::Prompt(id.clone(), prompt)));
                }
                for chunk in held {
                    self.apply(id, chunk);
                }
            }
            Err(why) => self.write(id, format!("\r\n\x1b[2m{why}\x1b[0m\r\n"), None),
        }
        let Some(live) = self.live(id) else { return };
        live.opening = None;
        let waiting = live.sending == Sending::AfterOpen(attempt);
        if live.regap {
            self.attach(id);
        }
        // Keys wait on the open they were typed during, never on the next one:
        // under a flood there is always a next one, and Ctrl-C would not land.
        if waiting {
            self.flush_opened(id);
        }
    }

    fn apply(&mut self, id: &Id, chunk: Chunk) {
        let Some(live) = self.live(id) else { return };
        if chunk.start < live.end {
            return;
        }
        // Output skipped: the server let this client fall behind a flood rather
        // than drop it. The screen is fetched again whole.
        if chunk.start > live.end {
            return self.refetch(id);
        }
        live.end = chunk.end;
        if std::mem::take(&mut live.unprompted)
            && let Some(prompt) = live.prompt
        {
            self.out
                .push(Out::After(PROMPT_LANDS, Timer::Prompt(id.clone(), prompt)));
        }
        self.write(id, chunk.data, Some(chunk.end));
    }

    fn write(&mut self, id: &Id, data: String, end: Option<u64>) {
        self.out.push(Out::Write {
            id: id.clone(),
            data,
            end,
            again: false,
        });
    }

    /// The emulator has parsed up to `end`. The server is told every
    /// [`ACK_EVERY`] bytes, and once it has caught up with all that arrived.
    pub fn parsed(&mut self, id: &Id, end: u64) {
        let Some(live) = self.live(id) else { return };
        live.parsed = live.parsed.max(end);
        if live.parsed - live.acked < ACK_EVERY && live.parsed < live.end {
            return;
        }
        if live.parsed == live.acked {
            return;
        }
        live.acked = live.parsed;
        let ack = live
            .shell
            .call("terminal_ack", json!({ "end": live.parsed }), Then::Nothing);
        self.out.push(ack);
    }

    fn end_live(&mut self, key: &str) {
        if self.lives.remove(key).is_none() {
            return;
        }
        self.claim.take_if(|c| c.live.as_ref().is_some_and(|id| id.key == key));
        self.out.push(Out::Dispose(key.into()));
    }

    // The server's side.

    /// The link to `server` came up. A new one heard nothing while it was down,
    /// and a restarted server holds a fresh shell.
    pub fn connected(&mut self, server: &str) {
        for (_, row, tab) in std::mem::take(&mut self.unclosed) {
            if tab.server == server {
                self.end_shell(&row, tab);
            } else {
                self.unclosed.push((Shell::of(&row, &tab).key(), row, tab));
            }
        }
        let awake: Vec<Id> = self
            .lives
            .iter()
            .filter(|(_, l)| l.shell.server == server)
            .map(|(key, l)| Id {
                key: key.clone(),
                serial: l.serial,
            })
            .collect();
        awake.iter().for_each(|id| self.attach(id));
    }

    fn id_of(&self, server: &str, terminal: &Value) -> Option<Id> {
        let key = live_key(server, terminal.as_str()?);
        let serial = self.lives.get(&key)?.serial;
        Some(Id { key, serial })
    }

    /// One of `server`'s `terminal_*` events.
    pub fn event(&mut self, tabs: &mut Terminals, server: &str, name: &str, p: &Value) {
        match name {
            "terminal_output" => {
                let Some(id) = self.id_of(server, &p["terminal"]) else {
                    return;
                };
                let chunk = Chunk {
                    start: p["start"].as_u64().unwrap_or_default(),
                    end: p["end"].as_u64().unwrap_or_default(),
                    data: p["data"].as_str().unwrap_or_default().into(),
                };
                match self.live(&id).and_then(|l| l.pending.as_mut()) {
                    Some(pending) => pending.push(chunk),
                    None => self.apply(&id, chunk),
                }
            }
            "terminal_exit" => {
                let Some(id) = self.id_of(server, &p["terminal"]) else {
                    return;
                };
                if let Some(live) = self.live(&id) {
                    live.exited = true;
                }
                self.write(&id, format!("\r\n\x1b[2m[exited {}]\x1b[0m\r\n", p["code"]), None);
            }
            // The server skipped output this client was too far behind on.
            "terminal_gap" => {
                for terminal in p["terminals"].as_array().into_iter().flatten() {
                    if let Some(id) = self.id_of(server, terminal) {
                        self.refetch(&id);
                    }
                }
            }
            // An agent opening one puts its tab up, unlit, wherever its row is,
            // unless a bot's row already holds it for its task.
            "terminal_started" => {
                let (row, home, n) = named(p);
                let key = if home {
                    home_terminal(server, n)
                } else {
                    own_terminal(n)
                };
                let held = !home && tabs.held_for(&row).iter().any(|(_, t)| t.server == server && t.n == n);
                if !held && !tabs.holds(&row, &key) {
                    let tab = TermTab {
                        key,
                        server: server.into(),
                        home,
                        n,
                        session: None,
                    };
                    self.open(tabs, &row, tab, true);
                }
            }
            // Closed anywhere, by another client or with its session.
            "terminal_closed" => {
                let (row, home, n) = named(p);
                let key = if home {
                    home_terminal(server, n)
                } else {
                    own_terminal(n)
                };
                if tabs.tabs(&row).iter().any(|t| t.key == key && t.server == server) {
                    tabs.remove(&row, &key);
                }
                if !home {
                    for (r, tab) in tabs.held_for(&row) {
                        if tab.server == server && tab.n == n {
                            tabs.remove(&r, &tab.key);
                        }
                    }
                }
                if let Some(terminal) = p["terminal"].as_str() {
                    self.end_live(&live_key(server, terminal));
                }
            }
            _ => {}
        }
    }
}

/// Which terminal an event names: its session, whether it is a home one, and its
/// number. A server from before numbering sends its id alone, `<row>` or
/// `<row>:home`.
fn named(p: &Value) -> (String, bool, u32) {
    let n = p["n"].as_u64().map_or(1, |n| n as u32);
    if let Some(row) = p["sessionId"].as_str() {
        return (row.into(), p["home"] == true, n);
    }
    let terminal = p["terminal"].as_str().unwrap_or_default();
    match terminal.strip_suffix(":home") {
        Some(row) => (row.into(), true, 1),
        None => (terminal.into(), false, 1),
    }
}

#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
