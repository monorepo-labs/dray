//! Terminals (#1988): a shell in a pseudo-terminal on this server, one per
//! session in its own directory and one per session at this machine's home.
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
    cwd: String,
    writer: Box<dyn Write + Send>,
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

/// The terminal's key: the session's own, or the one at home.
pub fn key(session_id: &str, home: bool) -> String {
    if home {
        format!("{session_id}:home")
    } else {
        session_id.to_string()
    }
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

fn spawn(id: &str, session_id: &str, cwd: &str, size: (u16, u16), sink: &Sink) -> Result<Term> {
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
    let writer = pair.master.take_writer()?;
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
    let (shared, woken) = (screen.clone(), wake.clone());
    std::thread::Builder::new().name(format!("terminal {id} read")).spawn(move || {
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            s.parser.process(&buf[..n]);
            s.tail.extend_from_slice(&buf[..n]);
            if s.tail.len() > TAIL {
                let cut = s.tail.len() - TAIL;
                s.tail.drain(..cut);
            }
            s.pending.extend_from_slice(&buf[..n]);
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
        let code = exit_code(&id);
        shared.lock().unwrap_or_else(|e| e.into_inner()).exited = Some(code);
        let _ = sink.emit("terminal_exit", serde_json::json!({ "terminal": id, "code": code }));
    })?;
    Ok(Term { cwd: cwd.to_string(), writer, master: pair.master, child, screen })
}

/// The shell's exit code once its output has closed; -1 where it was killed.
fn exit_code(id: &str) -> i32 {
    let mut terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(term) = terms.get_mut(id) else { return -1 };
    for _ in 0..20 {
        if let Ok(Some(status)) = term.child.try_wait() {
            return status.exit_code() as i32;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    -1
}

/// Starts the terminal where none runs or the last one exited, and answers
/// whether it was new. `size` is rows, cols.
async fn ensure(session_id: &str, home: bool, size: Option<(u16, u16)>, sink: &Sink) -> Result<(String, bool)> {
    let id = key(session_id, home);
    {
        let mut terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(term) = terms.get(&id) {
            if term.screen.lock().unwrap_or_else(|e| e.into_inner()).exited.is_none() {
                return Ok((id, false));
            }
            terms.remove(&id);
        }
    }
    let cwd = cwd_of(session_id, home).await;
    let term = spawn(&id, session_id, &cwd, size.unwrap_or(DEFAULT_SIZE), sink)?;
    TERMS.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), term);
    // Every client puts a tab up for it, an agent's opening included.
    let _ = sink.emit("terminal_started", serde_json::json!({ "terminal": id, "sessionId": session_id, "home": home }));
    Ok((id, true))
}

fn with<T>(id: &str, f: impl FnOnce(&mut Term) -> Result<T>) -> Result<T> {
    let mut terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
    let term = terms.get_mut(id).ok_or_else(|| anyhow!("no terminal open"))?;
    f(term)
}

/// Opens or attaches to a session's terminal (`home`: the one at this
/// machine's home) and answers what it drew so far. `rows`/`cols` size a new
/// one, and resize one already running.
pub async fn terminal_open(session_id: String, home: bool, rows: u16, cols: u16, sink: Sink) -> Result<Snapshot, String> {
    let size = (rows.max(2), cols.max(10));
    let (id, fresh) = ensure(&session_id, home, Some(size), &sink).await.map_err(|e| format!("{e:#}"))?;
    if !fresh {
        terminal_resize(session_id, home, rows, cols).await?;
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

pub async fn terminal_write(session_id: String, home: bool, data: String) -> Result<(), String> {
    write(&key(&session_id, home), data.as_bytes()).map_err(|e| e.to_string())
}

fn write(id: &str, bytes: &[u8]) -> Result<()> {
    with(id, |term| {
        term.writer.write_all(bytes)?;
        term.writer.flush()?;
        Ok(())
    })
}

pub async fn terminal_resize(session_id: String, home: bool, rows: u16, cols: u16) -> Result<(), String> {
    let (rows, cols) = (rows.max(2), cols.max(10));
    with(&key(&session_id, home), |term| {
        term.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })?;
        term.screen.lock().unwrap_or_else(|e| e.into_inner()).parser.screen_mut().set_size(rows, cols);
        Ok(())
    })
    .map_err(|e| e.to_string())
}

/// Bytes the terminal has sent so far, 0 where none runs: where a client
/// that opens it now starts counting what it has parsed.
pub fn end_of(id: &str) -> u64 {
    let terms = TERMS.lock().unwrap_or_else(|e| e.into_inner());
    terms.get(id).map_or(0, |t| t.screen.lock().unwrap_or_else(|e| e.into_inner()).end)
}

/// Ends the terminal: the shell and everything it started, which the hangup
/// from the master closing reaches.
pub async fn terminal_close(session_id: String, home: bool, sink: Sink) -> Result<(), String> {
    let id = key(&session_id, home);
    let term = TERMS.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    if let Some(mut term) = term {
        let _ = term.child.kill();
        drop(term);
        let _ = sink.emit("terminal_closed", serde_json::json!({ "terminal": id }));
    }
    Ok(())
}

/// Ends both of a session's terminals, for a session deleted or settled.
pub async fn close_session(session_id: &str, sink: &Sink) {
    for home in [false, true] {
        let _ = terminal_close(session_id.to_string(), home, sink.clone()).await;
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
/// something new since `from`, or `text` on screen; `timeout` at most.
/// Answers whether it settled rather than ran out.
async fn settle(id: &str, from: u64, quiet: Duration, text: Option<&str>, timeout: Duration) -> Result<bool> {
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
        } else if text.is_none() && end > from && last.1.elapsed() >= quiet {
            return Ok(true);
        }
        if started.elapsed() >= timeout {
            return Ok(false);
        }
    }
}

/// `dray terminal`: the session's own terminal, opened first where none runs.
/// Never a home one: those belong to the New task page, not to a task.
pub async fn answer_cli(request: TerminalRequest, sink: &Sink) -> Result<Response> {
    let session_id = crate::bots::browser_owner(&request.session_id).await;
    crate::store::get_session_index_item(&session_id).await?.with_context(|| format!("no session {session_id}"))?;
    let (id, _) = ensure(&session_id, false, None, sink).await?;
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
            write(&id, text.as_bytes())?;
            if enter {
                write(&id, b"\r")?;
            }
            String::new()
        }
        TerminalAction::Press { key } => {
            write(&id, &key_bytes(&key)?)?;
            String::new()
        }
        TerminalAction::Run { command, timeout_ms } => {
            let from = end_of(&id)?;
            write(&id, command.as_bytes())?;
            write(&id, b"\r")?;
            let settled =
                settle(&id, from, Duration::from_millis(800), None, Duration::from_millis(timeout_ms.unwrap_or(30_000))).await?;
            let mut text = since(&id, from)?;
            if !settled {
                text.push_str("\n[still running: `dray terminal read` to look again, `dray terminal press ctrl-c` to stop it]");
            }
            text
        }
        TerminalAction::Wait { text, timeout_ms } => {
            let from = end_of(&id)?;
            let timeout = Duration::from_millis(timeout_ms.unwrap_or(30_000));
            if !settle(&id, from, Duration::from_millis(800), text.as_deref(), timeout).await? {
                bail!("timed out after {}ms", timeout.as_millis());
            }
            with(&id, |term| Ok(screen_text(&mut term.screen.lock().unwrap_or_else(|e| e.into_inner()).parser, None)))?
        }
    };
    Ok(Response::Terminal { output })
}

/// What the terminal drew after offset `from`, as plain text.
fn since(id: &str, from: u64) -> Result<String> {
    with(id, |term| {
        let s = term.screen.lock().unwrap_or_else(|e| e.into_inner());
        let new = (s.end - from) as usize;
        let whole = s.sent();
        let at = whole.saturating_sub(new);
        Ok(plain(&s.tail[at..whole], s.parser.screen().size().1))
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
        let id = key(&session, true);
        let term = spawn(&id, &session, &home_dir(), (24, 80), &sink).unwrap();
        TERMS.lock().unwrap().insert(id.clone(), term);
        let from = snapshot_end(&id);
        write(&id, b"echo dray-$((40+2))\r").unwrap();
        assert!(settle(&id, from, Duration::from_millis(500), Some("dray-42"), Duration::from_secs(10)).await.unwrap());
        assert!(since(&id, from).unwrap().contains("dray-42"));
        terminal_close(session, true, sink).await.unwrap();
        assert!(TERMS.lock().unwrap().get(&id).is_none());
    }

    fn snapshot_end(id: &str) -> u64 {
        with(id, |t| Ok(t.screen.lock().unwrap().end)).unwrap()
    }
}
