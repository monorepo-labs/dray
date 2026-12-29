//! What a bot's shell command sent, and to whom: the shell reading half of
//! `lib/botTranscript.ts`. Best effort, since it is only ever drawn: a shape it
//! misreads shows the raw text, never a wrong task.

use std::sync::LazyLock;

use regex::Regex;

/// One message a command sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub target: String,
    pub text: String,
    /// To another bot, `target` being the name or id it used, rather than to a task.
    pub bot: bool,
}

const UUID: &str = "[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}";

static TASK_ID: LazyLock<Regex> = LazyLock::new(|| re(&format!("^{UUID}$")));
/// What `dray bot send` prints, in `apps/cli/src/bot.rs`.
static BOT_SENT: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r#"^(?i-u:(?:Sent to|Queued for) bot) ".*" \(({UUID})\)\.$"#)));
static STARTS_SESSION: LazyLock<Regex> = LazyLock::new(|| re(r"(?-u:\b)dray\s+(?:session\s+new|new)(?-u:\b)"));
/// A session id, or a prefix of one long enough to name it, as `taskOf` takes.
static SESSION_ID: LazyLock<Regex> = LazyLock::new(|| re("^[0-9A-Fa-f][0-9A-Fa-f-]{7,}$"));
/// Where a `dray` command may start; the words after it say whether it sends.
static DRAY: LazyLock<Regex> = LazyLock::new(|| re(r"(?-u:\b)dray[ \t]"));

/// A word opening on a heredoc fed through `$(cat <<EOF …)`, up to its body.
static CAT: LazyLock<Regex> = LazyLock::new(|| re(r#"^"?\$\(cat\s+<<-?\s*['"]?([0-9A-Za-z_]+)['"]?\n"#));
/// Quotes inside a bare word stay in it, so `--machine="my vps"` is one word.
static BARE: LazyLock<Regex> = LazyLock::new(|| re(r#"^(?:[^\s'";&|]|'[^']*'|"(?:\\(?s:.)|[^"\\])*")*"#));
/// A `$(cat ` that may open a heredoc inside double quotes.
static SUBSHELL: LazyLock<Regex> = LazyLock::new(|| re(r"^\$\(\s*[0-9A-Za-z_]+\s+"));
/// A heredoc as `$(cat <<EOF …)` puts one inside a quoted word, up to its body.
static HEREDOC: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^<<-?[ \t]*(?:'([0-9A-Za-z_]+)'|"([0-9A-Za-z_]+)"|([0-9A-Za-z_]+))[^\n]*\n"#));
/// A heredoc's `<<WORD` alone: its body starts at the next newline, and the
/// rest of its own line is still commands.
static OPENER: LazyLock<Regex> = LazyLock::new(|| re(r#"^<<-?[ \t]*(?:'([^'\n]+)'|"([^"\n]+)"|([^\s'"<>;&|()]+))"#));

const BLANKS: [char; 2] = [' ', '\t'];
/// What ends a line in JavaScript.
const ENDS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern")
}

/// Whether a command starts a task.
pub fn starts_task(cmd: &str) -> bool {
    STARTS_SESSION.is_match(&unquoted(cmd))
}

/// The task id `dray session new` prints, alone on its line unlike a send's.
pub fn started_id(printed: &str) -> Option<&str> {
    lines(printed).map(str::trim).find(|line| TASK_ID.is_match(line))
}

/// The bots `dray bot send` says it reached, one line per send, in order.
/// Matched on that line alone, since anything else in the command may print ids.
pub fn bots_reached(printed: &str) -> Vec<String> {
    let named = lines(printed).filter_map(|line| BOT_SENT.captures(line));
    named.map(|found| found[1].to_string()).collect()
}

/// Lines as JavaScript's `^` and `$` cut them.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(ENDS)
}

/// Every `dray session send` and `dray bot send` in one command the bot ran,
/// which often carries several joined by `&&`. A task is named by its id or an
/// id prefix, so a session send to anything else — a loop's `"$id"`, a word
/// misread — is skipped rather than drawn as a task that opens nothing.
pub fn sent_messages(cmd: &str) -> Vec<Sent> {
    let read = |start: usize| {
        let words = dray_words(&cmd[start + "dray".len()..])?;
        let bot = words.first()? == "bot";
        // `dray send` is `dray session send` spelled short.
        let path = match (words[0].as_str(), words.get(1).map(String::as_str)) {
            ("send", _) => 1,
            ("bot" | "session", Some("send")) => 2,
            _ => return None,
        };
        let mut said = words.into_iter().skip(path);
        let (target, text) = (said.next()?, said.next()?);
        (bot || SESSION_ID.is_match(&target)).then_some(Sent { target, text, bot })
    };
    DRAY.find_iter(&unquoted(cmd)).filter_map(|m| read(m.start())).collect()
}

/// The words of the one `dray` command whose arguments open `rest`, with the
/// send commands' options taken out wherever clap lets them sit: the global
/// `--machine <name>` or `--machine=<name>` (apps/cli/src/main.rs), `bot
/// send`'s `--ask` (apps/cli/src/bot.rs), and a `--` ending them. Stops at the
/// command's end or once it holds a send's target and message, never reading
/// past the message; `None` for `--help`, which sends nothing.
fn dray_words(mut rest: &str) -> Option<Vec<String>> {
    let mut words: Vec<String> = Vec::new();
    let mut options = true;
    let mut machine = false;
    // `send <target> <message>`, or `session send …` and `bot send …`.
    while words.len()
        < if words.first().is_some_and(|w| w == "send") {
            3
        } else {
            4
        }
    {
        // A `\` line continuation is space to the shell.
        while let Some(more) = rest.strip_prefix(BLANKS).or_else(|| rest.strip_prefix("\\\n")) {
            rest = more;
        }
        if rest.starts_with([';', '&', '|', '\n']) {
            break;
        }
        let (word, len) = shell_word(rest);
        if len == 0 {
            break;
        }
        rest = &rest[len..];
        match word.as_str() {
            _ if machine => machine = false,
            _ if !options => words.push(word),
            "--" => options = false,
            "--machine" => machine = true,
            "-h" | "--help" => return None,
            "--ask" => {}
            named if named.starts_with("--machine=") => {}
            _ => words.push(word),
        }
    }
    Some(words)
}

/// The shell word `text` starts with, and how many bytes of `text` it took: a
/// heredoc fed through `$(cat <<EOF …)`, a quoted string, or a bare word.
fn shell_word(text: &str) -> (String, usize) {
    if let Some(fed) = cat_heredoc(text) {
        return fed;
    }
    if let Some(inner) = text.strip_prefix('\'') {
        let (word, rest) = single_quoted(inner);
        return (word, text.len() - rest.len());
    }
    if let Some(inner) = text.strip_prefix('"') {
        let (word, rest) = double_quoted(inner);
        return (word, text.len() - rest.len());
    }
    let len = BARE.find(text).map_or(0, |m| m.end());
    (text[..len].into(), len)
}

fn cat_heredoc(text: &str) -> Option<(String, usize)> {
    let open = CAT.captures(text)?;
    let body = &text[open[0].len()..];
    let (value, rest) = body.match_indices('\n').find_map(|(at, _)| {
        let closing = body[at + 1..].trim_start().strip_prefix(&open[1])?;
        Some((&body[..at], closing.trim_start().strip_prefix(')')?))
    })?;
    let closed = rest.strip_prefix('"').filter(|_| text.starts_with('"'));
    Some((value.into(), text.len() - closed.unwrap_or(rest).len()))
}

/// A single-quoted string past its opening quote, and what follows it.
fn single_quoted(mut rest: &str) -> (String, &str) {
    let mut out = String::new();
    loop {
        // `'\''` is how a shell spells a quote inside one.
        if let Some(more) = rest.strip_prefix(r"'\''") {
            out.push('\'');
            rest = more;
            continue;
        }
        let mut chars = rest.chars();
        match chars.next() {
            Some('\'') | None => return (out, chars.as_str()),
            Some(c) => out.push(c),
        }
        rest = chars.as_str();
    }
}

/// A double-quoted string past its opening quote, and what follows it.
fn double_quoted(text: &str) -> (String, &str) {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next().unwrap_or('\\')),
            '"' => break,
            _ => out.push(c),
        }
    }
    (out, chars.as_str())
}

/// `cmd` with every quoted string, escape and heredoc blanked to spaces, so a
/// `dray … send` spelled inside a message is never read as a command. One pass
/// left to right, so a `<<` inside quotes opens nothing. Same length in bytes,
/// so an index into it is an index into `cmd`.
fn unquoted(cmd: &str) -> String {
    let mut out = String::with_capacity(cmd.len());
    // Heredocs opened on the current line, whose bodies follow it in order.
    let mut bodies: Vec<&str> = Vec::new();
    while let Some(c) = cmd[out.len()..].chars().next() {
        let rest = &cmd[out.len()..];
        let hidden = match c {
            // Never the end of a `<<<` herestring.
            '<' if !cmd[..out.len()].ends_with('<') => OPENER.captures(rest).map_or(0, |open| {
                bodies.extend(open.iter().skip(1).flatten().map(|word| word.as_str()));
                open[0].len()
            }),
            '\\' => 1 + first_len(&rest[1..]),
            '\'' => rest[1..].find('\'').map_or(rest.len(), |end| end + 2),
            '"' => double_quoted_len(rest),
            _ => 0,
        };
        if hidden > 0 {
            blank(&mut out, &rest[..hidden]);
            continue;
        }
        out.push(c);
        if c == '\n' {
            for word in bodies.drain(..) {
                let body = &cmd[out.len()..];
                blank(&mut out, &body[..body_len(body, word)]);
            }
        }
    }
    out
}

fn blank(out: &mut String, text: &str) {
    out.extend(text.bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }));
}

/// The bytes `text`'s first character takes.
fn first_len(text: &str) -> usize {
    text.chars().next().map_or(0, char::len_utf8)
}

/// How far a heredoc's body runs, its closing line included. Unclosed, bash
/// reads the body to the end of input and runs none of it.
fn body_len(text: &str, word: &str) -> usize {
    let mut at = 0;
    for line in text.split_inclusive(ENDS) {
        let said = line.trim_end_matches(ENDS);
        // A quoted word can hold blanks of its own.
        if said.trim_matches(BLANKS) == word.trim_matches(BLANKS) && said.contains(word) {
            let end = at + said.len();
            return end + usize::from(text[end..].starts_with('\n'));
        }
        at += line.len();
    }
    text.len()
}

/// The bytes a double-quoted string takes, both quotes included. A heredoc in
/// it is stepped over whole, since its own quotes close nothing.
fn double_quoted_len(text: &str) -> usize {
    let mut at = 1;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        at += match c {
            '"' => return at + 1,
            '\\' => 1 + first_len(&rest[1..]),
            '$' => fed_heredoc_len(rest).unwrap_or(1),
            _ => c.len_utf8(),
        };
    }
    at
}

/// The bytes of `$(cat <<EOF …` through its closing word.
fn fed_heredoc_len(text: &str) -> Option<usize> {
    let text_at = SUBSHELL.find(text)?.end();
    let heredoc = &text[text_at..];
    let open = HEREDOC.captures(heredoc)?;
    let word = open.iter().skip(1).flatten().next()?.as_str();
    let body = &heredoc[open[0].len()..];
    let rest = body.match_indices('\n').find_map(|(at, _)| {
        let rest = body[at + 1..].trim_start_matches(BLANKS).strip_prefix(word)?;
        let next = rest.trim_start_matches(BLANKS);
        (next.is_empty() || next.starts_with(['\n', ')'])).then_some(rest)
    })?;
    Some(text.len() - rest.len())
}
