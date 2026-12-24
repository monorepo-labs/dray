//! Terminals (#1988): shells in pseudo-terminals on this server, each a tab
//! of a session, in its own directory or at this machine's home, numbered from
//! 1 per kind: "Terminal", "Terminal 2" and so on.
//! Every client draws it from the `terminal_output` events, and an agent reads
//! and drives it through `dray terminal`, so the shell lives here rather than
//! in any one window: it runs on the machine the task runs on, and outlives a
//! tab being hidden or a client reconnecting. Closing the tab ends it.
//!
//! What it drew is kept twice: the raw bytes' tail, which a client attaching
//! late replays into its own emulator, and a `vt100` screen, which is what an
//! agent reads, since it has no emulator of its own.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use dray_proto::{Response, TerminalAction, TerminalRequest};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;

use crate::sink::Sink;

/// The raw tail a client attaching late is given. Past this the oldest bytes
/// go; a replay starting mid-sequence costs a stray glyph at the top, nothing more.
const TAIL: usize = 256 * 1024;
/// Lines the agent's screen model keeps above the visible rows. Each line is a
/// row of `vt100` cells: 5000 held ~20MB once a terminal had scrolled that far.
const SCROLLBACK: usize = 1000;
/// Output goes out at most this often per terminal. Idle, a keystroke's echo
/// goes at once; under a flood, reads gather into one event, since 58k events
/// for 35MB each crossed into the webview on their own.
const COALESCE: Duration = Duration::from_millis(5);
/// One read off the PTY. Under load a read returns what is waiting, so output
/// arrives in chunks this size rather than an event per byte.
const CHUNK: usize = 32 * 1024;
/// "Where is the cursor?", which a ConPTY asks first of all, drawing nothing
/// and running no shell until it hears.
const CURSOR_QUERY: &[u8] = b"\x1b[6n";
/// The size a terminal starts at when an agent opens it before any tab has.
const DEFAULT_SIZE: (u16, u16) = (32, 120);

/// What a terminal drew so far, guarded as one so a snapshot and the events
/// either side of it never overlap or leave a gap.
struct Screen {
    parser: vt100::Parser,
    tail: Vec<u8>,
    /// Bytes ever emitted, which is every event's `start` and a snapshot's `end`.
    end: u64,
    /// A UTF-8 character split across two reads, held for the next.
    carry: Vec<u8>,
    /// Read and drawn but not yet sent, gathering for the next event.
    pending: Vec<u8>,
    /// The PTY closed: what is pending goes out, then the exit.
    closed: bool,
    exited: Option<i32>,
}

impl Screen {
    /// How much of `tail` has been sent, which is what a snapshot replays.
    fn sent(&self) -> usize {
        self.tail.len().saturating_sub(self.carry.len() + self.pending.len())
    }
}

struct Term {
    session: String,
    home: bool,
    /// Its number among the session's terminals of its kind, what its tab is named by.
    n: u32,
    /// An unnamed `dray terminal` step typing into it holds it until then, so
    /// a step beside it picks another terminal rather than this one.
    claimed_until: Option<Instant>,
    cwd: String,
    /// Its own lock, never `TERMS`: a write blocks while the program in front
    /// reads no input, and every other terminal call waited behind it.
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    screen: Arc<Mutex<Screen>>,
}

static TERMS: LazyLock<Mutex<HashMap<String, Term>>> = LazyLock::new(Default::default);

/// One chunk of output, `start` its first byte's offset in everything the
/// terminal emitted, so a client drops what its snapshot already held.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Output<'a> {
    terminal: &'a str,
    start: u64,
    /// Where it ends, so a client needs no copy of `data` to count its bytes.
    end: u64,
    data: &'a str,
}

/// What a client attaching is given: the tail to replay, and where it ends.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    terminal: String,
    data: String,
    end: u64,
    cwd: String,
    exited: Option<i32>,
}

/// The terminal's key: the session's own, or one at home, and which of them.
/// The first keeps the key it had when a session held one, so a client or
/// server from before numbering still names it.
pub fn key(session_id: &str, home: bool, n: u32) -> String {
    let base = if home { format!("{session_id}:home") } else { session_id.to_string() };
    if n <= 1 { base } else { format!("{base}#{n}") }
}

/// The name a terminal's tab carries, which `dray terminal --tab` takes.
pub fn tab_name(n: u32) -> String {
    if n <= 1 { "Terminal".into() } else { format!("Terminal {n}") }
}

/// The number a tab name stands for: "Terminal", "Terminal 2" or a bare "2".
fn tab_number(name: &str) -> Option<u32> {
    let name = name.trim();
    let rest = match name.get(..8) {
        Some(head) if head.eq_ignore_ascii_case("terminal") => name[8..].trim(),
        _ => name,
    };
    if rest.is_empty() {
        return Some(1);
    }
    rest.parse().ok().filter(|n| *n >= 1)
}

/// A tab in the session's row that runs on another machine (#2348), named
/// as `dray terminal list` prints it: "Terminal 2 on mac" is ("Terminal 2",
/// "mac"). The machine is the session's own server's name for it.
pub fn on_machine(name: &str) -> Option<(&str, &str)> {
    let (tab, machine) = name.trim().split_once(" on ")?;
    let machine = machine.trim();
    (tab_number(tab).is_some() && !machine.is_empty()).then_some((tab.trim(), machine))
}

/// [`on_machine`]'s inverse.
pub fn elsewhere_name(tab: &str, machine: &str) -> String {
    format!("{tab} on {machine}")
}

fn home_dir() -> String {
    std::env::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
}

/// Where a session's terminal starts: its worktree or checkout, else home
/// where the session is gone or its tree was deleted.
async fn cwd_of(session_id: &str, home: bool) -> String {
    if home {
        return home_dir();
    }
    match crate::store::get_session_index_item(session_id).await {
        Ok(Some(item)) if !item.worktree_removed && std::path::Path::new(&item.cwd).is_dir() => item.cwd,
        _ => home_dir(),
    }
}

/// The longest whole-UTF-8 prefix of `carry` + `bytes`, the rest kept for next time.
fn take_utf8(carry: &mut Vec<u8>, bytes: &[u8]) -> String {
    carry.extend_from_slice(bytes);
    let valid = match std::str::from_utf8(carry) {
        Ok(_) => carry.len(),
        // An invalid byte mid-stream is never going to complete: let it
        // through as a replacement rather than holding everything behind it.
        Err(e) if e.error_len().is_some() => carry.len(),
        Err(e) => e.valid_up_to(),
    };
    let rest = carry.split_off(valid);
    let text = String::from_utf8_lossy(carry).into_owned();
    *carry = rest;
    text
}

fn spawn(id: &str, session_id: &str, home: bool, n: u32, cwd: &str, size: (u16, u16), sink: &Sink) -> Result<Term> {
    let pair = native_pty_system()
        .openpty(PtySize { rows: size.0, cols: size.1, pixel_width: 0, pixel_height: 0 })
        .context("couldn't open a terminal")?;
    let mut cmd = CommandBuilder::new_default_prog();
    cmd.cwd(cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    // So `dray` typed here acts on this session, as it does from its agent.
    cmd.env("DRAY_SESSION_ID", session_id);
    let child = pair.slave.spawn_command(cmd).context("couldn't start a shell")?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader()?;
    let writer = Arc::new(Mutex::new(pair.master.take_writer()?));
    let screen = Arc::new(Mutex::new(Screen {
        parser: vt100::Parser::new(size.0, size.1, SCROLLBACK),
        tail: Vec::new(),
        end: 0,
        carry: Vec::new(),
        pending: Vec::new(),
        closed: false,
        exited: None,
    }));
    let wake = Arc::new(Condvar::new());
    let (shared, woken, answer) = (screen.clone(), wake.clone(), writer.clone());
    std::thread::Builder::new().name(format!("terminal {id} read")).spawn(move || {
        let mut buf = vec![0u8; CHUNK];
        let mut starting = cfg!(windows);
        loop {
            let mut read = match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => &buf[..n],
            };
            // Answered here and kept from every client: with no tab on screen
            // nothing else would, and a tab opened later would answer the one
            // in its replay, into a shell already running.
            if std::mem::take(&mut starting) {
                if let Some(rest) = read.strip_prefix(CURSOR_QUERY) {
                    let mut writer = answer.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = writer.write_all(b"\x1b[1;1R").and_then(|()| writer.flush());
                    read = rest;
                }
            }
            if read.is_empty() {
                continue;
            }
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            s.parser.process(read);
            s.tail.extend_from_slice(read);
            if s.tail.len() > TAIL {
                let cut = s.tail.len() - TAIL;
                s.tail.drain(..cut);
            }
            s.pending.extend_from_slice(read);
            drop(s);
            woken.notify_one();
        }
        shared.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        woken.notify_one();
    })?;
    let (shared, id, sink) = (screen.clone(), id.to_string(), sink.clone());
    std::thread::Builder::new().name(format!("terminal {id} send")).spawn(move || {
        let mut last = Instant::now() - COALESCE;
        loop {
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            while s.pending.is_empty() && !s.closed {
                s = wake.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            if s.pending.is_empty() {
                break;
            }
            let since = last.elapsed();
            if since < COALESCE {
                drop(s);
                std::thread::sleep(COALESCE - since);
                s = shared.lock().unwrap_or_else(|e| e.into_inner());
            }
            last = Instant::now();
            let raw = std::mem::take(&mut s.pending);
            let mut carry = std::mem::take(&mut s.carry);
            let text = take_utf8(&mut carry, &raw);
            s.carry = carry;
            if text.is_empty() {
                continue;
            }
            let start = s.end;
            s.end += text.len() as u64;
            // Under the lock, so a snapshot lands wholly before or after it.
            let _ = sink.emit("terminal_output", Output { terminal: &id, start, end: s.end, data: &text });
        }
        // A shell closed or replaced says nothing: the id may name a new one.
        let Some(code) = exit_code(&id, &shared) else { return };
        shared.lock().unwrap_or_else(|e| e.into_inner()).exited = Some(code);
        let _ = sink.emit("terminal_exit", serde_json::json!({ "terminal": id, "code": code }));
    })?;
    Ok(Term { session: session_id.to_string(), home, n, claimed_until: None, cwd: cwd.to_string(), writer, master: pair.master, child, screen })
}

/// The shell's exit code once its output has closed, -1 where it can't be
/// read; None where `screen`'s terminal is no longer the one under `id`.
fn exit_code(id: &str, screen: &Arc<Mutex<Screen>>) -> Option<i32> {
    for _ in 0..20 {
        {
            let mut terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
            let term = terms.get_mut(id).filter(|t| Arc::ptr_eq(&t.screen, screen))?;
            if let Ok(Some(status)) = term.child.try_wait() {
                return Some(status.exit_code() as i32);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Some(-1)
}

/// Whether `id` names a shell still running.
fn running(terms: &HashMap<String, Term>, id: &str) -> bool {
    terms.get(id).is_some_and(|t| t.screen.lock().unwrap_or_else(|e| e.into_inner()).exited.is_none())
}

/// Whether a program runs in front of the shell, past its prompt: a dev
/// server, an editor, a command not yet finished. A shell that exited is not
/// busy, since using it starts a fresh one.
fn busy(term: &mut Term) -> bool {
    if term.screen.lock().unwrap_or_else(|e| e.into_inner()).exited.is_some() {
        return false;
    }
    let Some(shell) = term.child.process_id() else { return false };
    #[cfg(unix)]
    {
        // The tty's foreground group is the shell's own while it waits at its
        // prompt, and the job's once it runs one. A job sent to the
        // background (`&`) leaves the shell in front, so it reads as idle.
        term.master.process_group_leader().is_some_and(|group| group as u32 != shell)
    }
    #[cfg(not(unix))]
    {
        // No foreground group on a ConPTY: anything the shell started counts.
        crate::local_servers::descendants(shell).len() > 1
    }
}

/// The process in front of a busy terminal, for `dray terminal list` to
/// name; None where it is idle.
fn front(term: &mut Term) -> Option<Option<u32>> {
    if !busy(term) {
        return None;
    }
    #[cfg(unix)]
    let front = term.master.process_group_leader().map(|g| g as u32);
    #[cfg(not(unix))]
    let front = term.child.process_id().and_then(|shell| crate::local_servers::children(shell).into_iter().next());
    Some(front)
}

/// The session's terminals of a kind on this server, by number.
fn numbers(terms: &HashMap<String, Term>, session_id: &str, home: bool) -> Vec<u32> {
    let mut ns: Vec<u32> = terms.values().filter(|t| t.session == session_id && t.home == home).map(|t| t.n).collect();
    ns.sort_unstable();
    ns
}

/// The lowest number no terminal of the kind holds, which names a new one.
fn free_number(taken: &[u32]) -> u32 {
    (1..).find(|n| !taken.contains(n)).unwrap_or(1)
}

/// Starts the terminal where none runs or the last one exited, and answers
/// whether it was new. `size` is rows, cols.
async fn ensure(session_id: &str, home: bool, n: u32, size: Option<(u16, u16)>, sink: &Sink) -> Result<(String, bool)> {
    let id = key(session_id, home, n);
    if running(&TERMS.lock().unwrap_or_else(|e| e.into_inner()), &id) {
        return Ok((id, false));
    }
    let cwd = cwd_of(session_id, home).await;
    // Checked again under the lock it spawns under: two opens racing past
    // the first check started two shells, the second dropping the first.
    let fresh = start(&mut TERMS.lock().unwrap_or_else(|e| e.into_inner()), session_id, home, n, &cwd, size, sink)?;
    if fresh {
        started(session_id, home, n, sink);
    }
    Ok((id, fresh))
}

/// Spawns the terminal under the held `TERMS` lock where none runs; answers
/// whether it did.
fn start(terms: &mut HashMap<String, Term>, session_id: &str, home: bool, n: u32, cwd: &str, size: Option<(u16, u16)>, sink: &Sink) -> Result<bool> {
    let id = key(session_id, home, n);
    if running(terms, &id) {
        return Ok(false);
    }
    let term = spawn(&id, session_id, home, n, cwd, size.unwrap_or(DEFAULT_SIZE), sink)?;
    terms.insert(id, term);
    Ok(true)
}

/// Every client puts a tab up for a new terminal, an agent's opening included.
fn started(session_id: &str, home: bool, n: u32, sink: &Sink) {
    let id = key(session_id, home, n);
    let _ = sink.emit("terminal_started", serde_json::json!({ "terminal": id, "sessionId": session_id, "home": home, "n": n }));
}

fn with<T>(id: &str, f: impl FnOnce(&mut Term) -> Result<T>) -> Result<T> {
    let mut terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
    let term = terms.get_mut(id).ok_or_else(|| anyhow!("no terminal open"))?;
    f(term)
}

/// Opens or attaches to a session's terminal (`home`: the one at this
/// machine's home) and answers what it drew so far. `rows`/`cols` size a new
/// one, and resize one already running.
pub async fn terminal_open(session_id: String, home: bool, n: u32, rows: u16, cols: u16, sink: Sink) -> Result<Snapshot, String> {
    let size = (rows.max(2), cols.max(10));
    let (id, fresh) = ensure(&session_id, home, n, Some(size), &sink).await.map_err(|e| format!("{e:#}"))?;
    if !fresh {
        terminal_resize(session_id, home, n, rows, cols).await?;
    }
    with(&id, |term| {
        let s = term.screen.lock().unwrap_or_else(|e| e.into_inner());
        let whole = s.sent();
        Ok(Snapshot {
            terminal: id.clone(),
            data: String::from_utf8_lossy(&s.tail[..whole]).into_owned(),
            end: s.end,
            cwd: term.cwd.clone(),
            exited: s.exited,
        })
    })
    .map_err(|e| e.to_string())
}

/// Sends keystrokes or pasted text to the shell.
pub async fn terminal_write(session_id: String, home: bool, n: u32, data: String) -> Result<(), String> {
    write(&key(&session_id, home, n), data.into_bytes()).await.map_err(|e| e.to_string())
}

/// Writes off the async workers and outside `TERMS`, on the terminal's own lock.
async fn write(id: &str, bytes: Vec<u8>) -> Result<()> {
    let writer = with(id, |term| Ok(term.writer.clone()))?;
    tokio::task::spawn_blocking(move || {
        let mut writer = writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.write_all(&bytes)?;
        writer.flush()?;
        Ok(())
    })
    .await?
}

/// Sizes the shell's PTY and the agent's screen model to the client's grid.
pub async fn terminal_resize(session_id: String, home: bool, n: u32, rows: u16, cols: u16) -> Result<(), String> {
    let (rows, cols) = (rows.max(2), cols.max(10));
    with(&key(&session_id, home, n), |term| {
        term.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })?;
        term.screen.lock().unwrap_or_else(|e| e.into_inner()).parser.screen_mut().set_size(rows, cols);
        Ok(())
    })
    .map_err(|e| e.to_string())
}

/// Bytes the terminal has sent so far, 0 where none runs or the shell exited,
/// since an open then starts a fresh one counting from 0: where a client
/// that opens it now starts counting what it has parsed.
pub fn end_of(id: &str) -> u64 {
    let terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
    terms.get(id).map_or(0, |t| {
        let s = t.screen.lock().unwrap_or_else(|e| e.into_inner());
        if s.exited.is_some() { 0 } else { s.end }
    })
}

/// Ends the terminal: the shell and everything it started, which the hangup
/// from the master closing reaches.
pub async fn terminal_close(session_id: String, home: bool, n: u32, sink: Sink) -> Result<(), String> {
    let id = key(&session_id, home, n);
    let term = TERMS.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    if let Some(mut term) = term {
        let _ = term.child.kill();
        drop(term);
        let _ = sink.emit("terminal_closed", serde_json::json!({ "terminal": id, "sessionId": session_id, "home": home, "n": n }));
    }
    Ok(())
}

/// Ends every terminal a session holds here, for a session deleted or settled.
pub async fn close_session(session_id: &str, sink: &Sink) {
    let held: Vec<(bool, u32)> = TERMS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .filter(|t| t.session == session_id)
        .map(|t| (t.home, t.n))
        .collect();
    for (home, n) in held {
        let _ = terminal_close(session_id.to_string(), home, n, sink.clone()).await;
    }
}

/// Text as the screen shows it: `lines` from the bottom of scrollback and
/// screen together, or the visible screen alone.
fn screen_text(parser: &mut vt100::Parser, lines: Option<usize>) -> String {
    let rows = parser.screen().size().0 as usize;
    let mut out: Vec<String> = match lines {
        None => parser.screen().rows(0, u16::MAX).collect(),
        Some(_) => {
            // Each page of scrollback in view in turn, top first; the clamp
            // says how deep it goes.
            let screen = parser.screen_mut();
            screen.set_scrollback(usize::MAX);
            let depth = screen.scrollback();
            let mut all = Vec::with_capacity(depth + rows);
            let mut offset = depth;
            loop {
                screen.set_scrollback(offset);
                let take = if offset == 0 { rows } else { rows.min(offset) };
                all.extend(screen.rows(0, u16::MAX).take(take));
                if offset == 0 {
                    break;
                }
                offset = offset.saturating_sub(rows);
            }
            screen.set_scrollback(0);
            all
        }
    };
    for line in &mut out {
        line.truncate(line.trim_end().len());
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    if let Some(n) = lines {
        let from = out.len().saturating_sub(n);
        out.drain(..from);
    }
    out.join("\n")
}

/// Plain text of output the terminal drew, read through a screen of its own
/// tall enough to hold it, so carriage returns and colours fall away as they
/// would on screen.
fn plain(bytes: &[u8], cols: u16) -> String {
    let mut parser = vt100::Parser::new(200, cols, 20_000);
    parser.process(bytes);
    screen_text(&mut parser, Some(usize::MAX))
}

/// The bytes a key name sends.
fn key_bytes(name: &str) -> Result<Vec<u8>> {
    let lower = name.to_ascii_lowercase();
    Ok(match lower.as_str() {
        "enter" | "return" => b"\r".to_vec(),
        "tab" => b"\t".to_vec(),
        "esc" | "escape" => b"\x1b".to_vec(),
        "backspace" => b"\x7f".to_vec(),
        "delete" | "del" => b"\x1b[3~".to_vec(),
        "up" => b"\x1b[A".to_vec(),
        "down" => b"\x1b[B".to_vec(),
        "right" => b"\x1b[C".to_vec(),
        "left" => b"\x1b[D".to_vec(),
        "home" => b"\x1b[H".to_vec(),
        "end" => b"\x1b[F".to_vec(),
        "pageup" => b"\x1b[5~".to_vec(),
        "pagedown" => b"\x1b[6~".to_vec(),
        "space" => b" ".to_vec(),
        _ => {
            let Some(c) = lower.strip_prefix("ctrl-").or_else(|| lower.strip_prefix("ctrl+")).or_else(|| lower.strip_prefix("c-")) else {
                bail!("no key {name}: enter, tab, esc, backspace, delete, up, down, left, right, home, end, pageup, pagedown, space, or ctrl-<letter>");
            };
            match c.as_bytes() {
                [b @ b'a'..=b'z'] => vec![b - b'a' + 1],
                b"[" => vec![0x1b],
                b"\\" => vec![0x1c],
                _ => bail!("no key {name}"),
            }
        }
    })
}

/// Waits for the output to settle: `quiet` with nothing new, after at least
/// something new since `from` — past the line echoing `typed`, where given —
/// or `text` on screen; `timeout` at most. Answers whether it settled rather
/// than ran out.
async fn settle(id: &str, from: u64, quiet: Duration, text: Option<&str>, typed: Option<&str>, timeout: Duration) -> Result<bool> {
    let started = Instant::now();
    let mut last = (from, Instant::now());
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (end, exited, found) = with(id, |term| {
            let mut s = term.screen.lock().unwrap_or_else(|e| e.into_inner());
            let found = text.is_some_and(|t| screen_text(&mut s.parser, None).contains(t));
            Ok((s.end, s.exited.is_some(), found))
        })?;
        if found || exited {
            return Ok(true);
        }
        if end != last.0 {
            last = (end, Instant::now());
        } else if text.is_none() && end > from && last.1.elapsed() >= quiet && past_echo(id, from, typed)? {
            return Ok(true);
        }
        if started.elapsed() >= timeout {
            return Ok(false);
        }
    }
}

/// Whether the terminal drew anything after its echo of `typed`. The echo
/// alone is output, so a command silent for a while before printing read as
/// finished on it.
fn past_echo(id: &str, from: u64, typed: Option<&str>) -> Result<bool> {
    match typed.and_then(|t| t.lines().last()).map(str::trim).filter(|t| !t.is_empty()) {
        Some(typed) => Ok(answers(&since(id, from)?, typed)),
        None => Ok(true),
    }
}

/// Whether `text` goes on past its echo of the line `typed`.
fn answers(text: &str, typed: &str) -> bool {
    // Rows wrap anywhere, so a match looks past whitespace.
    let squash = |s: &str| s.split_whitespace().collect::<String>();
    let typed = squash(typed);
    let tail: String = typed.chars().skip(typed.chars().count().saturating_sub(12)).collect();
    let rows: Vec<String> = text.lines().map(squash).filter(|r| !r.is_empty()).collect();
    let drawn = rows.concat();
    // Of a line that wrapped, only the end is sure to be left.
    let cut = || rows.first().filter(|r| typed.ends_with(*r)).map(String::len);
    let Some(echo) = drawn.find(&tail).map(|at| at + tail.len()).or_else(cut) else {
        // No echo to find (a program reading without one): any output counts.
        return true;
    };
    // fish prints a line it refuses, then puts it back at its prompt.
    let refused = || rows.iter().filter(|r| **r == typed).count() > 1;
    echo < drawn.len() && (!redrawn(text, &typed) || refused())
}

/// Whether `text` ends with `typed` (its whitespace out) at a prompt: typed
/// before the shell was there, a line is echoed by the tty and drawn once more
/// after the prompt.
fn redrawn(text: &str, typed: &str) -> bool {
    let text = text.trim_end();
    let row = text.rfind('\n').map_or(0, |at| at + 1);
    // A right-hand prompt stands off from the line.
    let left = text[row..].rfind("  ").map_or(text, |at| text[..row + at].trim_end());
    [text, left].into_iter().any(|text| {
        let mut chars = text.chars().rev();
        let found = typed.chars().rev().all(|c| chars.find(|d| !d.is_whitespace()) == Some(c));
        // At a row's start it is a program's answer (`cat`), and inside a word
        // the prompt's own: `ls` in `~/tools`.
        found && chars.next().is_some_and(|c| c != '\n' && !c.is_alphanumeric() && !"/-_.".contains(c))
    })
}

/// How long an unnamed step's terminal stays claimed once the step is done:
/// a job typed in is not in front of the shell until it has forked, and till
/// then the terminal reads as idle to the next step.
const CLAIM_GRACE: Duration = Duration::from_secs(2);

/// An unnamed step's hold on its terminal, let go `CLAIM_GRACE` after the
/// step ends, however it ends.
struct Claim(Option<String>);

impl Drop for Claim {
    fn drop(&mut self) {
        let Some(id) = self.0.take() else { return };
        if let Some(term) = TERMS.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id) {
            term.claimed_until = Some(Instant::now() + CLAIM_GRACE);
        }
    }
}

/// The terminal a `dray terminal` step acts on, its number, and the claim
/// held on it. Named, the tab by that name, busy or not. Unnamed, the first
/// idle one no other step holds, or a new one where every one runs something:
/// an agent typing into the reader's dev server would stop it or feed it the
/// command. Chosen, started and claimed under one lock, so two steps at once
/// never share a terminal; `claim` is for a step that types. `home` is a tab
/// the app opened here for a session on another machine, which is only ever
/// named, never opened: the reader opened it, and a new one would be a shell
/// nobody sees.
async fn pick(session_id: &str, home: bool, tab: Option<&str>, claim: bool, sink: &Sink) -> Result<(String, u32, Claim)> {
    let cwd = cwd_of(session_id, home).await;
    let (n, fresh, claim) = {
        let mut terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
        let ns = numbers(&terms, session_id, home);
        let open = || ns.iter().map(|n| tab_name(*n)).collect::<Vec<_>>().join(", ");
        let n = match tab {
            Some(name) => {
                let n = tab_number(name).with_context(|| format!("no tab {name:?}: name one as \"Terminal\" or \"Terminal 2\""))?;
                if !ns.contains(&n) {
                    let held = match ns.is_empty() {
                        true => "it has no terminals".to_string(),
                        false => format!("its terminals: {}", open()),
                    };
                    bail!("no tab {:?} open in this session; {held}", tab_name(n));
                }
                n
            }
            None if home => bail!("session {session_id} runs on another machine; name one of its tabs here with --tab: {}", open()),
            None => {
                let now = Instant::now();
                let free = |t: &mut Term| t.claimed_until.is_none_or(|until| until <= now) && !busy(t);
                let idle = ns.iter().copied().find(|n| terms.get_mut(&key(session_id, false, *n)).is_some_and(free));
                idle.unwrap_or_else(|| free_number(&ns))
            }
        };
        let fresh = start(&mut terms, session_id, home, n, &cwd, None, sink)?;
        let id = key(session_id, home, n);
        let claim = (claim && tab.is_none()).then(|| {
            if let Some(term) = terms.get_mut(&id) {
                term.claimed_until = Some(Instant::now() + Duration::from_secs(3600));
            }
            id.clone()
        });
        (n, fresh, Claim(claim))
    };
    if fresh {
        started(session_id, home, n, sink);
    }
    Ok((key(session_id, home, n), n, claim))
}

/// `dray terminal list`: each of the session's terminals of a kind here,
/// each as "Terminal 2\tidle" or "Terminal 2\tbusy: node".
fn list(session_id: &str, home: bool) -> Vec<String> {
    let held: Vec<(u32, Option<Option<u32>>)> = {
        let mut terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
        let ns = numbers(&terms, session_id, home);
        ns.into_iter().map(|n| (n, terms.get_mut(&key(session_id, home, n)).and_then(front))).collect()
    };
    // Named outside the lock: reading the process table spawns `ps`.
    held.into_iter()
        .map(|(n, front)| {
            let state = match front {
                Some(pid) => format!("busy: {}", pid.and_then(crate::local_servers::program_name).unwrap_or_else(|| "something".into())),
                None => "idle".into(),
            };
            format!("{}\t{state}", tab_name(n))
        })
        .collect()
}

/// What `list` prints where a session has no terminal anywhere.
const NONE_OPEN: &str = "no terminals open";

/// `dray terminal`: one of the session's terminals. Its own, opened first
/// where none fits, or one the app opened on another machine in its row,
/// reached through that machine (#2348). A session this index lacks is
/// such a row's here: answered from the home tabs keyed on it, never opened.
pub async fn answer_cli(request: TerminalRequest, sink: &Sink) -> Result<Response> {
    // The caller's session as it stands, the id the app keys a bot row's tab
    // on; a bot's browser owner is its oldest chat, which no row shows.
    let session_id = request.session_id.clone();
    if crate::store::get_session_index_item(&session_id).await?.is_none() {
        if numbers(&TERMS.lock().unwrap_or_else(|e| e.into_inner()), &session_id, true).is_empty() {
            bail!("no session {session_id}");
        }
        return step(request, true, sink).await;
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    {
        use crate::orchestration::elsewhere;
        if let Some((tab, machine)) = request.tab.as_deref().and_then(on_machine) {
            let step = TerminalRequest { tab: Some(tab.to_string()), ..request.clone() };
            return elsewhere::terminal_step(machine, step).await;
        }
        if matches!(request.action, TerminalAction::List) {
            let mut lines = list(&session_id, false);
            let (theirs, unasked) = elsewhere::terminals(&session_id).await;
            lines.extend(theirs);
            let mut output = if lines.is_empty() { NONE_OPEN.to_string() } else { lines.join("\n") };
            output.push_str(&unasked_note(&unasked));
            return Ok(Response::Terminal { output, tab: None });
        }
    }
    step(request, false, sink).await
}

/// What `list` adds for the machines it could not ask, each (name, why), so
/// a tab missing there never reads as no tab at all.
#[cfg_attr(not(any(feature = "serve", feature = "desktop")), allow(dead_code))]
fn unasked_note(unasked: &[(String, String)]) -> String {
    if unasked.is_empty() {
        return String::new();
    }
    let named: Vec<String> = unasked.iter().map(|(name, why)| format!("{name} ({why})")).collect();
    let cure = match unasked.iter().any(|(_, why)| why == "turned off") {
        true => "Try again, or turn one back on with `dray machine connect <name>`.",
        false => "Try again.",
    };
    format!("\n\nCould not ask {}, so any tab there is missing from this list. {cure}", named.join(", "))
}

/// [`answer_cli`] on a terminal here: the session's own, or a `home` one.
async fn step(request: TerminalRequest, home: bool, sink: &Sink) -> Result<Response> {
    let session_id = request.session_id;
    if matches!(request.action, TerminalAction::List) {
        let lines = list(&session_id, home);
        let output = if lines.is_empty() { NONE_OPEN.to_string() } else { lines.join("\n") };
        return Ok(Response::Terminal { output, tab: None });
    }
    let types = matches!(request.action, TerminalAction::Run { .. } | TerminalAction::Type { .. } | TerminalAction::Press { .. });
    let (id, n, _claim) = pick(&session_id, home, request.tab.as_deref(), types, sink).await?;
    let tab = tab_name(n);
    let end_of = |id: &str| with(id, |t| Ok(t.screen.lock().unwrap_or_else(|e| e.into_inner()).end));
    let output = match request.action {
        TerminalAction::Read { lines } => with(&id, |term| {
            let mut s = term.screen.lock().unwrap_or_else(|e| e.into_inner());
            let mut text = screen_text(&mut s.parser, lines);
            if let Some(code) = s.exited {
                text.push_str(&format!("\n[exited {code}]"));
            }
            Ok(text)
        })?,
        TerminalAction::Type { text, enter } => {
            write(&id, text.into_bytes()).await?;
            if enter {
                write(&id, b"\r".to_vec()).await?;
            }
            String::new()
        }
        TerminalAction::Press { key } => {
            write(&id, key_bytes(&key)?).await?;
            String::new()
        }
        TerminalAction::Run { command, timeout_ms } => {
            let from = end_of(&id)?;
            write(&id, format!("{command}\r").into_bytes()).await?;
            let timeout = Duration::from_millis(timeout_ms.unwrap_or(30_000));
            let settled = settle(&id, from, Duration::from_millis(800), None, Some(&command), timeout).await?;
            let mut text = since(&id, from)?;
            if !settled {
                text.push_str(&format!(
                    "\n[still running in {tab}: `dray terminal read --tab \"{tab}\"` to look again, `dray terminal press ctrl-c --tab \"{tab}\"` to stop it]"
                ));
            }
            text
        }
        TerminalAction::Wait { text, timeout_ms } => {
            let from = end_of(&id)?;
            let timeout = Duration::from_millis(timeout_ms.unwrap_or(30_000));
            if !settle(&id, from, Duration::from_millis(800), text.as_deref(), None, timeout).await? {
                bail!("timed out after {}ms", timeout.as_millis());
            }
            with(&id, |term| Ok(screen_text(&mut term.screen.lock().unwrap_or_else(|e| e.into_inner()).parser, None)))?
        }
        TerminalAction::List => unreachable!("answered above"),
    };
    Ok(Response::Terminal { output, tab: Some(tab) })
}

/// What the terminal drew after offset `from`, as plain text. Bytes not yet
/// sent count: `settle` looks for text on the screen, which holds them already.
fn since(id: &str, from: u64) -> Result<String> {
    with(id, |term| {
        let s = term.screen.lock().unwrap_or_else(|e| e.into_inner());
        let at = s.sent().saturating_sub((s.end - from) as usize);
        Ok(plain(&s.tail[at..], s.parser.screen().size().1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_split_character_waits_for_its_end() {
        let mut carry = Vec::new();
        let euro = "€".as_bytes();
        assert_eq!(take_utf8(&mut carry, &[b'a', euro[0]]), "a");
        assert_eq!(take_utf8(&mut carry, &euro[1..]), "€");
        assert!(carry.is_empty());
    }

    #[test]
    fn plain_drops_colour_and_carriage_returns() {
        let text = plain(b"\x1b[31mred\x1b[0m\r\nfoo\rbar\r\n", 80);
        assert_eq!(text, "red\nbar");
    }

    #[test]
    fn screen_text_reads_scrollback_in_order() {
        let mut parser = vt100::Parser::new(3, 20, 100);
        for i in 0..10 {
            parser.process(format!("line {i}\r\n").as_bytes());
        }
        let all = screen_text(&mut parser, Some(usize::MAX));
        let want: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
        assert_eq!(all, want.join("\n"));
        assert_eq!(screen_text(&mut parser, Some(2)), "line 8\nline 9");
        assert_eq!(screen_text(&mut parser, None), "line 8\nline 9");
    }

    #[test]
    fn keys_map_to_their_bytes() {
        assert_eq!(key_bytes("ctrl-c").unwrap(), vec![3]);
        assert_eq!(key_bytes("Enter").unwrap(), b"\r".to_vec());
        assert!(key_bytes("hyper").is_err());
    }

    #[tokio::test]
    async fn a_shell_runs_and_answers() {
        let sink = Sink::new(|_, _| {});
        let session = format!("test-{}", uuid::Uuid::new_v4());
        let id = key(&session, true, 1);
        let term = spawn(&id, &session, true, 1, &home_dir(), (24, 80), &sink).unwrap();
        TERMS.lock().unwrap().insert(id.clone(), term);
        // What each shell prints is in no command, so an echo never passes for it.
        #[cfg(unix)]
        let shells = [(None::<&str>, "echo dray-$((40+2))", "dray-42", "sleep 1; echo late-$((1+1))", "late-2")];
        #[cfg(windows)]
        let shells = [
            (None, "echo dray-%OS%", "dray-Windows_NT", "ping -n 2 127.0.0.1 >nul & echo late-%OS%", "late-Windows_NT"),
            (Some("powershell -NoLogo -NoProfile"), "\"dray-$(40+2)\"", "dray-42", "Start-Sleep 1; \"late-$(1+1)\"", "late-2"),
        ];
        for (enter, quick, quick_answer, slow, slow_answer) in shells {
            if let Some(shell) = enter {
                let from = snapshot_end(&id);
                write(&id, format!("{shell}\r").into_bytes()).await.unwrap();
                assert!(settle(&id, from, Duration::from_millis(500), Some("PS "), None, Duration::from_secs(30)).await.unwrap(), "{shell}");
            }
            let from = snapshot_end(&id);
            write(&id, format!("{quick}\r").into_bytes()).await.unwrap();
            assert!(settle(&id, from, Duration::from_millis(500), Some(quick_answer), None, Duration::from_secs(10)).await.unwrap(), "{quick}");
            assert!(since(&id, from).unwrap().contains(quick_answer), "{quick}");
            // Silent longer than the quiet window: the echo alone must not settle it.
            let from = snapshot_end(&id);
            write(&id, format!("{slow}\r").into_bytes()).await.unwrap();
            assert!(settle(&id, from, Duration::from_millis(300), None, Some(slow), Duration::from_secs(10)).await.unwrap(), "{slow}");
            let text = since(&id, from).unwrap();
            assert!(text.contains(slow_answer), "{slow}: {text:?}");
        }
        with(&id, |t| {
            let asked = t.screen.lock().unwrap().tail.windows(CURSOR_QUERY.len()).any(|w| w == CURSOR_QUERY);
            assert!(!asked, "a tab replaying it would answer again");
            Ok(())
        })
        .unwrap();
        terminal_close(session, true, 1, sink).await.unwrap();
        assert!(TERMS.lock().unwrap().get(&id).is_none());
    }

    #[test]
    fn an_echo_is_no_answer() {
        let typed = "sleep 1; echo late-$((1+1))";
        for (text, done) in [
            ("sleep 1; echo late-$((1+1))", false),
            ("sleep 1; echo late-$((1+1))\nlate-2\n~$", true),
            // Typed before the prompt: the tty's echo, then the shell's.
            ("sleep 1; echo late-$((1+1))\n~$", true),
            ("sleep 1; echo late-$((1+1))\n~$ sleep 1; echo late-$((1+1))", false),
            ("sleep 1; echo late-$((1+1))\nWelcome\n~$ sleep 1; echo late-$((1+1))   12:30", false),
            ("sleep 1; echo late-$((1+1))\n~$ sleep 1; echo late-$((1+1))\nlate-2\n~$", true),
            // Wrapped inside its end, and what zsh leaves of a wrapped line.
            ("sleep 1; echo late-$((1\n+1))", false),
            ("+1))", false),
            ("+1))\nlate-2\n~$", true),
            // fish quotes a line it refuses, then puts it back at the prompt.
            ("sleep 1; echo late-$((1+1))\nfish: no\nsleep 1; echo late-$((1+1))\n ^\n~> sleep 1; echo late-$((1+1))", true),
            // A program that echoes nothing.
            ("thanks", true),
        ] {
            assert_eq!(answers(text, typed), done, "{text:?}");
        }
        for (text, typed, done) in [
            ("hello\nhello", "hello", true),
            // A finished command's name inside the prompt that follows.
            ("ls\n~/tools$", "ls", true),
            ("ls\n➜  tools", "ls", true),
            ("ls\n~/x/ls $", "ls", true),
            ("make\n~/cmake$ make", "make", false),
            ("make all\n➜  dray make all", "make all", false),
            ("make  all\nPS C:\\>make  all", "make  all", false),
        ] {
            assert_eq!(answers(text, typed), done, "{text:?}");
        }
    }

    /// What `settle` finds on the screen, `since` answers, sent or not.
    #[tokio::test]
    async fn output_not_yet_sent_is_answered() {
        let sink = Sink::new(|_, _| {});
        let session = format!("test-{}", uuid::Uuid::new_v4());
        let id = key(&session, true, 1);
        let term = spawn(&id, &session, true, 1, &home_dir(), (24, 80), &sink).unwrap();
        TERMS.lock().unwrap().insert(id.clone(), term);
        let from = snapshot_end(&id);
        with(&id, |t| {
            let mut s = t.screen.lock().unwrap();
            s.parser.process(b"unsent-42");
            s.tail.extend_from_slice(b"unsent-42");
            s.pending.extend_from_slice(b"unsent-42");
            Ok(())
        })
        .unwrap();
        assert!(since(&id, from).unwrap().contains("unsent-42"));
        close_session(&session, &sink).await;
    }

    #[test]
    fn tabs_are_named_and_numbered() {
        assert_eq!(key("s", false, 1), "s");
        assert_eq!(key("s", true, 1), "s:home");
        assert_eq!(key("s", false, 3), "s#3");
        assert_eq!(key("s", true, 2), "s:home#2");
        assert_eq!((tab_name(1), tab_name(2)), ("Terminal".to_string(), "Terminal 2".to_string()));
        for (name, n) in [("Terminal", Some(1)), ("terminal 2", Some(2)), (" Terminal  12 ", Some(12)), ("3", Some(3))] {
            assert_eq!(tab_number(name), n, "{name}");
        }
        for name in ["Terminal 0", "Term", "Browser", "Terminal two"] {
            assert_eq!(tab_number(name), None, "{name}");
        }
        assert_eq!(free_number(&[]), 1);
        assert_eq!(free_number(&[1, 2, 4]), 3);
    }

    /// A shell at its prompt is idle; one running a program in front is busy
    /// until the program ends.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_running_program_makes_its_terminal_busy() {
        let sink = Sink::new(|_, _| {});
        let session = format!("test-{}", uuid::Uuid::new_v4());
        let id = key(&session, false, 2);
        let term = spawn(&id, &session, false, 2, &home_dir(), (24, 80), &sink).unwrap();
        TERMS.lock().unwrap().insert(id.clone(), term);
        let busy_now = || busy(TERMS.lock().unwrap().get_mut(&id).unwrap());
        let from = snapshot_end(&id);
        write(&id, b"echo ready-$((1+1))\r".to_vec()).await.unwrap();
        assert!(settle(&id, from, Duration::from_millis(300), Some("ready-2"), None, Duration::from_secs(10)).await.unwrap());
        assert!(!busy_now());
        write(&id, b"sleep 30\r".to_vec()).await.unwrap();
        let started = Instant::now();
        while !busy_now() && started.elapsed() < Duration::from_secs(5) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(busy_now());
        assert_eq!(list(&session, false), ["Terminal 2\tbusy: sleep"]);
        write(&id, vec![3]).await.unwrap();
        let started = Instant::now();
        while busy_now() && started.elapsed() < Duration::from_secs(5) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!busy_now());
        assert_eq!(list(&session, false), ["Terminal 2\tidle"]);
        close_session(&session, &sink).await;
        assert!(numbers(&TERMS.lock().unwrap(), &session, false).is_empty());
    }

    /// Two unnamed steps at once take two terminals, and one that just typed
    /// holds its terminal a moment after, before the job shows as busy.
    #[tokio::test]
    async fn steps_at_once_never_share_a_terminal() {
        let sink = Sink::new(|_, _| {});
        let session = format!("test-{}", uuid::Uuid::new_v4());
        let (a, b) = tokio::join!(pick(&session, false, None, true, &sink), pick(&session, false, None, true, &sink));
        let ((a, na, claim_a), (b, nb, claim_b)) = (a.unwrap(), b.unwrap());
        assert_ne!(a, b);
        let mut ns = [na, nb];
        ns.sort_unstable();
        assert_eq!(ns, [1, 2]);
        drop((claim_a, claim_b));
        let (_, n, _) = pick(&session, false, None, false, &sink).await.unwrap();
        assert_eq!(n, 3, "both are held for the grace after their steps");
        let (_, n, _) = pick(&session, false, Some("Terminal 2"), true, &sink).await.unwrap();
        assert_eq!(n, 2, "a named step takes its tab, held or not");
        close_session(&session, &sink).await;
    }

    #[test]
    fn a_tab_elsewhere_names_its_machine() {
        assert_eq!(on_machine("Terminal 2 on mac"), Some(("Terminal 2", "mac")));
        assert_eq!(on_machine("Terminal on Yogesh's Mac"), Some(("Terminal", "Yogesh's Mac")));
        assert_eq!(on_machine(&elsewhere_name("Terminal 3", "bot on vps")), Some(("Terminal 3", "bot on vps")));
        assert_eq!(on_machine("Terminal 2"), None);
        assert_eq!(on_machine("Terminal on "), None);
        assert_eq!(on_machine("Dev server on mac"), None);
    }

    #[test]
    fn a_machine_not_asked_is_named() {
        assert_eq!(unasked_note(&[]), "");
        let down = [("mac".to_string(), "did not answer in time".to_string())];
        assert_eq!(unasked_note(&down), "\n\nCould not ask mac (did not answer in time), so any tab there is missing from this list. Try again.");
        let off = [("pc".to_string(), "turned off".to_string()), down[0].clone()];
        let note = unasked_note(&off);
        assert!(note.contains("pc (turned off), mac (did not answer in time)"), "{note}");
        assert!(note.ends_with("`dray machine connect <name>`."), "{note}");
    }

    /// A session this index lacks is a row on another machine: its tabs
    /// here are read and named, never opened anew.
    #[tokio::test]
    async fn a_session_elsewhere_reaches_its_tabs_here() {
        let sink = Sink::new(|_, _| {});
        let session = format!("test-{}", uuid::Uuid::new_v4());
        let ask = |action: TerminalAction, tab: Option<&str>| TerminalRequest {
            session_id: session.clone(),
            action,
            tab: tab.map(str::to_string),
        };
        let err = answer_cli(ask(TerminalAction::List, None), &sink).await.unwrap_err();
        assert_eq!(err.to_string(), format!("no session {session}"), "none held here");
        ensure(&session, true, 1, None, &sink).await.unwrap();
        let Response::Terminal { output, .. } = answer_cli(ask(TerminalAction::List, None), &sink).await.unwrap() else {
            panic!("a list answers a terminal")
        };
        assert_eq!(output, "Terminal\tidle");
        let unnamed = answer_cli(ask(TerminalAction::Read { lines: None }, None), &sink).await.unwrap_err();
        assert!(unnamed.to_string().contains("--tab: Terminal"), "{unnamed}");
        let Response::Terminal { tab, .. } =
            answer_cli(ask(TerminalAction::Read { lines: None }, Some("Terminal")), &sink).await.unwrap()
        else {
            panic!("a read answers a terminal")
        };
        assert_eq!(tab.as_deref(), Some("Terminal"));
        assert!(answer_cli(ask(TerminalAction::Read { lines: None }, Some("Terminal 2")), &sink).await.is_err());
        assert_eq!(numbers(&TERMS.lock().unwrap(), &session, true), [1], "nothing opened");
        close_session(&session, &sink).await;
    }

    fn snapshot_end(id: &str) -> u64 {
        with(id, |t| Ok(t.screen.lock().unwrap().end)).unwrap()
    }
}
