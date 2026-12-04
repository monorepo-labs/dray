//! Signs Dray Cloud in to Claude (#1810). This server runs `claude
//! setup-token` in a pseudo-terminal, since it draws nothing without one,
//! hands the reader the sign-in link it prints, types back the code they
//! paste, and posts the token it answers to the site, which seals it for the
//! reader's Cloud machines. The token never reaches the app.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;

/// One sign-in in flight. Only one: a second start ends the first.
struct Run {
    child: Box<dyn Child + Send + Sync>,
    writer: Box<dyn Write + Send>,
    out: Arc<Mutex<String>>,
    // Held: dropping the master hangs the child up.
    _master: Box<dyn MasterPty + Send>,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

const URL_WAIT: Duration = Duration::from_secs(30);
const TOKEN_WAIT: Duration = Duration::from_secs(60);
const TOKEN_PREFIX: &str = "sk-ant-oat01-";
const RETRY: &str = "Press Enter to retry";

#[derive(Serialize)]
pub struct LoginStart {
    url: String,
}

/// Text as the terminal would show it: escape sequences gone, an OSC 8 link
/// reduced to its text.
fn plain(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one final byte in @..~. Ink draws the
            // spaces between words as cursor moves right (C) or to a column
            // (G), so those read as one space.
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        if (c == 'C' || c == 'G') && !out.ends_with([' ', '\n']) {
                            out.push(' ');
                        }
                        break;
                    }
                }
            }
            // OSC: up to BEL or ESC \.
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The sign-in link setup-token printed. Read off the raw output, whose OSC 8
/// link carries it whole even where the drawn text wraps.
fn find_url(raw: &str) -> Option<String> {
    let at = raw.find("https://").filter(|_| raw.contains("oauth/authorize"))?;
    let mut from = at;
    // The first https:// may be something else; take the authorize one.
    while let Some(i) = raw[from..].find("https://") {
        let start = from + i;
        let end = raw[start..]
            .find(|c: char| c.is_whitespace() || c == '\x07' || c == '\x1b' || c == '"')
            .map_or(raw.len(), |e| start + e);
        let url = &raw[start..end];
        if url.contains("oauth/authorize?") {
            return Some(url.to_string());
        }
        from = end;
    }
    None
}

fn find_token(text: &str) -> Option<String> {
    let at = text.find(TOKEN_PREFIX)?;
    let token: String =
        text[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    (token.len() > TOKEN_PREFIX.len() + 20).then_some(token)
}

/// What setup-token says when it refuses a code: its error, up to the prompt
/// to retry, which it waits on rather than exiting.
fn refusal(text: &str) -> Option<String> {
    let at = text.find(RETRY)?;
    let before = &text[..at];
    let from = before.rfind("error").and_then(|e| before[..e].rfind('\n').map(|n| n + 1)).unwrap_or(0);
    let words = before[from..].split_whitespace().collect::<Vec<_>>().join(" ");
    let words = words.trim_start_matches(|c: char| !c.is_alphanumeric());
    Some(if words.is_empty() { "Claude didn't accept that code.".into() } else { words.to_string() })
}

/// setup-token's last words, where it ended some other way: the newest line
/// that says something, the code the reader pasted aside.
fn last_words(text: &str, code: Option<&str>) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .filter(|l| code.is_none_or(|c| !l.contains(c)))
        .filter(|l| !l.starts_with("Paste code"))
        .next_back()
        .unwrap_or("Claude didn't answer.")
        .to_string()
}

fn end(run: Option<Run>) {
    if let Some(mut run) = run {
        let _ = run.child.kill();
        let _ = run.child.wait();
    }
}

/// Starts `claude setup-token` and answers its sign-in link.
pub async fn start() -> Result<LoginStart, String> {
    let bin = crate::binpath::claude().await;
    if !bin.is_absolute() {
        return Err("Claude Code isn't installed here.".into());
    }
    tokio::task::spawn_blocking(move || start_blocking(&bin)).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))
}

fn start_blocking(bin: &std::path::Path) -> Result<LoginStart> {
    end(RUN.lock().unwrap().take());
    // Wide, so neither the link nor the token is wrapped across lines.
    let pair = native_pty_system()
        .openpty(PtySize { rows: 40, cols: 1000, pixel_width: 0, pixel_height: 0 })
        .context("couldn't open a terminal for claude")?;
    let mut cmd = CommandBuilder::new(bin);
    cmd.arg("setup-token");
    cmd.env("PATH", crate::harness::agent_path(bin));
    // The reader opens the link from Dray, on whichever machine they sit at;
    // this one may have no browser at all.
    cmd.env("BROWSER", "true");
    if let Some(home) = std::env::home_dir() {
        cmd.cwd(home);
    }
    let child = pair.slave.spawn_command(cmd).context("couldn't start claude setup-token")?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader()?;
    let writer = pair.master.take_writer()?;
    let out = Arc::new(Mutex::new(String::new()));
    let sink = out.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            sink.lock().unwrap().push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    });
    let mut run = Run { child, writer, out, _master: pair.master };

    let deadline = Instant::now() + URL_WAIT;
    loop {
        let raw = run.out.lock().unwrap().clone();
        if let Some(url) = find_url(&raw) {
            *RUN.lock().unwrap() = Some(run);
            return Ok(LoginStart { url });
        }
        if run.child.try_wait().ok().flatten().is_some() || Instant::now() > deadline {
            let words = last_words(&plain(&raw), None);
            end(Some(run));
            bail!("claude setup-token gave no sign-in link: {words}");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Types the reader's code into setup-token, and saves the token it answers
/// to the reader's Dray account for Cloud.
pub async fn finish(code: String) -> Result<(), String> {
    let code = code.trim().to_string();
    if code.is_empty() || code.len() > 2000 || code.chars().any(char::is_control) {
        return Err("That isn't a sign-in code.".into());
    }
    let token = tokio::task::spawn_blocking(move || finish_blocking(&code))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))?;
    crate::dray_account::cloud_api("PUT".into(), "accounts/claude".into(), Some(serde_json::json!({ "token": token })))
        .await
        .map(|_| ())
}

fn finish_blocking(code: &str) -> Result<String> {
    let mut run = RUN.lock().unwrap().take().ok_or_else(|| anyhow!("The sign-in ended. Start again."))?;
    let before = run.out.lock().unwrap().len();
    // Typed, then Enter on its own: Ink reads a pasted run with a newline
    // inside as text.
    run.writer.write_all(code.as_bytes())?;
    run.writer.flush()?;
    std::thread::sleep(Duration::from_millis(300));
    run.writer.write_all(b"\r")?;
    run.writer.flush()?;

    let deadline = Instant::now() + TOKEN_WAIT;
    loop {
        let text = plain(&run.out.lock().unwrap()[before..]);
        if let Some(token) = find_token(&text) {
            end(Some(run));
            return Ok(token);
        }
        if let Some(words) = refusal(&text) {
            end(Some(run));
            bail!("{words}");
        }
        if run.child.try_wait().ok().flatten().is_some() || Instant::now() > deadline {
            std::thread::sleep(Duration::from_millis(200));
            let text = plain(&run.out.lock().unwrap()[before..]);
            end(Some(run));
            bail!("{}", last_words(&text, Some(code)));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Ends a sign-in the reader walked away from.
pub async fn cancel() {
    let _ = tokio::task::spawn_blocking(|| end(RUN.lock().unwrap().take())).await;
}

/// Signs the reader's Cloud machines out of Claude.
pub async fn sign_out() -> Result<(), String> {
    crate::dray_account::cloud_api("DELETE".into(), "accounts/claude".into(), None).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the real `claude setup-token`: a link comes back, and a made-up
    /// code is refused with its error rather than waited on.
    #[test]
    #[ignore = "runs claude setup-token"]
    fn a_made_up_code_is_refused_by_claude() {
        let bin = std::path::PathBuf::from(std::env::var("CLAUDE_BIN").unwrap());
        let start = start_blocking(&bin).unwrap();
        assert!(start.url.contains("oauth/authorize"), "{}", start.url);
        let t = Instant::now();
        let err = finish_blocking("not-a-real-code#state").unwrap_err().to_string();
        eprintln!("refused in {:?}: {err}", t.elapsed());
        assert!(err.contains("OAuth error"), "{err}");
    }

    #[test]
    fn reads_the_link_off_an_osc8_hyperlink() {
        let raw = "Browser didn't open? Use the URL below to sign in (c to copy)\r\n\r\n\x1b]8;id=lu60lx;https://claude.com/cai/oauth/authorize?code=true&client_id=abc&state=xyz\x07https://claude.com/cai/oauth/authorize?code=true&client_id=abc&state=xyz\x1b]8;;\x07\r\n";
        assert_eq!(find_url(raw).as_deref(), Some("https://claude.com/cai/oauth/authorize?code=true&client_id=abc&state=xyz"));
        assert_eq!(find_url("Opening browser to sign in…"), None);
    }

    #[test]
    fn finds_the_token_and_strips_the_terminal() {
        let text = plain("\x1b[32m✓\x1b[0m Long-lived token created:\r\n\r\n\x1b[1msk-ant-oat01-AbCdEf_GhIj-KlMnOpQrStUvWxYz0123456789\x1b[22m\r\n");
        assert_eq!(find_token(&text).as_deref(), Some("sk-ant-oat01-AbCdEf_GhIj-KlMnOpQrStUvWxYz0123456789"));
        assert_eq!(find_token("sk-ant-oat01-short"), None);
    }

    /// As setup-token v2.1.332 drew a refused code, at 80 columns.
    #[test]
    fn a_refused_code_reads_as_its_error() {
        let raw = "\x1b[1C\x1b[1A\u{2718}\x1b[4GOAuth error: That code\x1b[27Gwasn't\x1b[34Gaccepted.\x1b[44GIt\x1b[47Gmay\x1b[51Gbe\x1b[54Gincomplete,\x1b[66Gexpired,\r\r\n\x1b[4Galready\x1b[12Gused.\r\r\n\r\r\n\x1b[2GPress\x1b[8GEnter\x1b[14Gto\x1b[17Gretry\r\r\n";
        assert_eq!(
            refusal(&plain(raw)).as_deref(),
            Some("OAuth error: That code wasn't accepted. It may be incomplete, expired, already used.")
        );
        assert_eq!(refusal("Finishing sign-in…"), None);
    }

    #[test]
    fn a_refusal_names_the_newest_line_never_the_code() {
        let text = "Paste code here if prompted\nabc#def\nOAuth error: Invalid code\n  \n";
        assert_eq!(last_words(text, Some("abc#def")), "OAuth error: Invalid code");
    }
}
