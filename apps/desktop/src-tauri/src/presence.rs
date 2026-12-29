//! Tells every other machine's server whether the reader is at this computer,
//! so they hold phone alerts for every chat while they are: the desktop draws
//! its own banner, and a buzz on top of it is the same alert twice.
//!
//! At the computer = any input in any app in the last two minutes, the rule
//! the Mac's own server keeps for its own alerts (`push::at_the_computer`).
//! Read here rather than in the webview, which hears nothing outside its
//! window, and sent from here so a sleep can take it back before the machine
//! goes down. The chat on screen is told apart by `presence.ts`.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use tokio::sync::mpsc::UnboundedSender;

/// Input older than this and the reader has left.
const IDLE: f64 = 120.0;
/// How often idle is read.
const TICK: Duration = Duration::from_secs(10);
/// Well inside the server's 60s lease, so a held report never lapses mid-use.
const RENEW: Duration = Duration::from_secs(20);

/// When this machine last said it was going to sleep, as wall time: the
/// monotonic clock stops across a Mac's sleep, and input from before it says
/// nothing about who is there after.
static ASLEEP_AT: std::sync::Mutex<Option<SystemTime>> = std::sync::Mutex::new(None);

/// Sleeps announced so far, which the reporter watches for.
static SLEEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The last input an app said its own window took.
static TOUCHED: std::sync::Mutex<Option<SystemTime>> = std::sync::Mutex::new(None);

/// The reader typed or pointed in the app's own window, for one running where
/// [`crate::apps::idle_seconds`] can't hear it: a native Wayland window. True
/// where they were away until now.
pub fn touched() -> bool {
    let away = !touched_lately();
    *TOUCHED.lock().unwrap_or_else(|e| e.into_inner()) = Some(SystemTime::now());
    away
}

/// Whether [`touched`] alone has the reader at this computer.
pub fn touched_lately() -> bool {
    here(*TOUCHED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Whether the reader is at this computer now. Unknown idle, a desktop that
/// cannot say, is not at it: the phone then hears as it did before.
fn at_computer() -> bool {
    let heard = crate::apps::idle_seconds().map(|idle| SystemTime::now() - Duration::from_secs_f64(idle));
    here(heard) || touched_lately()
}

fn here(last_input: Option<SystemTime>) -> bool {
    let slept = *ASLEEP_AT.lock().unwrap_or_else(|e| e.into_inner());
    here_at(last_input, slept, SystemTime::now())
}

/// Input from after `now`, a clock since set back, says nothing.
fn here_at(last_input: Option<SystemTime>, slept: Option<SystemTime>, now: SystemTime) -> bool {
    last_input.is_some_and(|last| {
        now.duration_since(last).is_ok_and(|idle| idle.as_secs_f64() < IDLE) && slept.is_none_or(|at| last > at)
    })
}

/// What each server was last told, on which socket, and when.
struct Told {
    present: bool,
    at: Instant,
    socket: UnboundedSender<String>,
}

/// Whether `server` needs telling: its socket is new, the answer moved, or a
/// held report is due its renewal. A server never told and not to be held
/// hears nothing.
fn due(last: Option<&Told>, socket: &UnboundedSender<String>, present: bool, now: Instant) -> bool {
    let Some(last) = last else { return present };
    // A new socket holds nothing yet, which is already "not here".
    if !last.socket.same_channel(socket) {
        return present;
    }
    last.present != present || present && now - last.at >= RENEW
}

fn say(socket: &UnboundedSender<String>, present: bool) {
    let _ = socket.send(crate::servers::unanswered_call("set_present", json!({ "present": present })));
}

/// The reporter, for the app's life. A server from before `set_present`
/// answers `unknown command`, which no one reads.
pub async fn run() {
    let mut told: HashMap<String, Told> = HashMap::new();
    let mut sleeps = 0;
    loop {
        // Every server heard "not here" at the sleep, behind `told`'s back, and a
        // tick racing the sleep may have said "here" after it: each is told the
        // answer now once, so a reader back at the computer is held at once.
        let slept = SLEEPS.load(std::sync::atomic::Ordering::SeqCst);
        let woke = slept != sleeps;
        sleeps = slept;
        let present = at_computer();
        let now = Instant::now();
        let remotes = crate::servers::connected_remotes();
        told.retain(|id, _| remotes.iter().any(|(r, _)| r == id));
        for (id, socket) in remotes {
            if woke || due(told.get(&id), &socket, present, now) {
                say(&socket, present);
                told.insert(id, Told { present, at: now, socket });
            }
        }
        tokio::time::sleep(TICK).await;
    }
}

/// The machine is going to sleep: every server lets go now, rather than when
/// its lease runs out, and input from before the sleep no longer counts.
pub fn going_to_sleep() {
    *ASLEEP_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(SystemTime::now());
    SLEEPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    for (_, socket) in crate::servers::connected_remotes() {
        say(&socket, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn here_for_two_minutes_after_the_last_input_unless_the_machine_slept() {
        let now = SystemTime::now();
        let ago = |seconds| Some(now - Duration::from_secs(seconds));
        assert!(here_at(ago(119), None, now));
        assert!(!here_at(ago(120), None, now));
        assert!(!here_at(None, None, now), "a desktop that can't say");
        assert!(!here_at(ago(20), ago(10), now), "input from before the sleep");
        assert!(here_at(ago(5), ago(10), now));
        assert!(!here_at(Some(now + Duration::from_secs(60)), None, now), "the clock was set back");
    }

    #[test]
    fn tells_a_server_on_a_change_a_renewal_or_a_new_socket() {
        let (socket, _rx) = tokio::sync::mpsc::unbounded_channel();
        let (fresh, _rx2) = tokio::sync::mpsc::unbounded_channel();
        let now = Instant::now();
        assert!(!due(None, &socket, false, now), "nothing to let go of");
        assert!(due(None, &socket, true, now));
        let held = Told { present: true, at: now, socket: socket.clone() };
        assert!(!due(Some(&held), &socket, true, now + RENEW / 2));
        assert!(due(Some(&held), &socket, true, now + RENEW), "the lease is renewed");
        assert!(due(Some(&held), &socket, false, now + Duration::from_secs(1)), "let go at once");
        assert!(due(Some(&held), &fresh, true, now + Duration::from_secs(1)), "a new socket holds nothing yet");
        let away = Told { present: false, at: now, socket: socket.clone() };
        assert!(!due(Some(&away), &socket, false, now + RENEW * 3), "an away report needs no renewal");
        assert!(!due(Some(&away), &fresh, false, now), "a new socket already holds nothing");
    }
}
