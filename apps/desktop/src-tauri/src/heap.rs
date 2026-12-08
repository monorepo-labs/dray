//! Keeps a server's resident memory near what it actually holds (#1896).
//!
//! Almost everything a server allocates is short-lived: a page of transcript
//! parsed, serialized and sent. glibc keeps what is freed, so a 42-session
//! server read by three clients sat at 134MB resident over a live heap of
//! 0.5MB. Only glibc does this; elsewhere every function here is a no-op.

#[cfg(all(target_os = "linux", target_env = "gnu"))]
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

/// A free heap top past this goes back to the OS at once. glibc starts at
/// 128KB and raises it after each large free, up to 64MB, and in every arena
/// but the main one that top is out of `malloc_trim`'s reach: a server that
/// once read a big log kept up to 64MB per arena for good. 4MB measured 8%
/// more CPU on chat loads, refaulting what each read gives back; 8MB none.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const TRIM_THRESHOLD: libc::c_int = 8 << 20;

/// Pinned because setting [`TRIM_THRESHOLD`] stops glibc moving this one too,
/// and left at its 128KB start every big buffer is a fresh mapping: 20x the
/// page faults and 20% more CPU per chat load. 32MB is where glibc's own
/// raising stops.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MMAP_THRESHOLD: libc::c_int = 32 << 20;

/// Bytes of replies after which freed memory is given back: one big reply or
/// a scroll's worth of pages alike.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const TRIM_AFTER: usize = 1 << 20;

/// How long after the last reply that counted toward [`TRIM_AFTER`] the trim
/// runs. A scroll up a transcript is a burst of pages, and a trim after each
/// made paging 25% slower.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const TRIM_QUIET: std::time::Duration = std::time::Duration::from_secs(1);

/// How often memory freed by anything else — agents streaming, background
/// loops, the orchestration socket — is given back.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const TRIM_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

#[cfg(all(target_os = "linux", target_env = "gnu"))]
static SENT: AtomicUsize = AtomicUsize::new(0);

#[cfg(all(target_os = "linux", target_env = "gnu"))]
static BURSTS: AtomicU64 = AtomicU64::new(0);

/// Pins glibc's thresholds. First thing in `main`, before any thread exists.
/// Capping arenas was the other lever, and was rejected: four doubled CPU
/// under three clients, the workers queueing on each other's locks.
pub fn tune() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt only sets glibc's own tunables, before any other thread exists.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, MMAP_THRESHOLD);
        libc::mallopt(libc::M_TRIM_THRESHOLD, TRIM_THRESHOLD);
    }
}

/// Counts a reply of `len` bytes sent to a client, and gives freed memory back
/// once [`TRIM_AFTER`] of them have gone out and the burst has gone quiet.
pub fn sent(len: usize) {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if SENT.fetch_add(len, Relaxed) + len >= TRIM_AFTER {
        SENT.store(0, Relaxed);
        let this = BURSTS.fetch_add(1, Relaxed) + 1;
        tokio::spawn(async move {
            tokio::time::sleep(TRIM_QUIET).await;
            if BURSTS.load(Relaxed) == this {
                trim().await;
            }
        });
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    let _ = len;
}

/// Gives freed memory back every [`TRIM_EVERY`], for the life of the server.
pub async fn keep_trimmed() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    loop {
        tokio::time::sleep(TRIM_EVERY).await;
        trim().await;
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
async fn trim() {
    // SAFETY: malloc_trim only walks glibc's own arenas, under their locks.
    let _ = tokio::task::spawn_blocking(|| unsafe { libc::malloc_trim(0) }).await;
}
