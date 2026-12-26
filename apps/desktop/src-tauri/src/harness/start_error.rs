//! Why an agent that ran died before its session opened. Its own stderr is the
//! only place that says, so the end of it is held here until the session is up,
//! read into one of a fixed list, and never sent or kept.

use std::process::ExitStatus;
use std::sync::{Arc, Mutex};

use super::rpc::Unanswered;
use crate::analytics::StartFailure;

/// Enough for a stack trace and what is printed around it.
const KEPT: usize = 8 * 1024;

/// The last of what a child wrote to stderr.
#[derive(Clone, Default)]
pub struct StderrTail(Arc<Mutex<String>>);

impl StderrTail {
    pub fn push(&self, line: &str) {
        let mut held = self.0.lock().unwrap();
        held.push_str(line);
        held.push('\n');
        if held.len() > KEPT {
            let mut cut = held.len() - KEPT;
            while !held.is_char_boundary(cut) {
                cut += 1;
            }
            held.drain(..cut);
        }
    }
}

/// A start that failed on the child exiting, saying what `inner` says.
#[derive(Debug)]
pub struct Died {
    inner: anyhow::Error,
    pub reason: StartFailure,
}

impl std::fmt::Display for Died {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.inner)
    }
}

impl std::error::Error for Died {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.inner.source()
    }
}

/// `error` carrying why the child exited, where it did. One still running and
/// silent, or that answered with a refusal, comes back as it was.
pub async fn died(error: anyhow::Error, tail: &StderrTail, status: Option<ExitStatus>) -> anyhow::Error {
    if status.is_none() && !error.downcast_ref::<Unanswered>().is_some_and(|e| e.exited) {
        return error;
    }
    // Its stderr is read by another task, which can still be on its last lines.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let words = from_words(&tail.0.lock().unwrap());
    let reason = words.unwrap_or(if status.is_some_and(killed) { StartFailure::Killed } else { StartFailure::Exited });
    Died { inner: error, reason }.into()
}

#[cfg(unix)]
fn killed(status: ExitStatus) -> bool {
    std::os::unix::process::ExitStatusExt::signal(&status).is_some()
}

#[cfg(not(unix))]
fn killed(_: ExitStatus) -> bool {
    false
}

/// What stopped an agent, in the words of the agents, Node.js and the loaders
/// they run on. pi warns of no provider on starts that work, so its `/login`
/// says nothing here.
fn from_words(text: &str) -> Option<StartFailure> {
    use StartFailure::*;
    let text = text.to_lowercase();
    let says = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
    Some(if says(&["failed to load extension", "extension error"]) {
        BadExtension
    } else if says(&["unknown option", "unexpected argument", "unrecognized option", "unrecognized subcommand"]) {
        UnknownOption
    } else if says(&["does not provide an export named", "err_unknown_builtin_module", "unsupported engine", "syntaxerror"]) {
        NodeTooOld
    } else if says(&["node: no such file", "node: not found", "node: command not found"]) {
        NodeMissing
    } else if says(&["bad cpu type", "exec format error", "library not loaded", "error while loading shared libraries"]) {
        WrongBuild
    } else if says(&["err_module_not_found", "cannot find module"]) {
        BrokenInstall
    } else if says(&["enospc", "no space left"]) {
        DiskFull
    } else if says(&["emfile", "too many open files"]) {
        TooManyFiles
    } else if says(&["eacces", "eperm", "permission denied", "operation not permitted"]) {
        PermissionDenied
    } else if says(&["not a valid pi session", "session not found"]) {
        SessionMissing
    } else if says(&["heap out of memory", "enomem", "cannot allocate memory"]) {
        OutOfMemory
    } else if says(&["authentication required", "not logged in", "not signed in"]) {
        SignedOut
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::start_failure;

    /// Each as pi 1.11.0, grok or Node.js printed it on a start that failed.
    #[test]
    fn a_dead_start_is_named_by_what_it_printed() {
        let told = |text: &str| from_words(text);
        assert_eq!(
            told("Error: Failed to load extension \"/home/asha/.pi/agent/extensions/x.ts\": Failed to load extension: boom\nWarning: No models available. Use /login to log into a provider"),
            Some(StartFailure::BadExtension)
        );
        assert_eq!(told("Error: Unknown option: --nonsense"), Some(StartFailure::UnknownOption));
        assert_eq!(told("error: unexpected argument '--nope' found"), Some(StartFailure::UnknownOption));
        assert_eq!(
            told("SyntaxError: The requested module 'node:module' does not provide an export named 'enableCompileCache'\nNode.js v20.20.2"),
            Some(StartFailure::NodeTooOld)
        );
        assert_eq!(told("env: node: No such file or directory"), Some(StartFailure::NodeMissing));
        assert_eq!(told("Error: EACCES: permission denied, mkdir '/home/asha/.pi/agent/trust.json.lock'"), Some(StartFailure::PermissionDenied));
        assert_eq!(told("Error: Session file is not a valid pi session: /home/asha/x.jsonl"), Some(StartFailure::SessionMissing));
        assert_eq!(told("Warning: No models available. Use /login to log into a provider"), None);
    }

    /// The reader's sentence is the same with the reason on it, and the reason
    /// is found under the context a harness adds after.
    #[tokio::test]
    async fn the_reason_rides_the_error_and_changes_no_words() {
        let gone = || anyhow::Error::from(Unanswered { text: "get_state was never answered — pi exited".into(), exited: true });
        let tail = StderrTail::default();
        let err = died(gone(), &tail, None).await.context("pi exited during the handshake");
        assert_eq!(format!("{err:#}"), "pi exited during the handshake: get_state was never answered — pi exited");
        assert_eq!(start_failure(&err), StartFailure::Exited);

        tail.push("Error: Failed to load extension");
        assert_eq!(start_failure(&died(gone(), &tail, None).await), StartFailure::BadExtension);

        let silent = Unanswered { text: "get_state went unanswered for 45s".into(), exited: false };
        assert_eq!(start_failure(&died(silent.into(), &tail, None).await), StartFailure::TimedOut);
    }

    #[test]
    fn the_tail_keeps_the_end() {
        let tail = StderrTail::default();
        for _ in 0..KEPT {
            tail.push("é");
        }
        tail.push("last");
        let held = tail.0.lock().unwrap();
        assert!(held.len() <= KEPT && held.ends_with("last\n"));
    }
}
