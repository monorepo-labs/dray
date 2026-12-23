//! A session's last turns as the panel draws them: its events cut down to
//! what those turns show, joined into turns as the iOS app and the Mac island
//! join them (`Transcript.swift`, `BotTranscript.swift`), and what is held of
//! each session between reads.

use crate::tools;
use gpui::SharedString;
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// One logged event, holding only what a turn draws: a tool's input and
/// output are megabytes the panel never shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub id: SharedString,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Prompt { text: SharedString, images: Vec<SharedString>, queued: bool, kickoff: bool, from: Option<From> },
    Text(SharedString),
    Call { call: SharedString, name: SharedString, summary: Option<SharedString>, sends: Vec<Send> },
    Result { call: SharedString, failed: bool, routine: bool, images: Vec<SharedString>, bots: Vec<SharedString> },
    Error,
    End { failed: bool, text: Option<SharedString> },
}

/// Who relayed a prompt: a bot, or a session.
#[derive(Clone, Debug, PartialEq)]
pub struct From {
    pub title: SharedString,
    pub session: SharedString,
    pub bot: Option<SharedString>,
    /// Sent with `--ask`: the reply is passed back to it.
    pub ask: bool,
}

/// A `dray … send` in a command: who to, by a bot's name or id or a session's id.
#[derive(Clone, Debug, PartialEq)]
pub struct Send {
    pub to: SharedString,
    pub bot: bool,
}

/// A bot that asked this one something with `dray bot send --ask`.
#[derive(Clone, Debug, PartialEq)]
pub struct Asker {
    pub bot: SharedString,
    pub title: SharedString,
}

/// A prompt held until the running turn reaches a boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct Queued {
    pub id: String,
    pub text: SharedString,
    pub files: usize,
}

fn text(v: &Value, key: &str) -> Option<SharedString> {
    v.get(key)?.as_str().map(|s| s.to_string().into())
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Where each picture is: its path on this computer, or its URL.
fn images(v: &Value) -> Vec<SharedString> {
    let list = v.get("images").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(|i| text(i, "path").or_else(|| text(i, "url"))).collect()
}

/// `None` for the many events a turn draws nothing of, a subagent's among them.
pub fn event(v: &Value) -> Option<Event> {
    if v.get("subagent").is_some_and(|s| !s.is_null()) {
        return None;
    }
    let p = v.get("payload")?;
    let what = match p.get("type")?.as_str()? {
        "user_message" => {
            let from = p.get("from").filter(|f| f.is_object()).and_then(|f| {
                let (session, bot) = (text(f, "sessionId"), text(f, "botId"));
                (session.is_some() || bot.is_some()).then(|| From {
                    title: text(f, "title").unwrap_or_default(),
                    session: session.unwrap_or_default(),
                    bot,
                    ask: flag(f, "ask"),
                })
            });
            let said = p.get("text")?.as_str()?;
            What::Prompt {
                text: from.as_ref().map_or(said, |f| strip_sender(said, f)).to_string().into(),
                images: images(p),
                queued: flag(p, "queued"),
                kickoff: flag(p, "kickoff"),
                from,
            }
        }
        "assistant_text" => What::Text(text(p, "text").filter(|t| !t.trim().is_empty())?),
        "tool_call_started" => {
            let name = text(p, "name")?;
            let none = Value::Null;
            let input = p.get("input").unwrap_or(&none);
            let summary = if name.starts_with("mcp__") {
                tools::mcp_summary(&name)
            } else {
                let kind = p.get("toolType").and_then(Value::as_str).unwrap_or("other");
                p.get("title").and_then(Value::as_str).map(str::to_string).or_else(|| tools::summary(&name, kind, input))
            };
            What::Call {
                call: text(p, "callId")?,
                // Its first line, as the row draws no other.
                summary: summary.map(|s| s.split('\n').find(|l| !l.is_empty()).unwrap_or_default().to_string().into()),
                sends: command(input).filter(|c| c.contains("dray")).map(|c| sends(&c)).unwrap_or_default(),
                name,
            }
        }
        "tool_call_completed" => {
            let result = p.get("result")?;
            let said = result.get("text").and_then(Value::as_str).unwrap_or_default();
            What::Result {
                call: text(p, "callId")?,
                failed: flag(result, "isError"),
                routine: tools::is_routine_error(said),
                images: images(result),
                bots: BOT_SENT.captures_iter(said).map(|c| c[1].to_lowercase().into()).collect(),
            }
        }
        "error" => What::Error,
        "turn_completed" => {
            let stop = p.get("stopReason").and_then(Value::as_str).unwrap_or_default();
            What::End {
                failed: p.get("status").and_then(Value::as_str) == Some("error") && !stop.starts_with("aborted"),
                text: text(p, "finalText"),
            }
        }
        _ => return None,
    };
    Some(Event { id: text(v, "id")?, what })
}

/// The prompts one session holds, off `queue_changed` or `live_state`.
pub fn queued(v: &Value) -> Option<(String, Vec<Queued>)> {
    let list = v.get("queued")?.as_array()?;
    let one = |q: &Value| {
        let files = q.get("attachmentPaths").and_then(Value::as_array).map_or(0, Vec::len);
        Some(Queued { id: q.get("id")?.as_str()?.into(), text: text(q, "text")?, files })
    };
    Some((v.get("sessionId")?.as_str()?.to_string(), list.iter().filter_map(one).collect()))
}

/// A relayed prompt opens with a line for the receiving agent; the bubble
/// drops it. Rebuilt as `relay.ts` does up to the sender's id, and read to the
/// line's end after it, where the machine and an ask's note sit.
fn strip_sender<'a>(said: &'a str, from: &From) -> &'a str {
    let who = format!("the Dray {} \"{}\" ({})", if from.bot.is_some() { "bot" } else { "session" }, from.title, from.session);
    for opening in ["[message from ", "[reply from "] {
        let Some(rest) = said.strip_prefix(opening).and_then(|r| r.strip_prefix(who.as_str())) else { continue };
        let known = ["]\n\n", " on ", "; ", " to your question"].iter().any(|k| rest.starts_with(k));
        return rest.split_once("]\n\n").filter(|_| known).map_or(said, |(_, words)| words);
    }
    said
}

/// What `dray bot send` prints, in `apps/cli/src/bot.rs`.
static BOT_SENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?im)^(?:Sent to|Queued for) bot ".*" \(([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\)\.$"#).unwrap()
});

/// A Bash call's command: a string, or argv joined.
fn command(input: &Value) -> Option<String> {
    match input.get("command")? {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => Some(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => None,
    }
}

/// Every `dray session send` and `dray bot send` in one command, with who to.
/// A session send to anything but an id — a loop's `"$id"` — is skipped.
fn sends(cmd: &str) -> Vec<Send> {
    let plain = unquoted(cmd);
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    for (at, found) in plain.windows(5).enumerate() {
        let starts = at == 0 || !word(plain[at - 1]);
        if !starts || !found.starts_with(b"dray") || !matches!(found[4], b' ' | b'\t') {
            continue;
        }
        let Some(words) = dray_words(cmd, at + 4) else { continue };
        let is = |n: usize, w: &str| words.get(n).is_some_and(|x| x == w);
        let bot = is(0, "bot");
        // `dray send` is `dray session send` spelled short.
        let path = if is(0, "send") {
            1
        } else if (bot || is(0, "session")) && is(1, "send") {
            2
        } else {
            continue;
        };
        // No message after the target is no send.
        if words.len() < path + 2 {
            continue;
        }
        let to = &words[path];
        let id = to.len() >= 8 && !to.starts_with('-') && to.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        if bot || id {
            out.push(Send { to: to.clone().into(), bot });
        }
    }
    out
}

/// `cmd` with every quoted string, escape and heredoc blanked to spaces, byte
/// for byte, so a `dray … send` spelled inside a message is never read as a command.
fn unquoted(cmd: &str) -> Vec<u8> {
    let s = cmd.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut docs: Vec<String> = Vec::new();
    let mut i = 0;
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| out.extend(s[from..to.min(s.len())].iter().map(|b| if *b == b'\n' { b'\n' } else { b' ' }));
    while i < s.len() {
        let end = match s[i] {
            b'<' if let Some((word, len)) = heredoc(s, i) => {
                docs.push(word);
                i + len
            }
            b'\n' if !docs.is_empty() => {
                // Unclosed, bash reads the body to the end of input and runs none of it.
                let mut at = i + 1;
                for word in docs.drain(..) {
                    while at < s.len() {
                        let line = s[at..].iter().position(|b| *b == b'\n').map_or(s.len(), |n| at + n);
                        let closes = s[at..line].trim_ascii() == word.as_bytes();
                        at = (line + 1).min(s.len());
                        if closes {
                            break;
                        }
                    }
                }
                at
            }
            b'\\' => i + 2,
            b'\'' => s[i + 1..].iter().position(|b| *b == b'\'').map_or(s.len(), |n| i + n + 2),
            b'"' => {
                let mut j = i + 1;
                while j < s.len() && s[j] != b'"' {
                    j += if s[j] == b'\\' { 2 } else { heredoc_in_quotes(s, j).unwrap_or(1) };
                }
                j + 1
            }
            other => {
                out.push(other);
                i += 1;
                continue;
            }
        };
        blank(&mut out, i, end);
        i = end;
    }
    out
}

/// A heredoc's opener at `i`, `<<EOF` or `<<-'EOF'`: its word and its length. Not a `<<<`.
fn heredoc(s: &[u8], i: usize) -> Option<(String, usize)> {
    if !s[i..].starts_with(b"<<") || s.get(i + 2) == Some(&b'<') || (i > 0 && s[i - 1] == b'<') {
        return None;
    }
    let mut at = i + 2 + usize::from(s.get(i + 2) == Some(&b'-'));
    while matches!(s.get(at), Some(b' ' | b'\t')) {
        at += 1;
    }
    let quote = s.get(at).copied().filter(|b| matches!(b, b'\'' | b'"'));
    at += usize::from(quote.is_some());
    let ends = |b: &u8| match quote {
        Some(q) => *b == q || *b == b'\n',
        None => b.is_ascii_whitespace() || b"'\"<>;&|()".contains(b),
    };
    let len = s[at..].iter().position(ends).unwrap_or(s.len() - at);
    if len == 0 || quote.is_some_and(|q| s.get(at + len) != Some(&q)) {
        return None;
    }
    Some((String::from_utf8_lossy(&s[at..at + len]).into_owned(), at + len + usize::from(quote.is_some()) - i))
}

/// The length of a `$(cat <<EOF … EOF` inside a quoted string, whose body may
/// hold quotes of its own.
fn heredoc_in_quotes(s: &[u8], i: usize) -> Option<usize> {
    let mut at = i + s[i..].strip_prefix(b"$(").map(|_| 2)?;
    let skip = |at: &mut usize, f: fn(&u8) -> bool| {
        let from = *at;
        while s.get(*at).is_some_and(f) {
            *at += 1;
        }
        *at > from
    };
    skip(&mut at, u8::is_ascii_whitespace);
    let named = skip(&mut at, |b| b.is_ascii_alphanumeric() || *b == b'_') && skip(&mut at, u8::is_ascii_whitespace);
    if !named {
        return None;
    }
    let (word, len) = heredoc(s, at)?;
    at += len;
    loop {
        at += s[at..].iter().position(|b| *b == b'\n')? + 1;
        let line = s[at..].iter().position(|b| *b == b'\n').map_or(&s[at..], |n| &s[at..at + n]);
        let word = word.as_bytes();
        let lead = line.len() - line.trim_ascii_start().len();
        // Closed by the word alone, or with the substitution's bracket after it.
        if let Some(rest) = line[lead..].strip_prefix(word)
            && matches!(rest.trim_ascii_start().first(), None | Some(b')'))
        {
            return Some(at + lead + word.len() - i);
        }
    }
}

/// The words of the one `dray` command whose arguments start at `at`, with the
/// send commands' options taken out wherever clap lets them sit: the global
/// `--machine <name>` or `--machine=<name>`, `bot send`'s `--ask`, and a `--`
/// ending them. Stops at the command's end or once it holds a send's target
/// and message; `None` for `--help`, which sends nothing.
fn dray_words(cmd: &str, mut at: usize) -> Option<Vec<String>> {
    let s = cmd.as_bytes();
    let ends = |b: u8| matches!(b, b';' | b'&' | b'|' | b'\n');
    let (mut words, mut options, mut machine) = (Vec::<String>::new(), true, false);
    // `send <target> <message>`, or `session send …` and `bot send …`.
    while words.len() < if words.first().is_some_and(|w| w == "send") { 3 } else { 4 } {
        // A `\` line continuation is space to the shell.
        loop {
            match s.get(at) {
                Some(b' ' | b'\t') => at += 1,
                Some(b'\\') if s.get(at + 1) == Some(&b'\n') => at += 2,
                _ => break,
            }
        }
        let begin = at;
        // One shell word, unquoted. Only the target and the options are read
        // for their value, so a message this misreads costs nothing.
        let mut value: Vec<u8> = Vec::new();
        while let Some(&b) = s.get(at) {
            match b {
                b' ' | b'\t' | b'\r' => break,
                b if ends(b) => break,
                b'\'' => {
                    let end = s[at + 1..].iter().position(|b| *b == b'\'').map_or(s.len(), |n| at + 1 + n);
                    value.extend(&s[at + 1..end]);
                    at = (end + 1).min(s.len());
                }
                b'"' => {
                    at += 1;
                    while s.get(at).is_some_and(|b| *b != b'"') {
                        if s[at] == b'\\' && at + 1 < s.len() {
                            at += 1;
                        }
                        value.push(s[at]);
                        at += 1;
                    }
                    at = (at + 1).min(s.len());
                }
                b'\\' => {
                    value.extend(s.get(at + 1));
                    at = (at + 2).min(s.len());
                }
                b => {
                    value.push(b);
                    at += 1;
                }
            }
        }
        if at == begin {
            break;
        }
        let word = String::from_utf8_lossy(&value).into_owned();
        if std::mem::take(&mut machine) {
        } else if !options {
            words.push(word);
        } else {
            match word.as_str() {
                "--" => options = false,
                "--machine" => machine = true,
                "-h" | "--help" => return None,
                "--ask" => {}
                w if w.starts_with("--machine=") => {}
                _ => words.push(word),
            }
        }
    }
    Some(words)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub name: SharedString,
    pub summary: Option<SharedString>,
    pub state: State,
    pub images: Vec<SharedString>,
}

/// One piece of a turn's work.
#[derive(Clone, Debug, PartialEq)]
pub enum Work {
    Text(SharedString, SharedString),
    Call(Call),
    /// A prompt typed into the running turn, which the panel does not draw but
    /// which stops the words before it being the turn's last.
    Prompt,
    Failure,
}

/// A prompt to the `turn_completed` that closes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    pub id: SharedString,
    pub prompt: Option<(SharedString, Vec<SharedString>)>,
    pub work: Vec<Work>,
    pub completed: bool,
    pub failure: Option<SharedString>,
    /// The turn's last message, and the event it came from.
    pub last: Option<SharedString>,
    pub last_id: Option<SharedString>,
}

impl Turn {
    /// The newest message still in the work.
    pub fn newest(&self) -> Option<&SharedString> {
        self.work.iter().rev().find_map(|w| if let Work::Text(_, t) = w { Some(t) } else { None })
    }

    pub fn latest_call(&self) -> Option<&Call> {
        self.work.iter().rev().find_map(|w| if let Work::Call(c) = w { Some(c) } else { None })
    }

    /// The pictures its calls handed back, which the fold would hide.
    pub fn pictures(&self) -> Vec<SharedString> {
        self.work.iter().flat_map(|w| if let Work::Call(c) = w { c.images.as_slice() } else { &[] }).cloned().collect()
    }

    /// "3 tool calls · 1 message", the desktop's summary line; `None` with no work.
    pub fn label(&self) -> Option<String> {
        let count = |f: fn(&Work) -> bool| self.work.iter().filter(|w| f(w)).count();
        let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
        let (calls, messages) = (count(|w| matches!(w, Work::Call(_))), count(|w| matches!(w, Work::Text(..))));
        let mut parts = Vec::new();
        if calls > 0 {
            parts.push(plural(calls, "tool call"));
        }
        if messages > 0 {
            parts.push(plural(messages, "message"));
        }
        if parts.is_empty() {
            let steps = count(|w| !matches!(w, Work::Prompt));
            return (steps > 0).then(|| plural(steps, "step"));
        }
        Some(parts.join(" · "))
    }

    /// Something was said in it: a bot's chat drops a turn with nothing.
    fn spoke(&self) -> bool {
        self.prompt.is_some() || self.last.is_some() || self.failure.is_some() || self.newest().is_some()
    }
}

/// The desktop's `buildTranscript`, cut down to what the panel draws: a call
/// joins its result on its id and is pending only while the session is busy.
pub fn turns(events: &[Event], busy: bool) -> Vec<Turn> {
    let mut results: HashMap<&str, (bool, &[SharedString])> = HashMap::new();
    for e in events {
        if let What::Result { call, failed, routine, images, .. } = &e.what {
            // One the agent recovers from on its own is not drawn as a failure.
            results.insert(call, (*failed && !routine, images));
        }
    }
    // A prompt abandons every call still open before it: no result is coming.
    let mut abandoned: HashSet<&str> = HashSet::new();
    let mut open: Vec<&str> = Vec::new();
    for e in events {
        match &e.what {
            What::Call { call, .. } if !results.contains_key(call.as_ref()) => open.push(call),
            What::Prompt { queued: false, .. } => abandoned.extend(open.drain(..)),
            _ => {}
        }
    }

    let mut out: Vec<Turn> = Vec::new();
    let mut current: Option<Turn> = None;
    fn close(current: &mut Option<Turn>, out: &mut Vec<Turn>) {
        let Some(mut turn) = current.take() else { return };
        // The harness says a failure twice; the red row wins.
        if let (Some(failure), Some(Work::Text(_, last))) = (&turn.failure, turn.work.last())
            && last.trim() == failure.trim()
        {
            turn.work.pop();
        }
        if turn.completed {
            if let Some(Work::Text(id, last)) = turn.work.last().cloned() {
                turn.work.pop();
                (turn.last, turn.last_id) = (Some(last), Some(id));
            } else if let Some(Work::Text(id, last)) = turn.work.iter().rev().find(|w| matches!(w, Work::Text(..))).cloned() {
                // Cut short with a call after its last message: that message still ends the fold.
                (turn.last, turn.last_id) = (Some(last), Some(id));
            }
        }
        out.push(turn);
    }
    for e in events {
        if let What::Prompt { text, images, queued, kickoff, .. } = &e.what {
            match &mut current {
                Some(turn) if *queued => {
                    if !kickoff {
                        turn.work.push(Work::Prompt);
                    }
                }
                _ => {
                    close(&mut current, &mut out);
                    let prompt = (!kickoff).then(|| (text.clone(), images.clone()));
                    current = Some(Turn { id: e.id.clone(), prompt, ..Default::default() });
                }
            }
            continue;
        }
        if matches!(e.what, What::Result { .. }) {
            continue;
        }
        let turn = current.get_or_insert_with(|| Turn { id: format!("head-{}", e.id).into(), ..Default::default() });
        match &e.what {
            What::Text(text) => turn.work.push(Work::Text(e.id.clone(), text.clone())),
            What::Error => turn.work.push(Work::Failure),
            What::Call { call, name, summary, .. } => {
                let result = results.get(call.as_ref());
                let state = match result {
                    Some((true, _)) => State::Failed,
                    None if busy && !abandoned.contains(call.as_ref()) => State::Pending,
                    _ => State::Done,
                };
                let images = result.map(|(_, i)| i.to_vec()).unwrap_or_default();
                turn.work.push(Work::Call(Call { name: name.clone(), summary: summary.clone(), state, images }));
            }
            What::End { failed, text } => {
                turn.completed = true;
                if *failed {
                    let said = text.as_deref().unwrap_or_default().trim();
                    turn.failure = Some(if said.is_empty() { "Turn failed".into() } else { said.to_string().into() });
                }
                close(&mut current, &mut out);
            }
            What::Prompt { .. } | What::Result { .. } => {}
        }
    }
    close(&mut current, &mut out);
    out
}

/// A bot's turns, holding only what its chat in Dray draws (`botItems`): a
/// task's report, a stall nudge or Dray's own prompt opens a turn with no
/// bubble, a reply the chat hides is dropped, and a turn left with nothing
/// said goes, bar the one running. With them, the bots each reply answers, by
/// its event: Dray passes it back, so it is not said to the reader.
pub fn bot_turns(events: &[Event], busy: bool) -> (Vec<Turn>, HashMap<SharedString, Vec<Asker>>) {
    let mut replied: HashMap<SharedString, Vec<Asker>> = HashMap::new();
    let mut hidden: HashSet<&str> = HashSet::new();
    let mut review = false;
    // Where the chat's last reply sits among what it draws, and the asks this
    // turn will answer: each passed the turn's last reply unless the bot wrote
    // to the asker itself, by bot or into that chat by id.
    let mut reply: Option<(usize, &SharedString)> = None;
    let mut asks: Vec<(Asker, usize, String)> = Vec::new();
    let mut sent: HashMap<&str, &[Send]> = HashMap::new();
    for (at, e) in events.iter().enumerate() {
        match &e.what {
            What::Prompt { text, kickoff, from, .. } => {
                review = *kickoff && text.starts_with("Review:");
                match from {
                    Some(From { bot: Some(bot), title, session, ask }) => {
                        if *ask {
                            asks.push((Asker { bot: bot.clone(), title: title.clone() }, at, session.to_lowercase()));
                        }
                    }
                    Some(_) => {
                        hidden.insert(&e.id);
                    }
                    None => {}
                }
            }
            What::Text(_) if review => {
                hidden.insert(&e.id);
            }
            What::Text(_) => reply = Some((at, &e.id)),
            What::End { failed, .. } => {
                // A review ends with its turn: a hand-back's turn logs no prompt.
                review = false;
                let answered = std::mem::take(&mut asks);
                if let Some((l, id)) = reply.filter(|_| !failed) {
                    let to: Vec<Asker> = answered.into_iter().filter(|a| a.1 <= l).map(|a| a.0).collect();
                    if !to.is_empty() {
                        replied.insert(id.clone(), to);
                    }
                }
            }
            What::Call { call, sends, .. } if !sends.is_empty() => {
                sent.insert(call, sends);
            }
            What::Result { call, failed: false, bots, .. } => {
                let mut bots = bots.iter();
                for s in sent.get(call.as_ref()).copied().unwrap_or_default() {
                    if s.bot {
                        let id = bots.next();
                        asks.retain(|(a, ..)| Some(&a.bot) != id && a.bot != s.to && a.title.to_lowercase() != s.to.to_lowercase());
                    } else {
                        asks.retain(|(_, _, chat)| !chat.starts_with(&s.to.to_lowercase()));
                    }
                }
            }
            _ => {}
        }
    }
    let kept: Vec<Event> = events
        .iter()
        .filter_map(|e| {
            let mut e = e.clone();
            if hidden.contains(e.id.as_ref()) {
                match &mut e.what {
                    // Kept as Dray's own prompt rather than dropped, so turns still split where they did.
                    What::Prompt { kickoff, .. } => *kickoff = true,
                    _ => return None,
                }
            }
            Some(e)
        })
        .collect();
    let mut turns = turns(&kept, busy);
    let running = busy.then(|| turns.len().saturating_sub(1));
    let mut at = 0;
    turns.retain(|t| {
        at += 1;
        t.spoke() || running == Some(at - 1)
    });
    (turns, replied)
}

/// One session's events, kept in step with its log.
#[derive(Default)]
pub struct Held {
    pub events: Vec<Event>,
    ids: HashSet<SharedString>,
    /// Where the page above these starts, if there is one.
    pub older: Option<u64>,
    /// Why the newest read failed.
    pub error: Option<String>,
    /// Moves with every change, so what is drawn from it is built once.
    pub rev: u64,
    /// The connection it was last read whole on; another since may have missed some.
    pub read_on: Option<u64>,
    /// A read is out, and the events that came live meanwhile, which go after it.
    pub reading: Option<HashSet<SharedString>>,
    pub paging: bool,
}

/// What a read of a session's log answers.
pub struct Page {
    pub events: Vec<Event>,
    pub older: Option<u64>,
}

/// `None` where the answer is no session's.
pub fn page(v: &Value) -> Option<Page> {
    let events = v.get("events")?.as_array()?;
    Some(Page { events: events.iter().filter_map(event).collect(), older: v.get("olderBefore").and_then(Value::as_u64) })
}

impl Held {
    pub fn live(&mut self, e: Event) {
        if !self.ids.insert(e.id.clone()) {
            return;
        }
        if let Some(meanwhile) = &mut self.reading {
            meanwhile.insert(e.id.clone());
        }
        self.events.push(e);
        self.rev += 1;
    }

    /// Lays the newest turns over what is held: older pages the read starts
    /// inside stay, then the read in log order, then what came live meanwhile.
    pub fn read(&mut self, page: Page) {
        let meanwhile = self.reading.take().unwrap_or_default();
        let held = std::mem::take(&mut self.events);
        let above = page.events.first().and_then(|first| held.iter().position(|e| e.id == first.id));
        if above.is_none() {
            self.older = page.older;
        }
        self.ids.clear();
        let live = held.iter().filter(|e| meanwhile.contains(&e.id)).cloned();
        for e in held[..above.unwrap_or(0)].iter().cloned().chain(page.events).chain(live) {
            if self.ids.insert(e.id.clone()) {
                self.events.push(e);
            }
        }
        self.error = None;
        self.rev += 1;
    }

    /// Puts the page above in front.
    pub fn put_older(&mut self, page: Page) {
        let mut events: Vec<Event> = page.events.into_iter().filter(|e| self.ids.insert(e.id.clone())).collect();
        events.append(&mut self.events);
        self.events = events;
        self.older = page.older;
        self.rev += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn log(list: &[Value]) -> Vec<Event> {
        let events = list.iter().enumerate().map(|(n, p)| json!({ "id": format!("e{n}"), "sessionId": "s", "payload": p }));
        events.filter_map(|e| event(&e)).collect()
    }

    fn user(text: &str) -> Value {
        json!({ "type": "user_message", "text": text })
    }

    fn says(text: &str) -> Value {
        json!({ "type": "assistant_text", "text": text })
    }

    fn call(id: &str, command: &str) -> Value {
        json!({ "type": "tool_call_started", "callId": id, "name": "Bash", "toolType": "shell", "input": { "command": command } })
    }

    fn result(id: &str, text: &str) -> Value {
        json!({ "type": "tool_call_completed", "callId": id, "result": { "text": text, "isError": false } })
    }

    fn end() -> Value {
        json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn" })
    }

    #[test]
    fn a_settled_turn_is_its_prompt_its_count_and_its_last_words() {
        let events = log(&[user("go"), says("looking"), call("1", "ls\n-la"), result("1", "x"), call("2", "pwd"), result("2", ""), says("done"), end(), user("again")]);
        let turns = turns(&events, false);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].label().as_deref(), Some("2 tool calls · 1 message"));
        assert_eq!(turns[0].last.as_deref(), Some("done"));
        assert_eq!(turns[0].latest_call().unwrap().summary.as_deref(), Some("pwd"));
        assert_eq!((turns[1].completed, turns[1].label()), (false, None));
    }

    #[test]
    fn a_call_is_pending_only_while_something_can_answer_it() {
        let events = log(&[user("go"), call("1", "sleep 9")]);
        assert_eq!(turns(&events, true)[0].latest_call().unwrap().state, State::Pending);
        assert_eq!(turns(&events, false)[0].latest_call().unwrap().state, State::Done);
        let events = log(&[user("go"), call("1", "sleep 9"), user("stop that")]);
        assert_eq!(turns(&events, true)[0].latest_call().unwrap().state, State::Done);
    }

    #[test]
    fn a_failure_is_said_once() {
        let fail = |text: Value, stop: &str| json!({ "type": "turn_completed", "status": "error", "stopReason": stop, "finalText": text });
        let t = &turns(&log(&[user("go"), says("Out of credit"), fail(json!("Out of credit "), "stop_sequence")]), false)[0];
        assert_eq!((t.failure.as_deref(), t.last.as_deref()), (Some("Out of credit"), None));
        let t = &turns(&log(&[user("go"), fail(json!(""), "x")]), false)[0];
        assert_eq!(t.failure.as_deref(), Some("Turn failed"));
        // Stopped by the reader, which is no failure.
        let t = &turns(&log(&[user("go"), says("so"), fail(Value::Null, "aborted_streaming")]), false)[0];
        assert_eq!((t.failure.as_deref(), t.last.as_deref()), (None, Some("so")));
    }

    #[test]
    fn a_prompt_queued_into_a_turn_stays_in_it() {
        let queued = json!({ "type": "user_message", "text": "and this", "queued": true });
        let t = turns(&log(&[user("go"), says("ok"), queued, call("1", "ls"), end()]), false);
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].last.as_deref(), t[0].label().as_deref()), (Some("ok"), Some("1 tool call · 1 message")));
        // A kickoff opens a turn with no bubble.
        let t = turns(&log(&[json!({ "type": "user_message", "text": "Hi", "kickoff": true }), says("hello"), end()]), false);
        assert_eq!((t[0].prompt.is_none(), t[0].last.as_deref()), (true, Some("hello")));
    }

    #[test]
    fn a_relayed_prompt_loses_the_line_naming_its_sender() {
        let from = |bot: Option<&str>| From { title: "Scout".into(), session: "abc".into(), bot: bot.map(|b| b.to_string().into()), ask: false };
        assert_eq!(strip_sender("[message from the Dray session \"Scout\" (abc)]\n\nhi", &from(None)), "hi");
        assert_eq!(strip_sender("[message from the Dray bot \"Scout\" (abc) on box; it asks]\n\nhi", &from(Some("b"))), "hi");
        assert_eq!(strip_sender("[reply from the Dray bot \"Scout\" (abc) to your question]\n\nyes", &from(Some("b"))), "yes");
        assert_eq!(strip_sender("[message from the Dray bot \"Other\" (abc)]\n\nhi", &from(Some("b"))), "[message from the Dray bot \"Other\" (abc)]\n\nhi");
    }

    fn asks(ask: bool) -> Value {
        json!({ "type": "user_message", "text": "[message from the Dray bot \"Scout\" (c4a7c4a7-1)]\n\nwhich?",
                "from": { "title": "Scout", "sessionId": "c4a7c4a7-1", "botId": "b1", "ask": ask } })
    }

    #[test]
    fn a_bots_chat_drops_what_was_never_said_to_the_reader() {
        let report = json!({ "type": "user_message", "text": "done", "from": { "title": "Task", "sessionId": "t1" } });
        let review = json!({ "type": "user_message", "text": "Review: what went well", "kickoff": true });
        let events = log(&[user("hi"), says("hello"), end(), report, call("1", "ls"), end(), review, says("a lesson"), end(), asks(false), says("this one"), end()]);
        let (t, replied) = bot_turns(&events, false);
        let drawn: Vec<_> = t.iter().map(|t| (t.prompt.as_ref().map(|p| p.0.as_ref()), t.last.as_deref())).collect();
        assert_eq!(drawn, [(Some("hi"), Some("hello")), (Some("which?"), Some("this one"))]);
        assert!(replied.is_empty());
        // The running turn stays though nothing is said in it yet.
        assert_eq!(bot_turns(&log(&[user("hi"), says("hello"), end(), json!({ "type": "user_message", "text": "x", "kickoff": true }), call("1", "ls")]), true).0.len(), 2);
    }

    #[test]
    fn a_reply_passed_back_to_a_bot_names_it() {
        let (t, replied) = bot_turns(&log(&[asks(true), says("thinking"), call("1", "ls"), says("this one"), end()]), false);
        assert_eq!(replied[t[0].last_id.as_ref().unwrap()], [Asker { bot: "b1".into(), title: "Scout".into() }]);
        // Written to the asker itself, by name or into its chat: nothing is passed back.
        for command in ["dray bot send scout \"this one\"", "dray session send c4a7c4a7 'this one'"] {
            let (_, replied) = bot_turns(&log(&[asks(true), call("1", command), result("1", ""), says("sent"), end()]), false);
            assert!(replied.is_empty(), "{command}");
        }
    }

    #[test]
    fn a_send_is_read_as_the_shell_reads_it() {
        let read = |cmd: &str| sends(cmd).into_iter().map(|s| (s.to.to_string(), s.bot)).collect::<Vec<_>>();
        let one = |to: &str, bot| vec![(to.to_string(), bot)];
        assert_eq!(read("cd x && dray session send 1234abcd \"it's done\""), one("1234abcd", false));
        assert_eq!(read("dray send --machine box 1234abcd hi"), one("1234abcd", false));
        assert_eq!(read("dray bot send --ask 'Dray Dev' -- hi"), one("Dray Dev", true));
        assert_eq!(read("dray bot send Scout \\\n  hi; dray send 1234abcd yo"), [("Scout".to_string(), true), ("1234abcd".to_string(), false)]);
        for none in [
            "echo 'dray send 1234abcd hi'",
            "dray send \"$id\" hi",
            "dray send --help 1234abcd hi",
            "dray send 1234abcd",
            "cat <<'EOF'\ndray send 1234abcd hi\nEOF",
            "xdray send 1234abcd hi",
            "dray session new \"$(cat <<EOF\nsay \"dray send 1234abcd hi\"\nEOF\n)\"",
        ] {
            assert_eq!(read(none), [], "{none}");
        }
        // The heredoc closed, what follows it runs.
        assert_eq!(read("cat <<A\nx\nA\ndray send 1234abcd hi"), one("1234abcd", false));
    }

    #[test]
    fn a_read_is_laid_over_what_is_held() {
        let ids = |h: &Held| h.events.iter().map(|e| e.id.to_string()).collect::<Vec<_>>();
        let e = |id: &str| Event { id: id.to_string().into(), what: What::Error };
        let page = |list: &[&str], older| Page { events: list.iter().map(|i| e(i)).collect(), older };
        let mut held = Held::default();
        held.live(e("5"));
        held.reading = Some(HashSet::new());
        held.live(e("6"));
        held.read(page(&["3", "4", "5"], Some(9)));
        assert_eq!((ids(&held), held.older), (["3", "4", "5", "6"].map(String::from).to_vec(), Some(9)));
        held.put_older(page(&["1", "2", "3"], None));
        // Re-read after a dropped connection: the older page stays, and what was missed lands in place.
        held.read(page(&["4", "5", "6", "7"], Some(4)));
        assert_eq!((ids(&held), held.older), (["1", "2", "3", "4", "5", "6", "7"].map(String::from).to_vec(), None));
        // Missed so much that nothing held is in it: what is held no longer joins up, so it goes.
        held.read(page(&["20", "21"], Some(20)));
        assert_eq!((ids(&held), held.older), (["20", "21"].map(String::from).to_vec(), Some(20)));
    }
}
