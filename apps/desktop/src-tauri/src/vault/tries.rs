//! The limit on wrong tries at the vault's passphrase (#2488): after five,
//! every further one is refused for a minute, then two, up to an hour, until
//! the right one resets the count. One count for the server's vault, so every
//! client and every way of trying shares it, kept in `vault-tries.json` so a
//! restart doesn't clear it.
//!
//! The wait runs on the monotonic clock, which no change of the time moves.
//! Only a restart reads the wall clock, and only for what is left of a wait
//! it can never lengthen. Moving that clock forward, like deleting the file,
//! takes the server's own account, which could read `vault.json` and guess
//! without asking the server at all.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Wrong tries before the first wait.
const FREE: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    wrong: u32,
    /// The last wrong try, in unix milliseconds.
    at: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Tries {
    wrong: u32,
    until: Option<Instant>,
}

/// None until read off disk.
static TRIES: Mutex<Option<Tries>> = Mutex::new(None);

fn wait_after(wrong: u32) -> Duration {
    match wrong.checked_sub(FREE) {
        None => Duration::ZERO,
        Some(more) => (FIRST_WAIT * (1 << more.min(6))).min(LONGEST_WAIT),
    }
}

impl Tries {
    /// `wrong` tries, the last of them at `now`.
    fn new(wrong: u32, now: Instant) -> Self {
        Self { wrong, until: Some(now + wait_after(wrong)) }
    }

    fn left(&self, now: Instant) -> Option<Duration> {
        self.until?.checked_duration_since(now).filter(|left| !left.is_zero())
    }
}

/// What `kept` means at `wall`, and what to keep from here on: a last try
/// still to come is a clock set back, so it counts as now, or every restart
/// until that time came round would start the wait again.
fn read(kept: Kept, wall: i64, now: Instant) -> (Tries, Kept) {
    let at = kept.at.min(wall);
    let passed = Duration::from_millis(wall.saturating_sub(at).unsigned_abs());
    let left = wait_after(kept.wrong).saturating_sub(passed);
    (Tries { wrong: kept.wrong, until: Some(now + left) }, Kept { at, ..kept })
}

fn wall() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

async fn path() -> Result<std::path::PathBuf> {
    Ok(super::secrets_root().await?.join("vault-tries.json"))
}

/// Failing to keep the count never stops the owner: it still holds in memory.
async fn write(kept: Kept) {
    let written = async { crate::secrets::write_private(path().await?, serde_json::to_vec(&kept)?).await };
    if let Err(e) = written.await {
        eprintln!("[vault] could not keep the count of wrong tries: {e:#}");
    }
}

/// Reads the count once a run. A missing or damaged file counts none.
pub(super) async fn load() {
    if TRIES.lock().unwrap().is_some() {
        return;
    }
    let bytes = match path().await {
        Ok(path) => tokio::fs::read(path).await.unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let kept: Kept = serde_json::from_slice(&bytes).unwrap_or_default();
    let (tries, keep) = read(kept, wall(), Instant::now());
    TRIES.lock().unwrap().get_or_insert(tries);
    if keep != kept {
        write(keep).await;
    }
}

/// How long until the next try is taken, none where one is taken now.
pub(super) fn left() -> Option<Duration> {
    TRIES.lock().unwrap().and_then(|t| t.left(Instant::now()))
}

/// Counts a try as wrong before it is checked, answering what stood before:
/// a client that hangs up, or a server killed, once the answer is late enough
/// to mean wrong has still spent its try.
pub(super) async fn charge() -> Tries {
    let before = TRIES.lock().unwrap().unwrap_or_default();
    record(before.wrong.saturating_add(1)).await;
    before
}

/// A charged try was wrong: its wait runs from now.
pub(super) async fn wrong(before: Tries) {
    record(before.wrong.saturating_add(1)).await;
}

async fn record(wrong: u32) {
    *TRIES.lock().unwrap() = Some(Tries::new(wrong, Instant::now()));
    write(Kept { wrong, at: wall() }).await;
}

/// Takes a charge back where the passphrase was never judged.
pub(super) async fn refund(before: Tries) {
    *TRIES.lock().unwrap() = Some(before);
    // Its own wait had run out for the try to be taken at all.
    write(Kept { wrong: before.wrong, at: 0 }).await;
}

/// The right passphrase, a first one, or a vault started over.
pub(super) async fn clear() {
    *TRIES.lock().unwrap() = Some(Tries::default());
    let Ok(path) = path().await else { return };
    match tokio::fs::remove_file(path).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("[vault] could not clear the count of wrong tries: {e}");
        }
        _ => {}
    }
}

/// Whole seconds left, rounded up, as clients count them down.
pub(super) fn seconds(left: Duration) -> u32 {
    left.as_millis().div_ceil(1000) as u32
}

/// The refusal, in the words every client draws. `vaultWait.ts` says it the
/// same way and reads the time back out of it.
pub(super) fn words(left: Duration) -> String {
    match seconds(left) {
        s if s < 60 => format!("Too many tries. Try again in {s} sec."),
        s => format!("Too many tries. Try again in {} min.", s.div_ceil(60)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);
    const WALL: i64 = 1_800_000_000_000;

    fn after(kept: Kept, wall: i64) -> Option<Duration> {
        let now = Instant::now();
        read(kept, wall, now).0.left(now)
    }

    #[test]
    fn five_wrong_tries_start_a_wait_that_doubles_to_an_hour() {
        for free in 0..5 {
            assert_eq!(wait_after(free), Duration::ZERO, "{free} wrong");
        }
        let minutes: Vec<u64> = (5..13).map(|n| wait_after(n).as_secs() / 60).collect();
        assert_eq!(minutes, [1, 2, 4, 8, 16, 32, 60, 60]);
        assert_eq!(wait_after(u32::MAX), LONGEST_WAIT);
    }

    #[test]
    fn a_wait_ends_on_time_and_not_before() {
        let now = Instant::now();
        let tries = Tries::new(6, now);
        assert_eq!(tries.left(now), Some(2 * MIN));
        assert_eq!(tries.left(now + MIN), Some(MIN));
        assert_eq!(tries.left(now + 2 * MIN), None);
        assert_eq!(Tries::new(4, now).left(now), None);
    }

    #[test]
    fn a_restart_leaves_what_was_left_of_the_wait() {
        let kept = Kept { wrong: 7, at: WALL };
        assert_eq!(after(kept, WALL + 60_000), Some(3 * MIN));
        assert_eq!(after(kept, WALL + 240_000), None);
        assert_eq!(read(kept, WALL + 240_000, Instant::now()).0.wrong, 7, "the count outlives its wait");
    }

    #[test]
    fn a_clock_set_back_neither_ends_the_wait_nor_stretches_it() {
        let kept = Kept { wrong: 5, at: WALL };
        let year = 365 * 24 * 60 * 60 * 1000;
        let now = Instant::now();
        let (tries, keep) = read(kept, WALL - year, now);
        assert_eq!(tries.left(now), Some(MIN), "the whole wait, never a year");
        assert_eq!(after(keep, WALL - year + 60_000), None, "and the next restart doesn't start it again");
    }

    #[test]
    fn a_clock_set_forward_ends_at_most_the_wait_a_restart_reads() {
        assert_eq!(after(Kept { wrong: 5, at: WALL }, WALL + 86_400_000), None);
        let now = Instant::now();
        assert_eq!(Tries::new(5, now).left(now), Some(MIN), "a running server reads no wall clock");
    }

    #[test]
    fn no_file_however_damaged_waits_past_an_hour() {
        for at in [i64::MIN, -1, 0, WALL, i64::MAX] {
            for wall in [i64::MIN, 0, WALL, i64::MAX] {
                let left = after(Kept { wrong: u32::MAX, at }, wall);
                assert!(left.unwrap_or_default() <= LONGEST_WAIT, "at {at}, wall {wall}: {left:?}");
            }
        }
    }

    #[test]
    fn the_words_round_up() {
        assert_eq!(words(4 * MIN), "Too many tries. Try again in 4 min.");
        assert_eq!(words(3 * MIN + Duration::from_millis(1)), "Too many tries. Try again in 4 min.");
        assert_eq!(words(MIN), "Too many tries. Try again in 1 min.");
        assert_eq!(words(Duration::from_millis(58_200)), "Too many tries. Try again in 59 sec.");
    }
}
