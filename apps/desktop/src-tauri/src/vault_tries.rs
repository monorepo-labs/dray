//! The limit on wrong vault passphrases (#2488): after [`FREE`] of them, no try
//! is checked for a minute, and each wrong one after that doubles the wait, up
//! to an hour. The count is the vault's, so every client shares it, and sits in
//! `vault-tries.json` beside `vault.json`, so a restart keeps it.
//!
//! A running server times the wait on a clock nobody can set. The file holds
//! wall time, the only kind that outlives a reboot, and a clock found behind it
//! starts the wait over rather than trusting the difference.

use std::future::Future;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Wrong tries before the first wait.
const FREE: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);

/// Both clocks, read together.
#[derive(Debug, Clone, Copy)]
struct Now {
    /// Milliseconds since the epoch, as the machine's clock says.
    wall: u64,
    /// Only runs forward, whatever the wall clock is set to.
    steady: Duration,
}

/// Wall time and no wait: the wait follows from `wrong` alone, so no damaged
/// or edited file can name one longer than an hour.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    wrong: u32,
    /// The last wrong try, in milliseconds since the epoch.
    at: u64,
}

#[derive(Debug, Default)]
struct Tries {
    wrong: u32,
    /// On the steady clock.
    until: Duration,
}

/// Why a try did not open the vault.
#[derive(Debug)]
pub enum Refused {
    /// Not checked: this much of the wait is left.
    Waiting(Duration),
    /// Checked and wrong, with the wait it began, if any.
    Wrong(Option<Duration>),
    Failed(anyhow::Error),
}

pub struct Limit {
    /// Held over a whole try, so two at once can't both pass the wait before
    /// either is counted.
    one: tokio::sync::Mutex<()>,
    tries: Mutex<Tries>,
    loaded: tokio::sync::OnceCell<()>,
    clock: Box<dyn Fn() -> Now + Send + Sync>,
}

impl Limit {
    /// No wrong tries yet, on the machine's clocks.
    pub fn new() -> Self {
        Self::with(now)
    }

    fn with(clock: impl Fn() -> Now + Send + Sync + 'static) -> Self {
        Self {
            one: tokio::sync::Mutex::new(()),
            tries: Mutex::default(),
            loaded: tokio::sync::OnceCell::new(),
            clock: Box::new(clock),
        }
    }

    /// Takes up the count `file` holds, once: every try does it too, so one that
    /// beats the server's own start is held to it.
    pub async fn load(&self, file: &Path) {
        self.loaded.get_or_init(|| self.read(file)).await;
    }

    /// A missing or damaged file is no count.
    async fn read(&self, file: &Path) {
        let saved: Saved = match tokio::fs::read(file).await {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("[vault] {} is damaged, so the count starts over: {e}", file.display());
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        let now = (self.clock)();
        let wait = wait_after(saved.wrong);
        // A clock behind the last try was set back, so how long ago that was is
        // unknown. Written down, or every restart until it catches up would wait anew.
        let set_back = saved.at > now.wall && !wait.is_zero();
        let since = Duration::from_millis(now.wall.saturating_sub(saved.at));
        *self.tries.lock().unwrap() = Tries { wrong: saved.wrong, until: now.steady + wait.saturating_sub(since) };
        if set_back {
            save(file, &Saved { wrong: saved.wrong, at: now.wall }).await;
        }
    }

    /// What is left of the wait, none where a try would be checked.
    pub fn left(&self) -> Option<Duration> {
        let left = self.tries.lock().unwrap().until.saturating_sub((self.clock)().steady);
        (!left.is_zero()).then_some(left)
    }

    /// Runs `check`, which answers `None` for a wrong passphrase, unless a wait
    /// is on. A wrong one is counted, a right one clears the count, and a check
    /// that failed for another reason does neither.
    pub async fn attempt<T>(&self, file: &Path, check: impl Future<Output = Result<Option<T>>>) -> Result<T, Refused> {
        self.load(file).await;
        let _one = self.one.lock().await;
        if let Some(left) = self.left() {
            return Err(Refused::Waiting(left));
        }
        match check.await {
            Ok(Some(opened)) => {
                self.forget(file).await;
                Ok(opened)
            }
            Ok(None) => {
                let now = (self.clock)();
                let (wrong, wait) = {
                    let mut tries = self.tries.lock().unwrap();
                    tries.wrong = tries.wrong.saturating_add(1);
                    let wait = wait_after(tries.wrong);
                    tries.until = now.steady + wait;
                    (tries.wrong, wait)
                };
                save(file, &Saved { wrong, at: now.wall }).await;
                Err(Refused::Wrong((!wait.is_zero()).then_some(wait)))
            }
            Err(e) => Err(Refused::Failed(e)),
        }
    }

    /// Starts the count over, for a passphrase newly set or a vault reset.
    pub async fn clear(&self, file: &Path) {
        self.load(file).await;
        let _one = self.one.lock().await;
        self.forget(file).await;
    }

    async fn forget(&self, file: &Path) {
        *self.tries.lock().unwrap() = Tries::default();
        match tokio::fs::remove_file(file).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                eprintln!("[vault] could not clear the count of wrong tries: {e}");
            }
            _ => {}
        }
    }
}

/// What a client shows while the wait runs. The desktop counts down in the
/// same words ([vaultWait.ts](../../src/lib/vaultWait.ts)); the phones draw these.
pub fn too_many(left: Duration) -> String {
    let secs = left.as_millis().div_ceil(1000).max(1);
    match secs {
        ..60 => format!("Too many tries. Try again in {secs} sec."),
        _ => format!("Too many tries. Try again in {} min.", secs.div_ceil(60)),
    }
}

fn wait_after(wrong: u32) -> Duration {
    match wrong.checked_sub(FREE) {
        None => Duration::ZERO,
        // Six doublings pass the hour, so a count of any size stops there.
        Some(over) => (FIRST_WAIT * (1 << over.min(6))).min(LONGEST_WAIT),
    }
}

/// A count that can't be written still holds until the server restarts.
async fn save(file: &Path, saved: &Saved) {
    let written = match serde_json::to_vec(saved) {
        Ok(bytes) => crate::secrets::write_private(file.to_path_buf(), bytes).await,
        Err(e) => Err(e.into()),
    };
    if let Err(e) = written {
        eprintln!("[vault] could not save the count of wrong tries: {e:#}");
    }
}

fn now() -> Now {
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    Now { wall: wall.as_millis() as u64, steady: steady() }
}

/// Counts time asleep too, which `Instant` leaves out on Linux and a Mac: a
/// wait should not be longer for a lid that was shut.
#[cfg(unix)]
fn steady() -> Duration {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const CLOCK: libc::clockid_t = libc::CLOCK_BOOTTIME;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const CLOCK: libc::clockid_t = libc::CLOCK_MONOTONIC;
    let mut at = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `at` is a valid timespec for the call to fill.
    unsafe { libc::clock_gettime(CLOCK, &mut at) };
    Duration::new(at.tv_sec as u64, at.tv_nsec as u32)
}

#[cfg(not(unix))]
fn steady() -> Duration {
    static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    const MIN: u64 = 60;

    /// A machine whose clocks the test moves, and the count's file on it.
    struct Machine {
        now: Arc<Mutex<Now>>,
        file: PathBuf,
        checked: AtomicU32,
    }

    impl Machine {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("dray-tries-{}", uuid::Uuid::now_v7()));
            std::fs::create_dir_all(&dir).unwrap();
            let now = Now { wall: 1_800_000_000_000, steady: Duration::from_secs(500) };
            Self { now: Arc::new(Mutex::new(now)), file: dir.join("vault-tries.json"), checked: AtomicU32::new(0) }
        }

        /// The server as it starts, reading what the last one left.
        async fn start(&self) -> Limit {
            let now = self.now.clone();
            let limit = Limit::with(move || *now.lock().unwrap());
            limit.load(&self.file).await;
            limit
        }

        fn pass(&self, secs: u64) {
            let mut now = self.now.lock().unwrap();
            now.wall += secs * 1000;
            now.steady += Duration::from_secs(secs);
        }

        /// Someone sets the clock: no time passes.
        fn set_clock(&self, secs: i64) {
            let mut now = self.now.lock().unwrap();
            now.wall = now.wall.checked_add_signed(secs * 1000).unwrap();
        }

        async fn attempt(&self, limit: &Limit, right: bool) -> Result<(), Refused> {
            limit
                .attempt(&self.file, async {
                    self.checked.fetch_add(1, Ordering::SeqCst);
                    tokio::task::yield_now().await;
                    Ok(right.then_some(()))
                })
                .await
        }

        async fn wrong(&self, limit: &Limit, times: u32) -> Option<u64> {
            let mut wait = None;
            for _ in 0..times {
                match self.attempt(limit, false).await {
                    Err(Refused::Wrong(began)) => wait = began.map(|w| w.as_secs()),
                    other => panic!("not checked: {other:?}"),
                }
            }
            wait
        }

        fn checked(&self) -> u32 {
            self.checked.load(Ordering::SeqCst)
        }
    }

    impl Drop for Machine {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.file.parent().unwrap());
        }
    }

    fn left(limit: &Limit) -> u64 {
        limit.left().unwrap_or_default().as_secs()
    }

    #[tokio::test]
    async fn the_fifth_wrong_try_waits_a_minute_and_each_after_it_twice_as_long_up_to_an_hour() {
        let m = Machine::new();
        let limit = m.start().await;
        assert_eq!(m.wrong(&limit, 4).await, None);
        assert_eq!(limit.left(), None);
        for minutes in [1, 2, 4, 8, 16, 32, 60, 60, 60] {
            assert_eq!(m.wrong(&limit, 1).await, Some(minutes * MIN));
            m.pass(minutes * MIN - 1);
            assert_eq!(left(&limit), 1);
            m.pass(1);
            assert_eq!(limit.left(), None);
        }
    }

    #[tokio::test]
    async fn a_try_during_the_wait_is_neither_checked_nor_counted_even_a_right_one() {
        let m = Machine::new();
        let limit = m.start().await;
        m.wrong(&limit, 5).await;
        for right in [true, false, true] {
            assert!(matches!(m.attempt(&limit, right).await, Err(Refused::Waiting(l)) if l.as_secs() == MIN));
        }
        assert_eq!(m.checked(), 5);
        m.pass(MIN);
        assert_eq!(m.wrong(&limit, 1).await, Some(2 * MIN), "the refused ones did not add to the count");
    }

    #[tokio::test]
    async fn the_right_passphrase_or_a_reset_starts_the_count_over() {
        let m = Machine::new();
        let limit = m.start().await;
        m.wrong(&limit, 5).await;
        m.pass(MIN);
        assert!(m.attempt(&limit, true).await.is_ok());
        assert!(!m.file.exists());
        assert_eq!(m.wrong(&limit, 4).await, None);
        assert_eq!(m.wrong(&limit, 1).await, Some(MIN));
        limit.clear(&m.file).await;
        assert_eq!(limit.left(), None);
        assert_eq!(m.wrong(&m.start().await, 4).await, None);
    }

    #[tokio::test]
    async fn a_check_that_failed_for_another_reason_is_not_a_wrong_try() {
        let m = Machine::new();
        let limit = m.start().await;
        m.wrong(&limit, 4).await;
        let broken = limit.attempt(&m.file, async { anyhow::bail!("vault.json is damaged") as Result<Option<()>> }).await;
        assert!(matches!(broken, Err(Refused::Failed(_))));
        assert_eq!(limit.left(), None);
    }

    #[tokio::test]
    async fn a_restart_keeps_the_count_and_what_is_left_of_the_wait() {
        let m = Machine::new();
        let limit = m.start().await;
        m.wrong(&limit, 4).await;
        let limit = m.start().await;
        assert_eq!(m.wrong(&limit, 1).await, Some(MIN));
        m.pass(20);
        // The steady clock starts over with the machine.
        m.now.lock().unwrap().steady = Duration::from_secs(3);
        let limit = m.start().await;
        assert_eq!(left(&limit), 40);
        assert!(matches!(m.attempt(&limit, true).await, Err(Refused::Waiting(_))));
        m.pass(40);
        let limit = m.start().await;
        assert_eq!(m.wrong(&limit, 1).await, Some(2 * MIN));
    }

    #[tokio::test]
    async fn tries_at_once_cannot_slip_past_the_limit() {
        let m = Machine::new();
        let limit = m.start().await;
        m.wrong(&limit, 3).await;
        let all = futures_util::future::join_all((0..20).map(|_| m.attempt(&limit, false))).await;
        assert_eq!(m.checked(), 5, "two were left before the wait");
        assert_eq!(all.iter().filter(|r| matches!(r, Err(Refused::Waiting(_)))).count(), 18);
        assert_eq!(left(&limit), MIN);
    }

    #[tokio::test]
    async fn a_clock_moved_either_way_leaves_a_running_wait_alone() {
        let m = Machine::new();
        let limit = m.start().await;
        m.wrong(&limit, 5).await;
        m.pass(10);
        for moved in [-86_400 * 365, 86_400 * 700, -30] {
            m.set_clock(moved);
            assert_eq!(left(&limit), 50);
        }
        m.pass(50);
        assert_eq!(limit.left(), None);
    }

    #[tokio::test]
    async fn a_clock_set_back_before_a_restart_waits_once_more_and_no_longer() {
        let m = Machine::new();
        m.wrong(&m.start().await, 5).await;
        m.pass(50);
        m.set_clock(-86_400 * 365);
        let limit = m.start().await;
        assert_eq!(left(&limit), MIN, "not ended early, nor a year long");
        m.pass(45);
        assert_eq!(left(&m.start().await), 15, "a second restart does not start it over");
        m.pass(15);
        assert_eq!(m.start().await.left(), None);
    }

    #[tokio::test]
    async fn a_clock_set_forward_before_a_restart_keeps_the_count() {
        let m = Machine::new();
        m.wrong(&m.start().await, 5).await;
        m.set_clock(86_400);
        let limit = m.start().await;
        assert_eq!(limit.left(), None);
        assert_eq!(m.wrong(&limit, 1).await, Some(2 * MIN));
    }

    #[tokio::test]
    async fn a_lost_or_damaged_file_never_locks_the_owner_out() {
        let m = Machine::new();
        m.wrong(&m.start().await, 5).await;
        std::fs::remove_file(&m.file).unwrap();
        assert_eq!(m.start().await.left(), None);
        for damaged in ["", "{", "null", "[]", r#"{"wrong":-1,"at":0}"#, r#"{"wrong":99999999999,"at":0}"#, r#"{"wrong":9}"#] {
            std::fs::write(&m.file, damaged).unwrap();
            assert_eq!(m.start().await.left(), None, "{damaged}");
        }
        std::fs::write(&m.file, format!(r#"{{"wrong":{},"at":{}}}"#, u32::MAX, u64::MAX)).unwrap();
        let limit = m.start().await;
        assert_eq!(left(&limit), 60 * MIN);
        m.pass(60 * MIN);
        assert_eq!(m.wrong(&limit, 1).await, Some(60 * MIN));
        m.pass(60 * MIN);
        assert!(m.attempt(&limit, true).await.is_ok());
    }

    #[test]
    fn the_wait_is_said_in_minutes_then_seconds() {
        let said = |ms| too_many(Duration::from_millis(ms));
        assert_eq!(said(240_000), "Too many tries. Try again in 4 min.");
        assert_eq!(said(180_001), "Too many tries. Try again in 4 min.");
        assert_eq!(said(60_000), "Too many tries. Try again in 1 min.");
        assert_eq!(said(59_000), "Too many tries. Try again in 59 sec.");
        assert_eq!(said(1), "Too many tries. Try again in 1 sec.");
    }
}
