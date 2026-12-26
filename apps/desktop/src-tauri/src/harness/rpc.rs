//! The correlation core the two peer harnesses share: one task owning the
//! child's stdin, and the map of requests waiting on an answer.
//!
//! Framing stays with each harness — JSON-RPC for Codex, pi's flat `id`/`type`
//! lines — since that is where the two differ. What they do not differ on is
//! here: a request registers a slot before its line is written, an answer
//! settles the slot from wherever it was read, and giving up on an answer gives
//! up the slot too.

use anyhow::Result;
use serde_json::Value;
use std::{
    collections::HashMap,
    fmt::Display,
    hash::Hash,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader, Split},
    process::{ChildStdin, ChildStdout},
    sync::{mpsc, oneshot},
    time::Duration,
};

/// A child's output one line at a time, whatever bytes it holds. Tokio's own
/// `Lines` fails on a byte that is not UTF-8, which ends the reader under a
/// child still talking.
pub struct AgentLines<R = ChildStdout>(Split<BufReader<R>>);

impl<R: AsyncRead + Unpin> AgentLines<R> {
    pub fn new(out: R) -> Self {
        Self(BufReader::new(out).split(b'\n'))
    }

    /// The next line, `None` at the end. Cancel safe, as `Split` is.
    pub async fn next_line(&mut self) -> std::io::Result<Option<String>> {
        Ok(self.0.next_segment().await?.map(readable))
    }
}

/// A line's text, with what no JSON parser takes put as `U+FFFD`: bad UTF-8,
/// and half of an emoji's `\u` escape pair, which a JavaScript agent writes for
/// any text it cut in the middle of one. Either would otherwise cost the line.
fn readable(line: Vec<u8>) -> String {
    let mut line = String::from_utf8(line).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    if line.ends_with('\r') {
        line.pop();
    }
    if !line.contains("\\ud") && !line.contains("\\uD") {
        return line;
    }

    let unit = |bytes: &[u8], at: usize| {
        let hex = bytes.get(at..at + 6)?.strip_prefix(b"\\u")?;
        u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
    };
    let mut bytes = line.into_bytes();
    let mut at = 0;
    while at < bytes.len() {
        at += match (bytes[at], unit(&bytes, at)) {
            (b'\\', Some(0xD800..=0xDBFF)) if matches!(unit(&bytes, at + 6), Some(0xDC00..=0xDFFF)) => 12,
            (b'\\', Some(0xD800..=0xDFFF)) => {
                bytes[at..at + 6].copy_from_slice(b"\\ufffd");
                6
            }
            // Past the escaped character too, so `\\ud83d` stays a backslash and text.
            (b'\\', _) => 2,
            _ => 1,
        };
    }
    String::from_utf8(bytes).expect("ASCII written over ASCII")
}

/// What the writer task accepts.
///
/// `Close` exists because dropping a client cannot close stdin: every clone
/// holds a sender, and the read loop holds one for the life of the session. So
/// the only way to hand the child an EOF is to say so.
pub enum Outbound {
    Line(String),
    Close,
}

/// Spawns the one task allowed to write to `stdin`.
///
/// A queue rather than a lock because the read loop writes too. With a mutex
/// the reader would hold it across a line while answering an approval, and a
/// prompt arriving from the composer would wait behind it; worse, the reader
/// could block on a write while the thing unblocking that write is a line it
/// has not read yet.
pub fn spawn_writer(mut stdin: ChildStdin) -> mpsc::UnboundedSender<Outbound> {
    let (tx, mut rx) = mpsc::unbounded_channel::<Outbound>();

    tokio::spawn(async move {
        while let Some(message) = rx.recv().await {
            let Outbound::Line(line) = message else {
                // Falling out of the loop drops `stdin`, which closes it — the
                // EOF pi ends on.
                break;
            };

            if stdin.write_all(line.as_bytes()).await.is_err()
                || stdin.write_all(b"\n").await.is_err()
                || stdin.flush().await.is_err()
            {
                // The child is gone. The read loop sees the same thing and is
                // what reports it; there is nothing useful to say twice.
                break;
            }
        }
    });

    tx
}

/// A request the child refused, saying the same as before while keeping the
/// child's own error, which a caller can downcast to for its `data`.
#[derive(Debug)]
pub struct Refused<E> {
    text: String,
    pub error: E,
}

impl<E: Display> Refused<E> {
    pub fn new(what: &str, error: E) -> Self {
        Self { text: format!("{what} failed: {error}"), error }
    }
}

impl<E> Display for Refused<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl<E: std::fmt::Debug> std::error::Error for Refused<E> {}

/// A request the child never answered, by exiting or by staying silent.
#[derive(Debug)]
pub struct Unanswered {
    pub text: String,
    pub exited: bool,
}

impl Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Unanswered {}

/// What the child itself said on refusing a request, on either framing. `None`
/// for a child that never answered, or a line that never reached it.
pub fn refusal(err: &anyhow::Error) -> Option<String> {
    let json_rpc = || err.downcast_ref::<Refused<super::codex::rpc::RpcError>>().map(Refused::to_string);
    err.downcast_ref::<Refused<String>>().map(Refused::to_string).or_else(json_rpc)
}

/// The requests waiting on an answer, keyed by whatever id the harness mints.
///
/// A std mutex: nothing awaits under it, and the read loop settling an answer
/// must never park behind a request registering one. `None` once the child has
/// gone, so a request made after that is refused rather than left waiting.
pub struct Pending<K, E>(Arc<Mutex<Option<HashMap<K, oneshot::Sender<Result<Value, E>>>>>>);

impl<K, E> Clone for Pending<K, E> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K, E> std::fmt::Debug for Pending<K, E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pending")
    }
}

impl<K: Eq + Hash, E: Display + std::fmt::Debug + Send + Sync + 'static> Pending<K, E> {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Some(HashMap::new()))))
    }

    /// Opens a slot for `id`, before its line is written — what closes the race
    /// against an answer arriving before the write returns.
    pub fn register(&self, id: K) -> oneshot::Receiver<Result<Value, E>> {
        let (tx, rx) = oneshot::channel();
        if let Some(waiting) = self.0.lock().unwrap().as_mut() {
            waiting.insert(id, tx);
        }
        rx
    }

    /// Hands `id`'s slot back, for a line that was never written.
    pub fn forget(&self, id: &K) {
        self.0.lock().unwrap().as_mut().and_then(|waiting| waiting.remove(id));
    }

    /// Delivers an answer to whoever waits on `id`. `false` for an id nobody
    /// waits on, which is odd but never fatal: the caller may have given up,
    /// or the child may be confused. Reported, never panicked on.
    pub fn settle(&self, id: &K, outcome: Result<Value, E>) -> bool {
        match self.0.lock().unwrap().as_mut().and_then(|waiting| waiting.remove(id)) {
            // The receiver is gone when the caller timed out. Nothing to
            // report: it has already failed with a sentence naming the request.
            Some(waiter) => waiter.send(outcome).is_ok(),
            None => false,
        }
    }

    /// Fails every waiter, and every later one, for a child whose stdout has
    /// ended.
    ///
    /// Dropping the senders is what answers them: `wait` reads a dropped sender
    /// as "exited". The map is shared with every clone of the client, so the
    /// child going took nothing with it, and a request in flight sat out its
    /// whole timeout — under the session's lock, with Stop and sends behind it.
    pub fn fail_all(&self) {
        *self.0.lock().unwrap() = None;
    }

    /// Whether the child's stdout has ended, so nothing written now is answered.
    pub fn ended(&self) -> bool {
        self.0.lock().unwrap().is_none()
    }

    /// Waits on a registered slot, up to `timeout`. `what` names the request
    /// and `who` the child, for the sentence a failure carries.
    pub async fn wait(
        &self,
        id: &K,
        rx: oneshot::Receiver<Result<Value, E>>,
        timeout: Duration,
        what: &str,
        who: &str,
    ) -> Result<Value> {
        self.wait_while(id, rx, timeout, what, who, || false).await
    }

    /// [`Self::wait`], starting `timeout` over where `held` says the child is
    /// waiting on the reader rather than silent.
    pub async fn wait_while(
        &self,
        id: &K,
        mut rx: oneshot::Receiver<Result<Value, E>>,
        timeout: Duration,
        what: &str,
        who: &str,
        held: impl Fn() -> bool,
    ) -> Result<Value> {
        let answer = loop {
            match tokio::time::timeout(timeout, &mut rx).await {
                Err(_) if held() => continue,
                answer => break answer,
            }
        };
        match answer {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(error))) => Err(Refused::new(what, error).into()),
            // The sender was dropped without answering: the read loop reached
            // the end of the child's output and called `fail_all`.
            Ok(Err(_)) => Err(Unanswered { text: format!("{what} was never answered — {who} exited"), exited: true }.into()),
            // Giving up on the answer has to give up the slot too, or an
            // unresponsive child leaks one entry per attempt.
            Err(_) => {
                self.forget(id);
                Err(Unanswered { text: format!("{what} went unanswered for {}s", timeout.as_secs()), exited: false }.into())
            }
        }
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.lock().unwrap().as_ref().is_none_or(HashMap::is_empty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The read loop ending is the only notice a waiter gets that its child is
    /// gone. It must hear at once, in the "exited" words, and not sit out a
    /// timeout holding the session's lock.
    #[tokio::test]
    async fn a_waiter_learns_the_child_exited_without_waiting_out_its_timeout() {
        let pending: Pending<i64, String> = Pending::new();
        let before = pending.register(7);

        pending.fail_all();
        assert!(pending.is_empty());

        // A prompt sent as the child dies registers after its output ended.
        let after = pending.register(8);

        for (id, rx) in [(7, before), (8, after)] {
            let err = tokio::time::timeout(
                Duration::from_secs(1),
                pending.wait(&id, rx, Duration::from_secs(30), "turn/start", "the agent"),
            )
            .await
            .unwrap_or_else(|_| panic!("{id} sat out its timeout"))
            .unwrap_err();
            assert!(err.to_string().contains("the agent exited"), "{err}");
        }
    }
}
